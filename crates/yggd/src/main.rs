//! yggd: draws a perch band over the focused agent terminal and listens for
//! agent events.

mod art;
mod draw;
mod ipc;
mod perch;
mod summons;
mod theme;
mod tracker;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4 as gtk;
use gtk::{gio, glib, prelude::*};
use ygg_core::config::Config;
use ygg_core::geometry::{band_origin, perch_rect, perch_visible, summons_corner};
use ygg_core::hypr::{Client, HyprEvent, is_target};
use ygg_core::palette::Palette;
use ygg_core::protocol::{Actor, Event, EventKind};
use ygg_core::geometry::Rect;
use ygg_core::session::{PerchView, SessionStore, WindowRef};

use draw::procedural_branch::ProceduralBranch;
use draw::procedural_raven::ProceduralRaven;
use draw::skin::{BranchSkin, RavenSkin};
use draw::sprite_branch::SpriteBranch;
use draw::sprite_raven::SpriteRaven;
use perch::Perch;
use tracker::{TrackerState, TrackerUpdate};

struct App {
    store: SessionStore,
    config: Config,
    palette: Palette,
    tracker: TrackerState,
    perch: Perch,
    /// How the ravens look, shared by the perch and the summons.
    raven_skin: Rc<dyn RavenSkin>,
    app: gtk::Application,
    /// When the cue schedule was last polled.
    last_cue_poll: Instant,
    /// `--demo`: when it started. Cycles every state with a fake session.
    demo: Option<Instant>,
}

/// How often the cue schedule is polled between tracker updates.
const CUE_POLL: Duration = Duration::from_secs(1);
const DEMO_SECS: u64 = 4;
const DEMO_STATES: [EventKind; 7] = [
    EventKind::Idle,
    EventKind::Thinking,
    EventKind::MemoryRead,
    EventKind::ToolExec,
    EventKind::Complete,
    EventKind::Error,
    EventKind::Attention,
];
/// Fixed demo placement: 900 px wide, centred, band top at y = 40.
const DEMO_W: i32 = 900;
const DEMO_BAND_Y: i32 = 40;

/// The state the demo shows `elapsed` into the run.
fn demo_view(elapsed: Duration, now: Instant) -> PerchView {
    let n = (elapsed.as_secs() / DEMO_SECS) as usize % DEMO_STATES.len();
    let state = DEMO_STATES[n];
    let lead = match state {
        EventKind::Thinking => Some(Actor::Huginn),
        EventKind::MemoryRead => Some(Actor::Muninn),
        _ => None,
    };
    PerchView { state, lead, since: now }
}

/// Surface rect (monitor-relative) and band origin for the demo perch.
fn demo_geometry(monitor_w: i32, pad: i32) -> (Rect, i32) {
    (Rect { x: (monitor_w - DEMO_W) / 2, y: 0, w: DEMO_W, h: DEMO_BAND_Y + pad }, DEMO_BAND_Y)
}

/// Convert a Hyprland client into what the session store binds against.
fn window_ref(c: &Client) -> WindowRef {
    WindowRef {
        address: c.address.clone(),
        pid: c.pid,
        workspace: c.workspace.id,
        focus_history_id: c.focus_history_id,
    }
}

fn load_config() -> Config {
    let path = std::env::var_os("HOME")
        .map(|h| Path::new(&h).join(".config/yggdrasil-pet/config.toml"));
    let mut c = match path.and_then(|p| std::fs::read_to_string(p).ok()) {
        Some(s) => Config::from_toml(&s),
        None => Config::default(),
    };
    // Config does not range-check; zero frame rates mean "default", pad is never negative.
    let d = Config::default();
    if c.fps_active == 0 {
        c.fps_active = d.fps_active;
    }
    if c.fps_idle == 0 {
        c.fps_idle = d.fps_idle;
    }
    c.pad = c.pad.max(0);
    c
}

impl App {
    fn focused_address(&self) -> Option<&str> {
        self.tracker.active.as_ref().map(|c| c.address.as_str())
    }

    fn windows(&self) -> Vec<WindowRef> {
        self.tracker.clients.iter().filter(|c| is_target(c)).map(window_ref).collect()
    }

