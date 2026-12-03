use serde::Deserialize;

/// Window classes the perch follows: Omarchy's agent terminals only. Plain
/// Ghostty windows are left alone.
pub const TARGET_CLASSES: [&str; 1] = ["org.omarchy.agent"];

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Workspace {
    pub id: i64,
    pub name: String,
}

/// A window as reported by `j/clients` or `j/activewindow`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Client {
    pub address: String,
    pub class: String,
    pub pid: u32,
    pub at: (i32, i32),
    pub size: (i32, i32),
    pub workspace: Workspace,
    pub fullscreen: i32,
    pub monitor: i64,
    #[serde(rename = "focusHistoryID")]
    pub focus_history_id: i64,
}

/// A monitor as reported by `j/monitors`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Monitor {
    pub id: i64,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f64,
    #[serde(rename = "activeWorkspace")]
    pub active_workspace: Workspace,
    pub focused: bool,
}

pub fn is_target(c: &Client) -> bool {
    TARGET_CLASSES.contains(&c.class.as_str())
}

/// Parse `hyprctl activewindow -j`. Hyprland prints `{}` when nothing is
/// focused; that and any malformed input give `None`.
pub fn parse_active_window(s: &str) -> Option<Client> {
    serde_json::from_str(s).ok()
}

pub fn parse_clients(s: &str) -> Result<Vec<Client>, serde_json::Error> {
    serde_json::from_str(s)
}

