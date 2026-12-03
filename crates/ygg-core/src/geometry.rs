use crate::hypr::{Client, Monitor, is_target};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

/// Surface margins and size, relative to the monitor, for the band above the
/// terminal. The surface hugs the top edge of the monitor and extends `pad`
/// pixels into the window.
pub fn perch_rect(c: &Client, m: &Monitor, pad: i32, offset_y: i32) -> Rect {
    Rect {
        x: c.at.0 - m.x,
        y: 0,
        w: c.size.0,
        h: c.at.1 + pad + offset_y - m.y,
    }
}

/// Y of the band's top inside the surface.
pub fn band_origin(c: &Client, m: &Monitor, offset_y: i32) -> i32 {
    c.at.1 + offset_y - m.y
}

pub fn perch_visible(c: Option<&Client>) -> bool {
    match c {
        Some(c) => is_target(c) && c.fullscreen == 0 && !c.workspace.name.starts_with("special:"),
        None => false,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    BottomLeft,
    BottomRight,
}

/// Which corner a summons cue appears in: toward the agent's workspace.
pub fn summons_corner(agent_ws: Option<i64>, visible_ws: i64) -> Corner {
    match agent_ws {
        Some(ws) if ws < visible_ws => Corner::BottomLeft,
        _ => Corner::BottomRight,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hypr::{Client, Monitor, Workspace};

    fn client(class: &str, at: (i32, i32), ws: &str, fullscreen: i32) -> Client {
        Client {
            address: "0x1".into(),
            class: class.into(),
            pid: 1,
            at,
            size: (950, 1040),
            workspace: Workspace { id: 2, name: ws.into() },
            fullscreen,
            monitor: 0,
            focus_history_id: 0,
        }
    }

    fn monitor(x: i32) -> Monitor {
        Monitor {
            id: 0,
            name: "DP-1".into(),
            x,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.0,
            active_workspace: Workspace { id: 2, name: "2".into() },
            focused: true,
        }
    }

    #[test]
    fn perch_rect_tiled_window() {
        let c = client("org.omarchy.agent", (965, 35), "2", 0);
        let m = monitor(0);
        assert_eq!(perch_rect(&c, &m, 96, 0), Rect { x: 965, y: 0, w: 950, h: 131 });
        assert_eq!(band_origin(&c, &m, 0), 35);
    }

    #[test]
    fn perch_rect_second_monitor() {
        let c = client("org.omarchy.agent", (2000, 35), "2", 0);
        let r = perch_rect(&c, &monitor(1920), 96, 0);
        assert_eq!(r.x, 80);
    }

    #[test]
    fn perch_hidden_fullscreen() {
        assert!(!perch_visible(Some(&client("org.omarchy.agent", (0, 35), "2", 1))));
    }

    #[test]
    fn perch_hidden_special_workspace() {
        assert!(!perch_visible(Some(&client("org.omarchy.agent", (0, 35), "special:magic", 0))));
    }

    #[test]
    fn perch_hidden_non_target() {
        assert!(!perch_visible(Some(&client("firefox", (0, 35), "2", 0))));
        assert!(!perch_visible(None));
    }

    #[test]
    fn perch_shown_for_agent_terminals_only() {
        assert!(perch_visible(Some(&client("org.omarchy.agent", (0, 35), "2", 0))));
        assert!(!perch_visible(Some(&client("com.mitchellh.ghostty", (0, 35), "2", 0))), "plain Ghostty is left alone");
    }

    #[test]
    fn corner_right_when_agent_ws_higher() {
        assert_eq!(summons_corner(Some(5), 2), Corner::BottomRight);
    }

    #[test]
    fn corner_left_when_lower() {
        assert_eq!(summons_corner(Some(1), 2), Corner::BottomLeft);
    }

    #[test]
    fn corner_bottom_right_when_same_or_unbound() {
        assert_eq!(summons_corner(Some(2), 2), Corner::BottomRight);
        assert_eq!(summons_corner(None, 2), Corner::BottomRight);
    }
}