    /// Recompute where the perch goes and what it shows.
    fn refresh(&self) {
        let active = self.tracker.active.as_ref();
        let mon = active.and_then(|c| self.tracker.monitors.iter().find(|m| m.id == c.monitor));
        match (active, mon) {
            (Some(c), Some(m)) if perch_visible(Some(c)) => {
                self.perch.set_monitor(&m.name);
                let r = perch_rect(c, m, self.config.pad, self.config.offset_y);
                self.perch.update(Some(r), band_origin(c, m, self.config.offset_y));
            }
            _ if self.demo.is_some() => {
                let mon = self.tracker.monitors.iter().find(|m| m.focused).or(self.tracker.monitors.first());
                match mon {
                    Some(m) => {
                        self.perch.set_monitor(&m.name);
                        let (r, y) = demo_geometry((m.width as f64 / m.scale.max(0.1)).round() as i32, self.config.pad);
                        self.perch.update(Some(r), y);
                    }
                    None => self.perch.update(None, 0),
                }
            }
            _ => self.perch.update(None, 0),
        }
        self.perch.set_focus_label(self.focused_address().unwrap_or("none"));
        let now = Instant::now();
        let view = match self.demo {
            Some(t0) => demo_view(now - t0, now),
            None => self.store.perch_view(self.focused_address(), now),
        };
        self.perch.set_view(view, &self.palette);
    }

    fn on_tracker(&mut self, u: TrackerUpdate) {
        match u {
            TrackerUpdate::Active(a) => self.tracker.active = a,
            TrackerUpdate::Clients(c) => self.tracker.clients = c,
            TrackerUpdate::Monitors(m) => self.tracker.monitors = m,
            TrackerUpdate::Event(HyprEvent::CloseWindow(addr)) => self.store.window_closed(&addr),
            TrackerUpdate::Event(_) => return,
        }
        self.poll_cues();
        self.refresh();
    }

    fn on_event(&mut self, ev: Event) {
        let windows = self.windows();
        self.store.apply(ev, &windows, Path::new("/proc"), Instant::now());
        self.refresh();
    }

    /// Play whatever cues are due, on the focused monitor.
    fn poll_cues(&mut self) {
        let now = Instant::now();
        self.last_cue_poll = now;
        let mon = self.tracker.monitors.iter().find(|m| m.focused);
        let ws = mon.map(|m| m.active_workspace.id).unwrap_or(0);
        let focused = self.focused_address().map(str::to_owned);
        for cue in self.store.due_cues(focused.as_deref(), ws, now) {
            match mon {
                Some(m) => {
                    let corner = summons_corner(cue.workspace, ws);
                    summons::play(&self.app, m, corner, cue.kind, &self.palette, &self.raven_skin, self.config.fps_active)
                }
                None => eprintln!("yggd: cue {cue:?} dropped: no focused monitor"),
            }
        }
    }

    fn on_tick(&mut self) {
        if self.last_cue_poll.elapsed() >= CUE_POLL {
            self.poll_cues();
        }
        self.refresh();
    }
}

