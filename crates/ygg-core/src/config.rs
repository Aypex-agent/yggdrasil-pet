use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    pub pad: i32,
    pub offset_y: i32,
    pub lanes: Vec<(i32, i32)>,
    pub fps_active: u32,
    pub fps_idle: u32,
    /// Milliseconds the perch takes to ease toward a new rect; 0 snaps.
    pub ease_ms: u32,
    /// Seconds without an event before Thinking or MemoryRead shows as Idle.
    pub stale_thinking_s: u32,
    /// Seconds without an event before ToolExec shows as Idle.
    pub stale_tool_s: u32,
    /// Directory holding the paper-doll art set; `None` searches the data dir.
    pub art_dir: Option<PathBuf>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            pad: 96,
            offset_y: 0,
            lanes: Vec::new(),
            fps_active: 60,
            fps_idle: 30,
            ease_ms: 380,
            stale_thinking_s: 180,
            stale_tool_s: 600,
            art_dir: None,
        }
    }
}

fn int(v: &toml::Value) -> Option<i32> {
    v.as_integer().and_then(|i| i32::try_from(i).ok())
}

fn lanes(v: &toml::Value) -> Option<Vec<(i32, i32)>> {
    v.as_array()?
        .iter()
        .map(|p| match p.as_array()?.as_slice() {
            [a, b] => Some((int(a)?, int(b)?)),
            _ => None,
        })
        .collect()
}

impl Config {
    /// Missing or mistyped keys keep their defaults; unparseable input gives
    /// `Default`.
    pub fn from_toml(s: &str) -> Config {
        let mut c = Config::default();
        let Ok(t) = s.parse::<toml::Table>() else {
            return c;
        };
        if let Some(v) = t.get("pad").and_then(int) {
            c.pad = v;
        }
        if let Some(v) = t.get("offset_y").and_then(int) {
            c.offset_y = v;
        }
        let uint = |k: &str| t.get(k).and_then(int).and_then(|v| u32::try_from(v).ok());
        if let Some(v) = uint("fps_active") {
            c.fps_active = v;
        }
        if let Some(v) = uint("fps_idle") {
            c.fps_idle = v;
        }
        if let Some(v) = uint("ease_ms") {
            c.ease_ms = v;
        }
        if let Some(v) = uint("stale_thinking_s") {
            c.stale_thinking_s = v;
        }
        if let Some(v) = uint("stale_tool_s") {
            c.stale_tool_s = v;
        }
        if let Some(v) = t.get("art_dir").and_then(|v| v.as_str()).filter(|v| !v.is_empty()) {
            c.art_dir = Some(PathBuf::from(v));
        }
        if let Some(v) = t.get("lanes").and_then(lanes) {
            c.lanes = v;
        }
        c
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults() {
        let c = Config::default();
        assert_eq!(c.pad, 96);
        assert_eq!(c.offset_y, 0);
        assert!(c.lanes.is_empty());
        assert_eq!(c.fps_active, 60);
        assert_eq!(c.fps_idle, 30);
        assert_eq!(c.ease_ms, 380);
        assert_eq!(c.stale_thinking_s, 180);
        assert_eq!(c.stale_tool_s, 600);
    }

    #[test]
    fn config_stale_timeouts() {
        let c = Config::from_toml("stale_thinking_s = 60\nstale_tool_s = 1200\n");
        assert_eq!((c.stale_thinking_s, c.stale_tool_s), (60, 1200));
        let bad = Config::from_toml("stale_thinking_s = -1\nstale_tool_s = \"x\"\n");
        assert_eq!((bad.stale_thinking_s, bad.stale_tool_s), (180, 600));
    }

    #[test]
    fn config_partial_overrides_pad() {
        let c = Config::from_toml("pad = 120\n");
        assert_eq!(c, Config { pad: 120, ..Config::default() });
    }

    #[test]
    fn config_garbage_is_default() {
        assert_eq!(Config::from_toml("}{ garbage"), Config::default());
        assert_eq!(Config::from_toml(""), Config::default());
    }

    #[test]
    fn config_wrong_types_fall_back_per_key() {
        let c = Config::from_toml("pad = \"big\"\noffset_y = -4\nfps_idle = -1\n");
        assert_eq!(c.pad, 96);
        assert_eq!(c.offset_y, -4);
        assert_eq!(c.fps_idle, 30);
    }

    #[test]
    fn config_ease_ms() {
        assert_eq!(Config::from_toml("ease_ms = 0\n").ease_ms, 0);
        assert_eq!(Config::from_toml("ease_ms = 300\n").ease_ms, 300);
        assert_eq!(Config::from_toml("ease_ms = -5\n").ease_ms, 380);
    }

    #[test]
    fn config_art_dir() {
        assert_eq!(Config::default().art_dir, None);
        let c = Config::from_toml("art_dir = \"/x/art\"\n");
        assert_eq!(c.art_dir, Some(PathBuf::from("/x/art")));
        assert_eq!(Config::from_toml("art_dir = 3\n").art_dir, None);
        assert_eq!(Config::from_toml("art_dir = \"\"\n").art_dir, None);
    }

    #[test]
    fn config_lanes() {
        let c = Config::from_toml("lanes = [[10, 40], [60, 90]]\n");
        assert_eq!(c.lanes, vec![(10, 40), (60, 90)]);
        let bad = Config::from_toml("lanes = [[1], 3]\n");
        assert!(bad.lanes.is_empty());
    }

    #[test]
    fn example_file_equals_defaults() {
        let s = include_str!("../../../config/config.example.toml");
        assert_eq!(Config::from_toml(s), Config::default());
    }
}