pub fn parse_monitors(s: &str) -> Result<Vec<Monitor>, serde_json::Error> {
    serde_json::from_str(s)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HyprEvent {
    /// Address in `0x...` form, `None` when focus left every window.
    ActiveWindow(Option<String>),
    OpenWindow(String),
    CloseWindow(String),
    MoveWindow(String),
    Workspace(i64),
    Fullscreen(bool),
    ChangeFloating(String),
    Monitor,
    Other,
}

/// socket2 addresses lack the `0x` that the JSON form has; add it.
fn addr(data: &str) -> String {
    let a = data.split(',').next().unwrap_or("");
    format!("0x{a}")
}

/// Parse one `name>>data` socket2 line. Never panics; unknown lines are `Other`.
pub fn parse_event_line(line: &str) -> HyprEvent {
    let Some((name, data)) = line.split_once(">>") else {
        return HyprEvent::Other;
    };
    match name {
        "activewindowv2" => {
            let a = data.trim();
            if a.is_empty() {
                HyprEvent::ActiveWindow(None)
            } else {
                HyprEvent::ActiveWindow(Some(addr(a)))
            }
        }
        "openwindow" => HyprEvent::OpenWindow(addr(data)),
        "closewindow" => HyprEvent::CloseWindow(addr(data)),
        "movewindow" | "movewindowv2" => HyprEvent::MoveWindow(addr(data)),
        "changefloatingmode" => HyprEvent::ChangeFloating(addr(data)),
        "workspace" | "workspacev2" => match data.split(',').next().and_then(|s| s.trim().parse().ok()) {
            Some(id) => HyprEvent::Workspace(id),
            None => HyprEvent::Other,
        },
        "fullscreen" => HyprEvent::Fullscreen(data.trim() == "1"),
        "focusedmon" | "focusedmonv2" | "monitoradded" | "monitorremoved" | "monitoraddedv2"
        | "monitorremovedv2" => HyprEvent::Monitor,
        _ => HyprEvent::Other,
    }
}

/// Reassembles newline-terminated lines from arbitrary socket reads.
#[derive(Debug, Default)]
pub struct LineBuffer {
    buf: Vec<u8>,
}

const MAX_PENDING: usize = 1 << 16;

impl LineBuffer {
    pub fn push(&mut self, bytes: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(i) = self.buf.iter().position(|&b| b == b'\n') {
            let rest = self.buf.split_off(i + 1);
            self.buf.pop(); // the newline
            out.push(String::from_utf8_lossy(&self.buf).into_owned());
            self.buf = rest;
        }
        if self.buf.len() > MAX_PENDING {
            self.buf.clear(); // runaway line without a newline
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACTIVE: &str = include_str!("../tests/data/activewindow.json");
    const MONITORS: &str = include_str!("../tests/data/monitors.json");

    #[test]
    fn parse_activewindowv2_line() {
        assert_eq!(
            parse_event_line("activewindowv2>>55c5a65eb330"),
            HyprEvent::ActiveWindow(Some("0x55c5a65eb330".into()))
        );
    }

    #[test]
    fn activewindowv2_address_matches_json_form() {
        let c = parse_active_window(ACTIVE).unwrap();
        match parse_event_line("activewindowv2>>55c5a65eb330") {
            HyprEvent::ActiveWindow(Some(a)) => assert_eq!(a, c.address),
            e => panic!("unexpected {e:?}"),
        }
    }

    #[test]
    fn parse_empty_activewindow() {
        assert_eq!(parse_event_line("activewindowv2>>"), HyprEvent::ActiveWindow(None));
    }

    #[test]
    fn parse_unknown_line_is_other() {
        assert_eq!(parse_event_line("somethingnew>>1,2"), HyprEvent::Other);
        assert_eq!(parse_event_line(""), HyprEvent::Other);
        assert_eq!(parse_event_line("no separator"), HyprEvent::Other);
    }

    #[test]
    fn parse_other_events() {
        assert_eq!(
            parse_event_line("openwindow>>55c5,2,org.omarchy.agent,Ghostty"),
            HyprEvent::OpenWindow("0x55c5".into())
        );
        assert_eq!(parse_event_line("closewindow>>55c5"), HyprEvent::CloseWindow("0x55c5".into()));
        assert_eq!(parse_event_line("movewindowv2>>55c5,3,3"), HyprEvent::MoveWindow("0x55c5".into()));
        assert_eq!(parse_event_line("workspace>>3"), HyprEvent::Workspace(3));
        assert_eq!(parse_event_line("workspace>>x"), HyprEvent::Other);
        assert_eq!(parse_event_line("fullscreen>>1"), HyprEvent::Fullscreen(true));
        assert_eq!(parse_event_line("fullscreen>>0"), HyprEvent::Fullscreen(false));
        assert_eq!(
            parse_event_line("changefloatingmode>>55c5,1"),
            HyprEvent::ChangeFloating("0x55c5".into())
        );
        assert_eq!(parse_event_line("focusedmon>>DP-1,2"), HyprEvent::Monitor);
    }

    #[test]
    fn line_buffer_handles_split_reads() {
        let mut b = LineBuffer::default();
        assert!(b.push(b"openwin").is_empty());
        let lines = b.push(b"dow>>a,1,c,t\nfoc");
        assert_eq!(lines, vec!["openwindow>>a,1,c,t".to_string()]);
        let lines = b.push(b"us>>x\n");
        assert_eq!(lines, vec!["focus>>x".to_string()]);
    }

    #[test]
    fn line_buffer_survives_invalid_utf8() {
        let mut b = LineBuffer::default();
        let lines = b.push(&[0xff, 0xfe, b'\n']);
        assert_eq!(lines.len(), 1);
    }

    #[test]
    fn client_json_parses_real_sample() {
        let c = parse_active_window(ACTIVE).unwrap();
        assert_eq!(c.class, "org.omarchy.agent");
        assert_eq!(c.address, "0x55c5a65eb330");
        assert_eq!(c.pid, 250068);
        assert_eq!(c.at, (965, 35));
        assert_eq!(c.size, (950, 1040));
        assert_eq!(c.workspace.id, 2);
        assert_eq!(c.fullscreen, 0);
        assert_eq!(c.focus_history_id, 0);
        assert!(is_target(&c));
    }

    #[test]
    fn activewindow_empty_object_is_none() {
        assert!(parse_active_window("{}").is_none());
        assert!(parse_active_window("garbage").is_none());
        assert!(parse_active_window("").is_none());
    }

    #[test]
    fn clients_list_parses_and_garbage_errs() {
        let list = format!("[{ACTIVE}]");
        assert_eq!(parse_clients(&list).unwrap().len(), 1);
        assert!(parse_clients("nope").is_err());
    }

    #[test]
    fn monitor_json_parses_real_sample() {
        let ms = parse_monitors(MONITORS).unwrap();
        assert_eq!(ms.len(), 1);
        let m = &ms[0];
        assert_eq!(m.name, "DP-1");
        assert_eq!((m.x, m.y, m.width, m.height), (0, 0, 1920, 1080));
        assert_eq!(m.scale, 1.0);
        assert_eq!(m.active_workspace.id, 4);
        assert!(m.focused);
    }

    #[test]
    fn non_target_class() {
        let mut c = parse_active_window(ACTIVE).unwrap();
        c.class = "firefox".into();
        assert!(!is_target(&c));
        c.class = "com.mitchellh.ghostty".into();
        assert!(!is_target(&c), "plain Ghostty is not a target");
        c.class = "org.omarchy.agent".into();
        assert!(is_target(&c));
    }
}
