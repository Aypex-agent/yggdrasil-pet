//! Omarchy theme colors: load once, then reload whenever the theme changes.

use std::path::PathBuf;

use gtk4::gio::{self, prelude::*};
use ygg_core::palette::Palette;

fn theme_root() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".local/state/omarchy/current"))
}

fn colors_path() -> Option<PathBuf> {
    Some(theme_root()?.join("theme/colors.toml"))
}

/// Current theme palette; the cybr fallback when the file is missing.
pub fn load() -> Palette {
    match colors_path().and_then(|p| std::fs::read_to_string(p).ok()) {
        Some(s) => Palette::from_colors_toml(&s),
        None => Palette::fallback_cybr(),
    }
}

/// Call `on_change` with a freshly loaded palette when the theme changes. The
/// returned monitors must be kept alive. `omarchy theme set` swaps the whole
/// `theme` directory, so the file monitor alone would be left watching a
/// deleted inode; the parent directory is watched as well.
pub fn watch(on_change: impl Fn(Palette) + 'static) -> Vec<gio::FileMonitor> {
    let cb = std::rc::Rc::new(on_change);
    let mut monitors = Vec::new();
    let (Some(file), Some(root)) = (colors_path(), theme_root()) else {
        return monitors;
    };
    for (path, dir) in [(file, false), (root, true)] {
        let f = gio::File::for_path(path);
        let m = if dir {
            f.monitor_directory(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
        } else {
            f.monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE)
        };
        match m {
            Ok(m) => {
                let cb = cb.clone();
                m.connect_changed(move |_, _, _, _| cb(load()));
                monitors.push(m);
            }
            Err(e) => eprintln!("yggd: cannot watch theme: {e}"),
        }
    }
    monitors
}
