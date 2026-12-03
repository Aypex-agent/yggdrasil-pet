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
use std::ffi::OsString;
use std::path::{Path, PathBuf};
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
    /// How the summons raven looks: Huginn's skin, as it is drawn as Huginn.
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

/// Where the config lives: `${XDG_CONFIG_HOME:-$HOME/.config}/yggdrasil-pet/config.toml`,
/// as install.sh writes it (an empty `XDG_CONFIG_HOME` counts as unset).
fn config_path(xdg_config: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let dir = match xdg_config.filter(|x| !x.is_empty()) {
        Some(x) => PathBuf::from(x),
        None => PathBuf::from(home?).join(".config"),
    };
    Some(dir.join("yggdrasil-pet/config.toml"))
}

/// A path from the config with a leading `~/` made `$HOME/`. Without a home,
/// or with any other path, it is left as written.
fn expand_home(p: PathBuf, home: Option<&Path>) -> PathBuf {
    match (p.strip_prefix("~"), home) {
        (Ok(rest), Some(h)) => h.join(rest),
        _ => p,
    }
}

fn load_config() -> Config {
    let home = std::env::var_os("HOME");
    let path = config_path(std::env::var_os("XDG_CONFIG_HOME"), home.clone());
    let mut c = match path.and_then(|p| std::fs::read_to_string(p).ok()) {
        Some(s) => Config::from_toml(&s),
        None => Config::default(),
    };
    c.art_dir = c.art_dir.map(|p| expand_home(p, home.as_deref().map(Path::new)));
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
                    summons::play(&self.app, m, corner, &cue, &self.palette, &self.raven_skin, self.config.fps_active)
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
        let (raven_arts, branch_art) = match art::art_dir(&config) {
            Some(dir) => {
                let (ravens, branch) = art::load_art(&dir);
                eprintln!(
                    "yggd: art {}: huginn {}, muninn {}, branch {}",
                    dir.display(),
                    if ravens.huginn.is_some() { "loaded" } else { "procedural" },
                    if ravens.muninn.is_some() { "loaded" } else { "procedural" },
                    if branch.is_some() { "loaded" } else { "procedural" },
                );
                (ravens, branch)
            }
            None => {
                eprintln!("{}", art::NO_ART_MESSAGE);
                (art::RavenArts { huginn: None, muninn: None }, None)
            }
        };
        let skin_for = |art: Option<art::RavenArt>| -> Rc<dyn RavenSkin> {
            match art {
                Some(art) => Rc::new(SpriteRaven::new(art)),
                None => Rc::new(ProceduralRaven),
            }
        };
        // The summons overlay draws Huginn, so it shares his skin.
        let raven_skin = skin_for(raven_arts.huginn);
        let muninn_skin = skin_for(raven_arts.muninn);
        let branch_skin: Rc<dyn BranchSkin> = match branch_art {
            Some(art) => Rc::new(SpriteBranch::new(art)),
            None => Rc::new(ProceduralBranch),
        };
        let perch = Perch::new(app, raven_skin.clone(), muninn_skin, branch_skin);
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
    fn config_path_follows_xdg_config_home_like_install_sh() {
        let want = |s: &str| Some(PathBuf::from(s));
        assert_eq!(config_path(Some("/xdg".into()), Some("/home/u".into())), want("/xdg/yggdrasil-pet/config.toml"));
        // Unset or empty: $HOME/.config, as `${XDG_CONFIG_HOME:-$HOME/.config}`.
        assert_eq!(config_path(None, Some("/home/u".into())), want("/home/u/.config/yggdrasil-pet/config.toml"));
        assert_eq!(config_path(Some("".into()), Some("/home/u".into())), want("/home/u/.config/yggdrasil-pet/config.toml"));
        assert_eq!(config_path(None, None), None);
        assert_eq!(config_path(Some("/xdg".into()), None), want("/xdg/yggdrasil-pet/config.toml"));
    }

    #[test]
    fn art_dir_tilde_is_home() {
        let home = Some(Path::new("/home/u"));
        assert_eq!(expand_home(PathBuf::from("~/art/set"), home), PathBuf::from("/home/u/art/set"));
        assert_eq!(expand_home(PathBuf::from("/abs/art"), home), PathBuf::from("/abs/art"));
        assert_eq!(expand_home(PathBuf::from("rel/~/art"), home), PathBuf::from("rel/~/art"));
        assert_eq!(expand_home(PathBuf::from("~user/art"), home), PathBuf::from("~user/art"));
        // No home to expand to: left as written.
        assert_eq!(expand_home(PathBuf::from("~/art"), None), PathBuf::from("~/art"));
    }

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
