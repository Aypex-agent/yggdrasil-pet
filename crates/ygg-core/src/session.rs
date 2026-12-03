use crate::procwalk::find_client_pid;
use crate::protocol::{Actor, Event, EventKind};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowRef {
    pub address: String,
    pub pid: u32,
    pub workspace: i64,
    pub focus_history_id: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerchView {
    pub state: EventKind,
    pub lead: Option<Actor>,
    pub since: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CueKind {
    Summons,
    Peek,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cue {
    pub kind: CueKind,
    pub session: String,
    pub workspace: Option<i64>,
    /// Summonses fired before this one (0, 1 or 2); 0 for a peek.
    pub repeat: u32,
}

const DECAY: Duration = Duration::from_secs(3);
const REPEAT: Duration = Duration::from_secs(90);
const MAX_SUMMONS: u32 = 3;
/// A session with no event for this long is forgotten.
const PRUNE_AFTER: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, Clone, Copy)]
enum Pending {
    None,
    /// Summons fired so far, and when the next one is due.
    Summons { fired: u32, next: Instant },
    Peek,
}

#[derive(Debug, Clone)]
struct Binding {
    address: String,
    workspace: i64,
}

#[derive(Debug)]
struct Session {
    kind: EventKind,
    actor: Option<Actor>,
    at: Instant,
    binding: Option<Binding>,
    pending: Pending,
}

impl Session {
    fn focused(&self, focused: Option<&str>) -> bool {
        matches!((&self.binding, focused), (Some(b), Some(f)) if b.address == f)
    }
}

pub struct SessionStore {
    sessions: HashMap<String, Session>,
    /// Thinking or MemoryRead with no event for this long shows as Idle.
    stale_thinking: Duration,
    /// ToolExec with no event for this long shows as Idle.
    stale_tool: Duration,
}

impl Default for SessionStore {
    fn default() -> Self {
        let c = crate::config::Config::default();
        SessionStore::new(
            Duration::from_secs(c.stale_thinking_s.into()),
            Duration::from_secs(c.stale_tool_s.into()),
        )
    }
}

fn bind(pid: u32, windows: &[WindowRef], proc_root: &Path) -> Option<Binding> {
    let pids: HashSet<u32> = windows.iter().map(|w| w.pid).collect();
    let client = find_client_pid(pid, &pids, proc_root)?;
    windows
        .iter()
        .filter(|w| w.pid == client)
        .min_by_key(|w| w.focus_history_id)
        .map(|w| Binding { address: w.address.clone(), workspace: w.workspace })
}

impl SessionStore {
    /// An active state with no event for `stale_thinking` (Thinking,
    /// MemoryRead) or `stale_tool` (ToolExec) decays to Idle: an interrupted
    /// agent sends no `Stop`.
    pub fn new(stale_thinking: Duration, stale_tool: Duration) -> SessionStore {
        SessionStore { sessions: HashMap::new(), stale_thinking, stale_tool }
    }

    pub fn apply(&mut self, ev: Event, windows: &[WindowRef], proc_root: &Path, now: Instant) {
        if ev.event == EventKind::SessionEnd {
            self.sessions.remove(&ev.session);
            return;
        }
        let s = self.sessions.entry(ev.session).or_insert(Session {
            kind: ev.event,
            actor: None,
            at: now,
            binding: None,
            pending: Pending::None,
        });
        s.kind = ev.event;
        s.actor = ev.actor;
        s.at = now;
        // Any event cancels a running cue schedule; attention/waiting start a
        // new one. A repeated attention (PermissionRequest, then its
        // Notification) keeps a schedule that is already running.
        s.pending = match (ev.event, s.pending) {
            (EventKind::Attention, p @ Pending::Summons { .. }) => p,
            (EventKind::Attention, _) => Pending::Summons { fired: 0, next: now },
            (EventKind::Waiting, _) => Pending::Peek,
            _ => Pending::None,
        };
        let current_ws = s
            .binding
            .as_ref()
            .and_then(|b| windows.iter().find(|w| w.address == b.address))
            .map(|w| w.workspace);
        match (s.binding.as_mut(), current_ws) {
            // Still bound: the window may have moved to another workspace.
            (Some(b), Some(ws)) => b.workspace = ws,
            _ => s.binding = ev.pid.and_then(|pid| bind(pid, windows, proc_root)),
        }
    }

    /// The window is gone: unbind its sessions and cancel their cues.
    pub fn window_closed(&mut self, address: &str) {
        for s in self.sessions.values_mut() {
            if s.binding.as_ref().is_some_and(|b| b.address == address) {
                s.binding = None;
                s.pending = Pending::None;
            }
        }
    }

    pub fn perch_view(&self, focused: Option<&str>, now: Instant) -> PerchView {
        let best = focused.and_then(|f| {
            self.sessions
                .values()
                .filter(|s| s.binding.as_ref().is_some_and(|b| b.address == f))
                .max_by_key(|s| s.at)
        });
        let Some(s) = best else {
            return PerchView { state: EventKind::Idle, lead: None, since: now };
        };
        let age = now.duration_since(s.at);
        let (state, since) = match s.kind {
            EventKind::Complete | EventKind::Error if age >= DECAY => (EventKind::Idle, s.at + DECAY),
            EventKind::Thinking | EventKind::MemoryRead if age >= self.stale_thinking => {
                (EventKind::Idle, s.at + self.stale_thinking)
            }
            EventKind::ToolExec if age >= self.stale_tool => (EventKind::Idle, s.at + self.stale_tool),
            EventKind::Waiting => (EventKind::Idle, s.at),
            k => (k, s.at),
        };
        let lead = s.actor.or(match state {
            EventKind::Thinking | EventKind::ToolExec => Some(Actor::Huginn),
            EventKind::MemoryRead => Some(Actor::Muninn),
            _ => None,
        });
        PerchView { state, lead, since }
    }

    pub fn due_cues(&mut self, focused: Option<&str>, _visible_workspace: i64, now: Instant) -> Vec<Cue> {
        self.sessions.retain(|_, s| now.duration_since(s.at) < PRUNE_AFTER);
        let mut cues = Vec::new();
        for (name, s) in self.sessions.iter_mut() {
            let is_focused = s.focused(focused);
            let workspace = s.binding.as_ref().map(|b| b.workspace);
            match s.pending {
                Pending::None => {}
                _ if is_focused => s.pending = Pending::None,
                Pending::Peek => {
                    s.pending = Pending::None;
                    cues.push(Cue { kind: CueKind::Peek, session: name.clone(), workspace, repeat: 0 });
                }
                Pending::Summons { fired, next } if now >= next => {
                    let repeat = fired;
                    let fired = fired + 1;
                    s.pending = if fired >= MAX_SUMMONS {
                        Pending::None
                    } else {
                        Pending::Summons { fired, next: next.max(now) + REPEAT }
                    };
                    cues.push(Cue { kind: CueKind::Summons, session: name.clone(), workspace, repeat });
                }
                Pending::Summons { .. } => {}
            }
        }
        cues.sort_by(|a, b| a.session.cmp(&b.session));
        cues
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn ev(session: &str, kind: EventKind, pid: Option<u32>) -> Event {
        Event { v: 1, source: "t".into(), session: session.into(), event: kind, pid, actor: None, detail: None }
    }

    fn win(address: &str, pid: u32, workspace: i64, fh: i64) -> WindowRef {
        WindowRef { address: address.into(), pid, workspace, focus_history_id: fh }
    }

    fn secs(t0: Instant, ms: u64) -> Instant {
        t0 + Duration::from_millis(ms)
    }

    fn proc_with(chain: &[(u32, u32)]) -> tempfile::TempDir {
        let d = tempfile::tempdir().unwrap();
        for (pid, ppid) in chain {
            let dir = d.path().join(pid.to_string());
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("stat"), format!("{pid} (x) S {ppid} 0 0\n")).unwrap();
        }
        d
    }

    /// Store with session "s" (pid 300 -> window 0xa, pid 100) already bound.
    fn bound(kind: EventKind, t0: Instant) -> (SessionStore, tempfile::TempDir, Vec<WindowRef>) {
        let p = proc_with(&[(300, 200), (200, 100), (100, 1)]);
        let w = vec![win("0xa", 100, 2, 0)];
        let mut s = SessionStore::default();
        s.apply(ev("s", kind, Some(300)), &w, p.path(), t0);
        (s, p, w)
    }

    #[test]
    fn binds_session_to_window_via_pid() {
        let t0 = Instant::now();
        let (s, _p, _w) = bound(EventKind::Thinking, t0);
        assert_eq!(s.perch_view(Some("0xa"), t0).state, EventKind::Thinking);
        assert_eq!(s.perch_view(Some("0xb"), t0).state, EventKind::Idle);
    }

    #[test]
    fn shared_pid_picks_lowest_focus_history_id() {
        let t0 = Instant::now();
        let p = proc_with(&[(300, 100)]);
        let w = vec![win("0xa", 100, 1, 5), win("0xb", 100, 1, 2)];
        let mut s = SessionStore::default();
        s.apply(ev("s", EventKind::Thinking, Some(300)), &w, p.path(), t0);
        assert_eq!(s.perch_view(Some("0xb"), t0).state, EventKind::Thinking);
        assert_eq!(s.perch_view(Some("0xa"), t0).state, EventKind::Idle);
    }

    #[test]
    fn unbound_session_never_in_perch() {
        let t0 = Instant::now();
        let p = proc_with(&[]);
        let mut s = SessionStore::default();
        s.apply(ev("s", EventKind::Thinking, None), &[], p.path(), t0);
        s.apply(ev("s", EventKind::Thinking, Some(999)), &[win("0xa", 100, 1, 0)], p.path(), t0);
        assert_eq!(s.perch_view(Some("0xa"), t0).state, EventKind::Idle);
        assert_eq!(s.perch_view(None, t0).state, EventKind::Idle);
    }

    #[test]
    fn newest_session_wins_on_shared_window() {
        let t0 = Instant::now();
        let (mut s, p, w) = bound(EventKind::Thinking, t0);
        s.apply(ev("s2", EventKind::ToolExec, Some(300)), &w, p.path(), secs(t0, 10));
        assert_eq!(s.perch_view(Some("0xa"), secs(t0, 20)).state, EventKind::ToolExec);
        s.apply(ev("s", EventKind::MemoryRead, None), &w, p.path(), secs(t0, 30));
        assert_eq!(s.perch_view(Some("0xa"), secs(t0, 40)).state, EventKind::MemoryRead);
    }

    #[test]
    fn session_end_removes_session() {
        let t0 = Instant::now();
        let (mut s, p, w) = bound(EventKind::Thinking, t0);
        s.apply(ev("s", EventKind::SessionEnd, None), &w, p.path(), secs(t0, 10));
        assert_eq!(s.perch_view(Some("0xa"), secs(t0, 20)).state, EventKind::Idle);
    }

    #[test]
    fn session_end_for_unknown_session_does_not_panic() {
        let t0 = Instant::now();
        let mut s = SessionStore::default();
        s.apply(ev("zz", EventKind::SessionEnd, Some(1)), &[], Path::new("/nonexistent"), t0);
    }

    #[test]
    fn closewindow_unbinds_session() {
        let t0 = Instant::now();
        let (mut s, _p, _w) = bound(EventKind::Thinking, t0);
        s.window_closed("0xa");
        assert_eq!(s.perch_view(Some("0xa"), t0).state, EventKind::Idle);
    }

    #[test]
    fn rebinds_when_bound_window_disappeared() {
        let t0 = Instant::now();
        let (mut s, p, _w) = bound(EventKind::Thinking, t0);
        let w2 = vec![win("0xc", 100, 3, 0)];
        s.apply(ev("s", EventKind::Thinking, Some(300)), &w2, p.path(), secs(t0, 10));
        assert_eq!(s.perch_view(Some("0xc"), secs(t0, 20)).state, EventKind::Thinking);
    }

    #[test]
    fn complete_decays_to_idle_after_3s() {
        let t0 = Instant::now();
        let (s, _p, _w) = bound(EventKind::Complete, t0);
        assert_eq!(s.perch_view(Some("0xa"), secs(t0, 2900)).state, EventKind::Complete);
        let v = s.perch_view(Some("0xa"), secs(t0, 3100));
        assert_eq!(v.state, EventKind::Idle);
        assert_eq!(v.since, secs(t0, 3000));
    }

    #[test]
    fn error_decays_to_idle_after_3s() {
        let t0 = Instant::now();
        let (s, _p, _w) = bound(EventKind::Error, t0);
        assert_eq!(s.perch_view(Some("0xa"), secs(t0, 2900)).state, EventKind::Error);
        assert_eq!(s.perch_view(Some("0xa"), secs(t0, 3100)).state, EventKind::Idle);
    }

    #[test]
    fn waiting_and_attention_display() {
        let t0 = Instant::now();
        let (s, _p, _w) = bound(EventKind::Waiting, t0);
        assert_eq!(s.perch_view(Some("0xa"), t0).state, EventKind::Idle);
        let (s, _p, _w) = bound(EventKind::Attention, t0);
        let v = s.perch_view(Some("0xa"), secs(t0, 500));
        assert_eq!(v.state, EventKind::Attention);
        assert_eq!(v.since, t0);
    }

    #[test]
    fn lead_is_huginn_for_thinking_muninn_for_memory() {
        let t0 = Instant::now();
        for (k, lead) in [
            (EventKind::Thinking, Some(Actor::Huginn)),
            (EventKind::ToolExec, Some(Actor::Huginn)),
            (EventKind::MemoryRead, Some(Actor::Muninn)),
            (EventKind::Idle, None),
            (EventKind::Attention, None),
        ] {
            let (s, _p, _w) = bound(k, t0);
            assert_eq!(s.perch_view(Some("0xa"), t0).lead, lead, "{k:?}");
        }
    }

    #[test]
    fn actor_field_overrides_lead() {
        let t0 = Instant::now();
        let p = proc_with(&[(300, 100)]);
        let w = vec![win("0xa", 100, 1, 0)];
        let mut s = SessionStore::default();
        let mut e = ev("s", EventKind::Thinking, Some(300));
        e.actor = Some(Actor::Ratatoskr);
        s.apply(e, &w, p.path(), t0);
        assert_eq!(s.perch_view(Some("0xa"), t0).lead, Some(Actor::Ratatoskr));
    }

    #[test]
    fn attention_unfocused_yields_summons_then_repeats_at_90s_max_3() {
        let t0 = Instant::now();
        let (mut s, _p, _w) = bound(EventKind::Attention, t0);
        let f = Some("0xb");
        let n = |s: &mut SessionStore, ms| s.due_cues(f, 1, secs(t0, ms));
        let c = n(&mut s, 0);
        assert_eq!(c, vec![Cue { kind: CueKind::Summons, session: "s".into(), workspace: Some(2), repeat: 0 }]);
        assert!(n(&mut s, 89_000).is_empty());
        assert_eq!(n(&mut s, 90_000).len(), 1);
        assert_eq!(n(&mut s, 180_000).len(), 1);
        assert!(n(&mut s, 270_000).is_empty());
        assert!(n(&mut s, 400_000).is_empty());
    }

    #[test]
    fn repeats_are_numbered() {
        let t0 = Instant::now();
        let (mut s, _p, _w) = bound(EventKind::Attention, t0);
        let f = Some("0xb");
        let r: Vec<u32> = [0, 90_000, 180_000]
            .into_iter()
            .map(|ms| s.due_cues(f, 1, secs(t0, ms))[0].repeat)
            .collect();
        assert_eq!(r, vec![0, 1, 2]);
    }

    #[test]
    fn stalled_attention_does_not_burst() {
        let t0 = Instant::now();
        let (mut s, _p, _w) = bound(EventKind::Attention, t0);
        let f = Some("0xb");
        let n = |s: &mut SessionStore, secs_| s.due_cues(f, 1, t0 + Duration::from_secs(secs_));
        assert_eq!(n(&mut s, 0).len(), 1);
        assert_eq!(n(&mut s, 400).len(), 1);
        assert!(n(&mut s, 401).is_empty());
        assert_eq!(n(&mut s, 490).len(), 1);
        assert!(n(&mut s, 1000).is_empty());
    }

    #[test]
    fn attention_cancelled_by_new_event() {
        let t0 = Instant::now();
        let (mut s, p, w) = bound(EventKind::Attention, t0);
        assert_eq!(s.due_cues(Some("0xb"), 1, t0).len(), 1);
        s.apply(ev("s", EventKind::Thinking, None), &w, p.path(), secs(t0, 10));
        assert!(s.due_cues(Some("0xb"), 1, secs(t0, 90_000)).is_empty());
    }

    #[test]
    fn attention_while_summons_pending_keeps_schedule() {
        // PermissionRequest, then the permission_prompt Notification ~6 s later.
        let t0 = Instant::now();
        let (mut s, p, w) = bound(EventKind::Attention, t0);
        let f = Some("0xb");
        assert_eq!(s.due_cues(f, 1, t0).len(), 1);
        s.apply(ev("s", EventKind::Attention, None), &w, p.path(), secs(t0, 6_000));
        assert!(s.due_cues(f, 1, secs(t0, 6_000)).is_empty());
        assert!(s.due_cues(f, 1, secs(t0, 89_000)).is_empty());
        assert_eq!(s.due_cues(f, 1, secs(t0, 90_000)).len(), 1);
    }

    #[test]
    fn attention_after_consumed_rearms() {
        let t0 = Instant::now();
        let (mut s, p, w) = bound(EventKind::Attention, t0);
        assert!(s.due_cues(Some("0xa"), 2, t0).is_empty(), "focused: consumed");
        s.apply(ev("s", EventKind::Attention, None), &w, p.path(), secs(t0, 50_000));
        let c = s.due_cues(Some("0xb"), 1, secs(t0, 50_000));
        assert_eq!(c, vec![Cue { kind: CueKind::Summons, session: "s".into(), workspace: Some(2), repeat: 0 }]);
    }

    #[test]
    fn closewindow_cancels_pending_summons() {
        let t0 = Instant::now();
        let (mut s, _p, _w) = bound(EventKind::Attention, t0);
        assert_eq!(s.due_cues(Some("0xb"), 1, t0).len(), 1);
        s.window_closed("0xa");
        assert!(s.due_cues(Some("0xb"), 1, secs(t0, 90_000)).is_empty());
        assert!(s.due_cues(Some("0xb"), 1, secs(t0, 180_000)).is_empty());
    }

    #[test]
    fn bound_workspace_refreshes_on_event() {
        let t0 = Instant::now();
        let (mut s, p, _w) = bound(EventKind::Thinking, t0);
        // The window moved to workspace 5; the next event refreshes the cache.
        let moved = vec![win("0xa", 100, 5, 0)];
        s.apply(ev("s", EventKind::Attention, None), &moved, p.path(), secs(t0, 10));
        let c = s.due_cues(Some("0xb"), 1, secs(t0, 10));
        assert_eq!(c, vec![Cue { kind: CueKind::Summons, session: "s".into(), workspace: Some(5), repeat: 0 }]);
    }

    #[test]
    fn thinking_goes_stale_after_180s() {
        let t0 = Instant::now();
        for k in [EventKind::Thinking, EventKind::MemoryRead] {
            let (s, _p, _w) = bound(k, t0);
            assert_eq!(s.perch_view(Some("0xa"), secs(t0, 179_000)).state, k);
            let v = s.perch_view(Some("0xa"), secs(t0, 181_000));
            assert_eq!(v.state, EventKind::Idle, "{k:?}");
            assert_eq!(v.since, secs(t0, 180_000), "since is the decay moment");
        }
    }

    #[test]
    fn tool_exec_goes_stale_after_600s() {
        let t0 = Instant::now();
        let (s, _p, _w) = bound(EventKind::ToolExec, t0);
        assert_eq!(s.perch_view(Some("0xa"), secs(t0, 599_000)).state, EventKind::ToolExec);
        let v = s.perch_view(Some("0xa"), secs(t0, 601_000));
        assert_eq!(v.state, EventKind::Idle);
        assert_eq!(v.since, secs(t0, 600_000));
    }

    #[test]
    fn stale_timeouts_come_from_the_store() {
        let t0 = Instant::now();
        let p = proc_with(&[(300, 100)]);
        let w = vec![win("0xa", 100, 1, 0)];
        let mut s = SessionStore::new(Duration::from_secs(10), Duration::from_secs(20));
        s.apply(ev("s", EventKind::Thinking, Some(300)), &w, p.path(), t0);
        assert_eq!(s.perch_view(Some("0xa"), secs(t0, 11_000)).state, EventKind::Idle);
        s.apply(ev("s", EventKind::ToolExec, None), &w, p.path(), t0);
        assert_eq!(s.perch_view(Some("0xa"), secs(t0, 19_000)).state, EventKind::ToolExec);
        assert_eq!(s.perch_view(Some("0xa"), secs(t0, 21_000)).state, EventKind::Idle);
    }

    #[test]
    fn stale_sessions_pruned_after_24h() {
        let t0 = Instant::now();
        let day = 24 * 3600 * 1000;
        // Attention never decays on its own, so only pruning clears it.
        let (mut s, _p, _w) = bound(EventKind::Attention, t0);
        s.due_cues(Some("0xa"), 2, secs(t0, day - 1_000));
        assert_eq!(s.sessions.len(), 1, "kept just under 24 h");
        s.due_cues(Some("0xa"), 2, secs(t0, day + 1_000));
        assert!(s.sessions.is_empty());
        assert_eq!(s.perch_view(Some("0xa"), secs(t0, day + 1_000)).state, EventKind::Idle);
    }

    #[test]
    fn attention_cancelled_when_window_focused() {
        let t0 = Instant::now();
        let (mut s, _p, _w) = bound(EventKind::Attention, t0);
        assert_eq!(s.due_cues(Some("0xb"), 1, t0).len(), 1);
        assert!(s.due_cues(Some("0xa"), 2, secs(t0, 30_000)).is_empty());
        assert!(s.due_cues(Some("0xb"), 1, secs(t0, 90_000)).is_empty());
    }

    #[test]
    fn attention_on_focused_window_yields_no_cue() {
        let t0 = Instant::now();
        let (mut s, _p, _w) = bound(EventKind::Attention, t0);
        assert!(s.due_cues(Some("0xa"), 2, t0).is_empty());
        assert!(s.due_cues(Some("0xb"), 1, secs(t0, 1000)).is_empty());
    }

    #[test]
    fn waiting_unfocused_yields_single_peek_no_repeat() {
        let t0 = Instant::now();
        let (mut s, _p, _w) = bound(EventKind::Waiting, t0);
        let c = s.due_cues(Some("0xb"), 1, t0);
        assert_eq!(c, vec![Cue { kind: CueKind::Peek, session: "s".into(), workspace: Some(2), repeat: 0 }]);
        assert!(s.due_cues(Some("0xb"), 1, secs(t0, 90_000)).is_empty());
    }

    #[test]
    fn waiting_focused_is_consumed_without_cue() {
        let t0 = Instant::now();
        let (mut s, _p, _w) = bound(EventKind::Waiting, t0);
        assert!(s.due_cues(Some("0xa"), 2, t0).is_empty());
        assert!(s.due_cues(Some("0xb"), 1, secs(t0, 1000)).is_empty());
    }

    #[test]
    fn complete_unfocused_yields_no_cue() {
        let t0 = Instant::now();
        let (mut s, _p, _w) = bound(EventKind::Complete, t0);
        assert!(s.due_cues(Some("0xb"), 1, t0).is_empty());
    }

    #[test]
    fn unbound_attention_yields_summons() {
        let t0 = Instant::now();
        let mut s = SessionStore::default();
        s.apply(ev("s", EventKind::Attention, None), &[], Path::new("/nonexistent"), t0);
        let c = s.due_cues(Some("0xb"), 1, t0);
        assert_eq!(c, vec![Cue { kind: CueKind::Summons, session: "s".into(), workspace: None, repeat: 0 }]);
    }
}