fn main() -> glib::ExitCode {
    // Software rendering: the overlay must not hold a GPU render node open.
    // SAFETY: single-threaded here; nothing else has started.
    unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    let debug = std::env::args().any(|a| a == "--debug");
    let demo = std::env::args().any(|a| a == "--demo");

    let Some(sock) = ipc::socket_path() else {
        eprintln!("yggd: XDG_RUNTIME_DIR is not set");
        return glib::ExitCode::FAILURE;
    };
    let (ev_tx, ev_rx) = async_channel::unbounded::<Event>();
    if let Err(e) = ipc::listen(&sock, ev_tx) {
        if e.kind() == std::io::ErrorKind::AddrInUse {
            eprintln!("yggd: another yggd is already listening on {}; exiting", sock.display());
        } else {
            eprintln!("yggd: cannot bind {}: {e}", sock.display());
        }
        return glib::ExitCode::FAILURE;
    }

    let app = gtk::Application::new(Some("dev.yggdrasil.pet"), gio::ApplicationFlags::NON_UNIQUE);
    app.connect_activate(move |app| {
        // The perch window is hidden most of the time; keep the app alive regardless.
        std::mem::forget(app.hold());
        let config = load_config();
        if let Some(w) = art::config_art_dir_warning(&config) {
            eprintln!("{w}");
        }
        let (raven_art, branch_art) = match art::art_dir(&config) {
            Some(dir) => {
                let (raven, branch) = art::load_art(&dir);
                eprintln!(
                    "yggd: art {}: raven {}, branch {}",
                    dir.display(),
                    if raven.is_some() { "loaded" } else { "procedural" },
                    if branch.is_some() { "loaded" } else { "procedural" },
                );
                (raven, branch)
            }
            None => {
                eprintln!("{}", art::NO_ART_MESSAGE);
                (None, None)
            }
        };
        // The summons overlay shares this skin.
        let raven_skin: Rc<dyn RavenSkin> = match raven_art {
            Some(art) => Rc::new(SpriteRaven::new(art)),
            None => Rc::new(ProceduralRaven),
        };
        let branch_skin: Rc<dyn BranchSkin> = match branch_art {
            Some(art) => Rc::new(SpriteBranch::new(art)),
            None => Rc::new(ProceduralBranch),
        };
        let perch = Perch::new(app, raven_skin.clone(), branch_skin);
        perch.set_config(&config, debug);
        let store = SessionStore::new(
            Duration::from_secs(config.stale_thinking_s.into()),
            Duration::from_secs(config.stale_tool_s.into()),
        );
        let state = Rc::new(RefCell::new(App {
            store,
            config,
            palette: theme::load(),
            tracker: TrackerState::default(),
            perch,
            raven_skin,
            app: app.clone(),
            last_cue_poll: Instant::now(),
            demo: demo.then(Instant::now),
        }));

        let st = state.clone();
        let monitors = theme::watch(move |p| {
            let mut a = st.borrow_mut();
            a.palette = p;
            a.refresh();
        });
        std::mem::forget(monitors);

        let (tr_tx, tr_rx) = async_channel::unbounded::<TrackerUpdate>();
        tracker::spawn(tr_tx);
        let st = state.clone();
        glib::spawn_future_local(async move {
            while let Ok(u) = tr_rx.recv().await {
                st.borrow_mut().on_tracker(u);
            }
        });
        let st = state.clone();
        let ev_rx = ev_rx.clone();
        glib::spawn_future_local(async move {
            while let Ok(ev) = ev_rx.recv().await {
                st.borrow_mut().on_event(ev);
            }
        });
        let st = state.clone();
        glib::timeout_add_local(Duration::from_millis(250), move || {
            st.borrow_mut().on_tick();
            glib::ControlFlow::Continue
        });
    });
    let code = app.run_with_args::<&str>(&[]);
    let _ = std::fs::remove_file(&sock);
    code
}

#[cfg(test)]
mod tests {
    use super::*;
    use ygg_core::hypr::Workspace;

    #[test]
    fn demo_cycles_every_state_four_seconds_each() {
        let now = Instant::now();
        let at = |s| demo_view(Duration::from_secs(s), now);
        assert_eq!(at(0).state, EventKind::Idle);
        assert_eq!(at(3).state, EventKind::Idle);
        assert_eq!(at(4).state, EventKind::Thinking);
        assert_eq!(at(4).lead, Some(Actor::Huginn));
        assert_eq!(at(8).lead, Some(Actor::Muninn));
        assert_eq!(at(24).state, EventKind::Attention);
        assert_eq!(at(28).state, EventKind::Idle);
    }

    #[test]
    fn demo_rect_is_centred_with_band_at_forty() {
        let (r, y) = demo_geometry(1920, 96);
        assert_eq!(r, Rect { x: 510, y: 0, w: 900, h: 136 });
        assert_eq!(y, 40);
    }

    #[test]
    fn client_converts_to_window_ref() {
        let c = Client {
            address: "0xabc".into(),
            class: "org.omarchy.agent".into(),
            pid: 4242,
            at: (10, 20),
            size: (30, 40),
            workspace: Workspace { id: 7, name: "7".into() },
            fullscreen: 0,
            monitor: 1,
            focus_history_id: 3,
        };
        assert_eq!(
            window_ref(&c),
            WindowRef { address: "0xabc".into(), pid: 4242, workspace: 7, focus_history_id: 3 }
        );
    }
}
