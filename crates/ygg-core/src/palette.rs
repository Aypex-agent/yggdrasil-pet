#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgb(pub f64, pub f64, pub f64);

#[derive(Debug, Clone, PartialEq)]
pub struct Palette {
    pub branch_body: Rgb,
    pub bark: Rgb,
    pub vein_idle: Rgb,
    pub vein_active: Rgb,
    pub raven_body: Rgb,
    pub feather_edge: Rgb,
    pub huginn_idle: Rgb,
    pub huginn_active: Rgb,
    pub muninn_idle: Rgb,
    pub muninn_active: Rgb,
    pub error: Rgb,
    pub sweep: Rgb,
}

/// Linear blend: `t = 0` gives `a`, `t = 1` gives `b`. `t` is clamped.
pub fn mix(a: Rgb, b: Rgb, t: f64) -> Rgb {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    Rgb(
        a.0 + (b.0 - a.0) * t,
        a.1 + (b.1 - a.1) * t,
        a.2 + (b.2 - a.2) * t,
    )
}

/// Parse `#RRGGBB` (the `#` is optional).
pub fn parse_hex(s: &str) -> Option<Rgb> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let ch = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok().map(|v| v as f64 / 255.0);
    Some(Rgb(ch(0)?, ch(2)?, ch(4)?))
}

/// The theme keys the palette reads, with cybr fallbacks.
struct Base {
    background: Rgb,
    lighter_background: Rgb,
    dark_background: Rgb,
    dark_foreground: Rgb,
    bright_foreground: Rgb,
    muted: Rgb,
    selection: Rgb,
    accent: Rgb,
    green: Rgb,
    cyan: Rgb,
    yellow: Rgb,
}

fn cybr_base() -> Base {
    let h = |s: &str| parse_hex(s).unwrap_or(Rgb(0.0, 0.0, 0.0));
    Base {
        background: h("#05070D"),
        lighter_background: h("#1F273F"),
        dark_background: h("#030408"),
        dark_foreground: h("#3A3C46"),
        bright_foreground: h("#C2C5CE"),
        muted: h("#4A5C91"),
        selection: h("#5F0214"),
        accent: h("#EA0026"),
        green: h("#00FF41"),
        cyan: h("#00C5D5"),
        yellow: h("#FCD800"),
    }
}

fn build(b: &Base) -> Palette {
    Palette {
        branch_body: b.background,
        bark: b.lighter_background,
        // muted, dimmed toward the branch body
        vein_idle: mix(b.background, b.muted, 0.7),
        vein_active: b.cyan,
        raven_body: b.dark_background,
        feather_edge: b.dark_foreground,
        huginn_idle: b.selection,
        huginn_active: b.accent,
        muninn_idle: mix(b.background, b.green, 0.2),
        muninn_active: b.green,
        error: b.yellow,
        sweep: b.bright_foreground,
    }
}

impl Palette {
    pub fn fallback_cybr() -> Palette {
        build(&cybr_base())
    }

    /// Read an Omarchy `colors.toml`. Missing, mistyped or malformed keys (or a
    /// file that is not TOML at all) take their cybr value.
    pub fn from_colors_toml(s: &str) -> Palette {
        let mut b = cybr_base();
        if let Ok(t) = s.parse::<toml::Table>() {
            let get = |k: &str, dst: &mut Rgb| {
                if let Some(c) = t.get(k).and_then(|v| v.as_str()).and_then(parse_hex) {
                    *dst = c;
                }
            };
            get("background", &mut b.background);
            get("lighter_background", &mut b.lighter_background);
            get("dark_background", &mut b.dark_background);
            get("dark_foreground", &mut b.dark_foreground);
            get("bright_foreground", &mut b.bright_foreground);
            get("muted", &mut b.muted);
            get("selection", &mut b.selection);
            get("accent", &mut b.accent);
            get("green", &mut b.green);
            get("cyan", &mut b.cyan);
            get("yellow", &mut b.yellow);
        }
        build(&b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COLORS: &str = include_str!("../tests/data/colors.toml");

    fn hex(s: &str) -> Rgb {
        parse_hex(s).unwrap()
    }

    #[test]
    fn palette_from_cybr_colors_toml() {
        let p = Palette::from_colors_toml(COLORS);
        assert_eq!(p.huginn_active, hex("#EA0026"));
        assert_eq!(p.muninn_active, hex("#00FF41"));
        assert_eq!(p.vein_active, hex("#00C5D5"));
        assert_eq!(p.error, hex("#FCD800"));
        assert_eq!(p.sweep, hex("#C2C5CE"));
        assert_eq!(p.huginn_idle, hex("#5F0214"));
        assert_eq!(p.branch_body, hex("#05070D"));
        assert_eq!(p.bark, hex("#1F273F"));
        assert_eq!(p.raven_body, hex("#030408"));
        assert_eq!(p.feather_edge, hex("#3A3C46"));
    }

    #[test]
    fn real_file_matches_fallback() {
        assert_eq!(Palette::from_colors_toml(COLORS), Palette::fallback_cybr());
    }

    #[test]
    fn muninn_idle_is_green_over_background() {
        let p = Palette::fallback_cybr();
        let e = mix(hex("#05070D"), hex("#00FF41"), 0.2);
        assert_eq!(p.muninn_idle, e);
        // close to the spec's #023613
        assert!((p.muninn_idle.1 - 0x36 as f64 / 255.0).abs() < 0.03);
    }

    #[test]
    fn palette_partial_file_falls_back() {
        let p = Palette::from_colors_toml("accent = \"#123456\"\n");
        let mut want = Palette::fallback_cybr();
        want.huginn_active = hex("#123456");
        assert_eq!(p, want);
    }

    #[test]
    fn palette_garbage_falls_back() {
        assert_eq!(Palette::from_colors_toml("}{ not toml \u{0}"), Palette::fallback_cybr());
        assert_eq!(Palette::from_colors_toml(""), Palette::fallback_cybr());
        assert_eq!(
            Palette::from_colors_toml("accent = \"nothex\"\ngreen = 5\n"),
            Palette::fallback_cybr()
        );
    }

    #[test]
    fn mix_endpoints_and_clamp() {
        let a = Rgb(0.0, 0.0, 0.0);
        let b = Rgb(1.0, 0.5, 0.2);
        assert_eq!(mix(a, b, 0.0), a);
        assert_eq!(mix(a, b, 1.0), b);
        assert_eq!(mix(a, b, 2.0), b);
    }
}
