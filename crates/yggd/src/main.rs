//! yggd: draws a perch band above the focused Ghostty window and listens for
//! agent events.

mod ipc;
mod perch;
mod theme;
mod tracker;

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4 as gtk;
use gtk::{gio, glib, prelude::*};
use ygg_core::config::Config;
use ygg_core::geometry::{band_origin, perch_rect, perch_visible};
use ygg_core::hypr::{Client, HyprEvent, is_target};
use ygg_core::palette::Palette;
use ygg_core::protocol::Event;
use ygg_core::session::{SessionStore, WindowRef};

use perch::Perch;
use tracker::{TrackerState, TrackerUpdate};

struct App {
    store: SessionStore,
    config: Config,
    palette: Palette,
    tracker: TrackerState,
    perch: Perch,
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
            _ => self.perch.update(None, 0),
        }
        self.perch.set_focus_label(self.focused_address().unwrap_or("none"));
        let view = self.store.perch_view(self.focused_address(), Instant::now());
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
        self.refresh();
    }

    fn on_event(&mut self, ev: Event) {
        let windows = self.windows();
        self.store.apply(ev, &windows, Path::new("/proc"), Instant::now());
        self.refresh();
    }

    fn on_tick(&mut self) {
        let now = Instant::now();
        let ws = self.tracker.active.as_ref().map(|c| c.workspace.id).unwrap_or(0);
        let focused = self.focused_address().map(str::to_owned);
        for cue in self.store.due_cues(focused.as_deref(), ws, now) {
            eprintln!("yggd: cue {cue:?}");
        }
        self.refresh();
    }
}

fn main() -> glib::ExitCode {
    // Software rendering: the overlay must not hold a GPU render node open.
    // SAFETY: single-threaded here; nothing else has started.
    unsafe { std::env::set_var("GSK_RENDERER", "cairo") };
    let debug = std::env::args().any(|a| a == "--debug");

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
        let perch = Perch::new(app);
        let config = load_config();
        perch.set_config(&config, debug);
        let state = Rc::new(RefCell::new(App {
            store: SessionStore::default(),
            config,
            palette: theme::load(),
            tracker: TrackerState::default(),
            perch,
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
    fn client_converts_to_window_ref() {
        let c = Client {
            address: "0xabc".into(),
            class: "com.mitchellh.ghostty".into(),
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
