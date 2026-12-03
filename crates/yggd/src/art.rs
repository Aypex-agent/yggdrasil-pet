//! Paper-doll art sets: the `parts.json` manifest plus PNG files, loaded into
//! Cairo surfaces. The raven half and the branch half load independently; a
//! missing or broken half logs one line and is `None`, so the caller falls
//! back to the procedural look for it. Format: docs/art-format.md.

use std::fs::File;
use std::io::BufReader;
use std::path::{Component, Path, PathBuf};

use cairo::{Format, ImageSurface};
use serde_json::Value;
use ygg_core::config::Config;

pub const RAVEN_PARTS: [&str; 6] = ["tail", "wing_far", "legs", "body", "head", "wing_near"];

#[derive(Clone)]
pub struct RavenArt {
    pub parts: Vec<Part>,
    pub beak_tip: (f64, f64),
}

#[derive(Clone)]
pub struct Part {
    pub name: String,
    pub image: ImageSurface,
    pub origin: (f64, f64),
    pub pivot: (f64, f64),
    pub z: i32,
    pub eye_mask: Option<ImageSurface>,
    pub accent_mask: Option<ImageSurface>,
}

/// The raven art per actor. `None` draws that raven procedurally.
pub struct RavenArts {
    pub huginn: Option<RavenArt>,
    pub muninn: Option<RavenArt>,
}

pub struct Slice {
    pub image: ImageSurface,
    pub centreline: Vec<(f64, f64)>,
    pub perch: Vec<(f64, f64)>,
}

pub struct BranchArt {
    /// Validated but not yet read: the band fixes the branch at its bottom half.
    #[allow(dead_code)]
    pub height: f64,
    pub tip: Slice,
    pub middle: Slice,
    pub base: Slice,
}

type Res<T> = Result<T, String>;

/// The art directory: the config's `art_dir`, else
/// `$XDG_DATA_HOME/yggdrasil-pet/art`, else `~/.local/share/yggdrasil-pet/art`;
/// the first that exists.
pub fn art_dir(config: &Config) -> Option<PathBuf> {
    art_dir_in(
        config,
        std::env::var_os("XDG_DATA_HOME").map(PathBuf::from),
        std::env::var_os("HOME").map(PathBuf::from),
    )
}

fn art_dir_in(config: &Config, xdg_data: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    let candidates = [
        config.art_dir.clone(),
        xdg_data.filter(|p| !p.as_os_str().is_empty()).map(|p| p.join("yggdrasil-pet/art")),
        home.map(|h| h.join(".local/share/yggdrasil-pet/art")),
    ];
    candidates.into_iter().flatten().find(|p| p.is_dir())
}

/// Logged when no art directory is found.
pub const NO_ART_MESSAGE: &str = "yggd: no art directory found; using procedural raven and branch";

/// One line when the config names an `art_dir` that is not a directory
/// (the search then falls through to the default locations).
pub fn config_art_dir_warning(config: &Config) -> Option<String> {
    let p = config.art_dir.as_ref().filter(|p| !p.is_dir())?;
    Some(format!("yggd: config art_dir {} is not a directory; ignoring it", p.display()))
}

/// Load the set in `dir`: each raven's art and the branch. Each fails alone.
pub fn load_art(dir: &Path) -> (RavenArts, Option<BranchArt>) {
    let manifest = match read_manifest(dir) {
        Ok(m) => m,
        Err(e) => {
            for half in ["raven", "branch"] {
                eprintln!("yggd: art {}: {e}; using procedural {half}", dir.display());
            }
            return (RavenArts { huginn: None, muninn: None }, None);
        }
    };
    let ravens = load_ravens(dir, &manifest);
    let branch = report(dir, "branch", manifest.get("branch").ok_or("no \"branch\" section".to_string()).and_then(|v| load_branch(dir, v)));
    (ravens, branch)
}

/// One log line for a raven with no `"huginn"`/`"muninn"` section.
fn missing_raven_message(dir: &Path, who: &str) -> String {
    format!("yggd: art {}: no \"{who}\" section; using procedural {who}", dir.display())
}

/// A shared `"raven"` section serves both ravens; else `"huginn"` and
/// `"muninn"` each stand alone. The two styles must not be mixed.
fn load_ravens(dir: &Path, manifest: &Value) -> RavenArts {
    let section = |k: &str| manifest.get(k);
    let (shared, h, m) = (section("raven"), section("huginn"), section("muninn"));
    if shared.is_some() && (h.is_some() || m.is_some()) {
        let e = "\"raven\" cannot be combined with \"huginn\"/\"muninn\"".to_string();
        eprintln!("yggd: art {}: {e}; using procedural raven", dir.display());
        return RavenArts { huginn: None, muninn: None };
    }
    if let Some(v) = shared {
        let art = report(dir, "raven", load_raven(dir, v));
        return RavenArts { huginn: art.clone(), muninn: art };
    }
    if h.is_none() && m.is_none() {
        eprintln!("yggd: art {}: no \"raven\" section; using procedural raven", dir.display());
        return RavenArts { huginn: None, muninn: None };
    }
    let one = |who: &str, v: Option<&Value>| match v {
        Some(v) => report(dir, who, load_raven(dir, v).map_err(|e| format!("{who}: {e}"))),
        None => {
            eprintln!("{}", missing_raven_message(dir, who));
            None
        }
    };
    RavenArts { huginn: one("huginn", h), muninn: one("muninn", m) }
}

fn report<T>(dir: &Path, half: &str, r: Res<T>) -> Option<T> {
    match r {
        Ok(v) => Some(v),
        Err(e) => {
            eprintln!("yggd: art {}: {e}; using procedural {half}", dir.display());
            None
        }
    }
}

fn read_manifest(dir: &Path) -> Res<Value> {
    let path = dir.join("parts.json");
    let text = std::fs::read_to_string(&path).map_err(|e| format!("parts.json: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("parts.json: {e}"))?;
    match v.get("version").and_then(Value::as_i64) {
        Some(1) => Ok(v),
        other => Err(format!("parts.json: unsupported version {other:?}")),
    }
}

fn load_png(dir: &Path, rel: &str) -> Res<ImageSurface> {
    let p = Path::new(rel);
    if p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(format!("{rel}: path must stay inside the art directory"));
    }
    let f = File::open(dir.join(p)).map_err(|e| format!("{rel}: {e}"))?;
    ImageSurface::create_from_png(&mut BufReader::new(f)).map_err(|e| format!("{rel}: {e}"))
}

/// `create_from_png` gives `Format::Rgb24` for a PNG without an alpha channel,
/// which would read as fully opaque. Every raven image and mask needs alpha.
fn require_alpha(what: &str, s: &ImageSurface) -> Res<()> {
    if s.format() == Format::ARgb32 {
        Ok(())
    } else {
        Err(format!("{what}: PNG has no alpha channel"))
    }
}

fn pair(v: Option<&Value>, what: &str) -> Res<(f64, f64)> {
    match v.and_then(Value::as_array).map(Vec::as_slice) {
        Some([a, b]) => match (a.as_f64(), b.as_f64()) {
            (Some(a), Some(b)) if a.is_finite() && b.is_finite() => Ok((a, b)),
            _ => Err(format!("{what}: not two numbers")),
        },
        _ => Err(format!("{what}: expected [x, y]")),
    }
}

fn load_mask(dir: &Path, part: &str, key: &str, v: &Value, image: &ImageSurface) -> Res<Option<ImageSurface>> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(rel)) => {
            let m = load_png(dir, rel)?;
            require_alpha(rel, &m)?;
            if (m.width(), m.height()) != (image.width(), image.height()) {
                return Err(format!("{part}.{key}: {}x{} but the part is {}x{}", m.width(), m.height(), image.width(), image.height()));
            }
            Ok(Some(m))
        }
        Some(_) => Err(format!("{part}.{key}: expected a file name or null")),
    }
}

fn load_raven(dir: &Path, v: &Value) -> Res<RavenArt> {
    let list = v.get("parts").and_then(Value::as_array).ok_or("raven.parts: expected an array")?;
    let mut parts = Vec::with_capacity(list.len());
    for p in list {
        let name = p.get("name").and_then(Value::as_str).ok_or("raven part without a name")?;
        let file = p.get("file").and_then(Value::as_str).ok_or(format!("{name}: no file"))?;
        let z = p
            .get("z")
            .and_then(Value::as_i64)
            .and_then(|z| i32::try_from(z).ok())
            .ok_or(format!("{name}: z must be an integer"))?;
        let origin = pair(p.get("origin"), &format!("{name}.origin"))?;
        let pivot = pair(p.get("pivot"), &format!("{name}.pivot"))?;
        let image = load_png(dir, file)?;
        require_alpha(file, &image)?;
        let eye_mask = load_mask(dir, name, "eye_mask", p, &image)?;
        let accent_mask = load_mask(dir, name, "accent_mask", p, &image)?;
        parts.push(Part { name: name.to_owned(), image, origin, pivot, z, eye_mask, accent_mask });
    }
    let mut names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
    names.sort_unstable();
    let mut want = RAVEN_PARTS;
    want.sort_unstable();
    if names != want {
        return Err(format!("raven parts must be exactly {RAVEN_PARTS:?}, got {names:?}"));
    }
    let mut zs: Vec<i32> = parts.iter().map(|p| p.z).collect();
    zs.sort_unstable();
    if zs.windows(2).any(|w| w[0] == w[1]) {
        return Err("raven part z values must be unique".into());
    }
    parts.sort_by_key(|p| p.z);
    Ok(RavenArt { parts, beak_tip: pair(v.get("beak_tip"), "raven.beak_tip")? })
}

fn polyline(v: Option<&Value>, what: &str, width: f64) -> Res<Vec<(f64, f64)>> {
    let pts = v
        .and_then(Value::as_array)
        .ok_or(format!("{what}: expected an array"))?
        .iter()
        .map(|p| pair(Some(p), what))
        .collect::<Res<Vec<_>>>()?;
    if pts.len() < 2 {
        return Err(format!("{what}: needs at least 2 points"));
    }
    if pts.windows(2).any(|w| w[1].0 <= w[0].0) {
        return Err(format!("{what}: x must be strictly increasing"));
    }
    if pts[0].0 > 0.0 || pts[pts.len() - 1].0 < width {
        return Err(format!("{what}: must span the slice width 0..{width}"));
    }
    Ok(pts)
}

fn load_slice(dir: &Path, name: &str, v: Option<&Value>) -> Res<Slice> {
    let v = v.ok_or(format!("branch.{name}: missing"))?;
    let file = v.get("file").and_then(Value::as_str).ok_or(format!("branch.{name}: no file"))?;
    let image = load_png(dir, file)?;
    require_alpha(file, &image)?;
    let w = f64::from(image.width());
    let centreline = polyline(v.get("centreline"), &format!("branch.{name}.centreline"), w)?;
    let perch = polyline(v.get("perch"), &format!("branch.{name}.perch"), w)?;
    Ok(Slice { image, centreline, perch })
}

fn load_branch(dir: &Path, v: &Value) -> Res<BranchArt> {
    let height = v.get("height").and_then(Value::as_f64).ok_or("branch.height: expected a number")?;
    if !(1.0..=96.0).contains(&height) {
        return Err(format!("branch.height {height} outside 1..=96"));
    }
    let tip = load_slice(dir, "tip", v.get("tip"))?;
    let middle = load_slice(dir, "middle", v.get("middle"))?;
    let base = load_slice(dir, "base", v.get("base"))?;
    // The layout always ends the branch's left in a tip, so it must cover a tile.
    if tip.image.width() < middle.image.width() {
        return Err(format!(
            "branch.tip: tip ({} px) is narrower than the middle ({} px); the tip must be at least as wide",
            tip.image.width(),
            middle.image.width()
        ));
    }
    Ok(BranchArt { height, tip, middle, base })
}

/// A tiny raven art set with known solid colours, for the sprite skin's tests.
#[cfg(test)]
pub(crate) mod sprite_fixture {
    use super::*;
    use cairo::Context;
    use serde_json::json;

    pub const LEGS: (u8, u8, u8) = (200, 40, 40);
    pub const BODY: (u8, u8, u8) = (40, 40, 200);
    pub const TAIL: (u8, u8, u8) = (40, 200, 200);
    pub const WING_FAR: (u8, u8, u8) = (200, 200, 40);
    pub const HEAD: (u8, u8, u8) = (40, 200, 40);
    pub const WING_NEAR: (u8, u8, u8) = (200, 40, 200);
    /// The art's own eye colour (the pipeline's red), shown at rest.
    pub const EYE_ART: (u8, u8, u8) = (255, 0, 64);
    /// The eye's pixel within the head image: its top-right corner, so the
    /// pixels above and to its right (1 and 2 units out) are clear.
    pub const EYE_PIXEL: (i32, i32) = (5, 0);

    fn solid(path: &Path, w: i32, h: i32, c: (u8, u8, u8), only: Option<(i32, i32)>) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let s = ImageSurface::create(Format::ARgb32, w, h).unwrap();
        let cx = Context::new(&s).unwrap();
        cx.set_source_rgb(f64::from(c.0) / 255.0, f64::from(c.1) / 255.0, f64::from(c.2) / 255.0);
        match only {
            Some((x, y)) => cx.rectangle(f64::from(x), f64::from(y), 1.0, 1.0),
            None => cx.rectangle(0.0, 0.0, f64::from(w), f64::from(h)),
        }
        cx.fill().unwrap();
        if only.is_none() {
            // Cairo writes a fully opaque ARGB32 surface as an RGB PNG with
            // no alpha channel; one clear corner keeps the alpha channel.
            cx.set_operator(cairo::Operator::Clear);
            cx.rectangle(0.0, 0.0, 1.0, 1.0);
            cx.fill().unwrap();
        }
        drop(cx);
        s.write_to_png(&mut File::create(path).unwrap()).unwrap();
    }

    /// Repaint one pixel of the PNG at `path` in `c`, fully opaque.
    fn paint_pixel(path: &Path, (x, y): (i32, i32), c: (u8, u8, u8)) {
        let src = ImageSurface::create_from_png(&mut BufReader::new(File::open(path).unwrap())).unwrap();
        let s = ImageSurface::create(Format::ARgb32, src.width(), src.height()).unwrap();
        let cx = Context::new(&s).unwrap();
        cx.set_source_surface(&src, 0.0, 0.0).unwrap();
        cx.paint().unwrap();
        cx.set_operator(cairo::Operator::Source);
        cx.set_source_rgb(f64::from(c.0) / 255.0, f64::from(c.1) / 255.0, f64::from(c.2) / 255.0);
        cx.rectangle(f64::from(x), f64::from(y), 1.0, 1.0);
        cx.fill().unwrap();
        drop(cx);
        s.write_to_png(&mut File::create(path).unwrap()).unwrap();
    }

    pub const TIP_W: i32 = 130;
    pub const MID_W: i32 = 100;
    pub const BASE_W: i32 = 60;
    pub const TIP: (u8, u8, u8) = (200, 40, 40);
    pub const MIDDLE: (u8, u8, u8) = (40, 200, 40);
    pub const BASE: (u8, u8, u8) = (40, 40, 200);

    fn solid_surface(w: i32, h: i32, c: (u8, u8, u8)) -> ImageSurface {
        let s = ImageSurface::create(Format::ARgb32, w, h).unwrap();
        let cx = Context::new(&s).unwrap();
        cx.set_source_rgb(f64::from(c.0) / 255.0, f64::from(c.1) / 255.0, f64::from(c.2) / 255.0);
        cx.paint().unwrap();
        drop(cx);
        s
    }

    /// A three-slice branch with known widths (130, 100, 60), solid colours
    /// and seamless polylines. Tip and middle images are 30 tall, the base 70
    /// (it rises above the 48 px branch). Polyline y is from the image bottom.
    pub fn branch_art() -> BranchArt {
        let slice = |w, h, c, centre: [(f64, f64); 2], perch: [(f64, f64); 2]| Slice {
            image: solid_surface(w, h, c),
            centreline: centre.to_vec(),
            perch: perch.to_vec(),
        };
        BranchArt {
            height: 48.0,
            tip: slice(TIP_W, 30, TIP, [(0.0, -22.0), (130.0, -24.0)], [(0.0, -30.0), (130.0, -30.0)]),
            middle: slice(MID_W, 30, MIDDLE, [(0.0, -24.0), (100.0, -24.0)], [(0.0, -30.0), (100.0, -30.0)]),
            base: slice(BASE_W, 70, BASE, [(0.0, -24.0), (60.0, -30.0)], [(0.0, -30.0), (60.0, -66.0)]),
        }
    }

    /// Writes the raven half (no branch). Feet at the origin, facing right:
    /// legs, body and tail on the ground line; the head sits directly on the
    /// body; the near wing starts over the body with its pivot to its left.
    /// `head.png` is solid HEAD with one `EYE_ART` pixel, and a one-pixel eye
    /// mask over it, at `EYE_PIXEL`.
    pub fn write(dir: &Path) {
        // (name, size, origin, pivot, colour)
        type Spec = (&'static str, (i32, i32), (i32, i32), (i32, i32), (u8, u8, u8));
        let spec: [Spec; 6] = [
            ("tail", (6, 4), (-14, -12), (-8, -10), TAIL),
            ("wing_far", (8, 4), (-6, -16), (-7, -14), WING_FAR),
            ("legs", (6, 4), (-3, -4), (0, -4), LEGS),
            ("body", (16, 10), (-8, -14), (0, -9), BODY),
            ("head", (6, 6), (4, -20), (6, -14), HEAD),
            ("wing_near", (8, 4), (-6, -12), (-7, -10), WING_NEAR),
        ];
        let mut parts = Vec::new();
        for (z, (name, (w, h), origin, pivot, c)) in spec.into_iter().enumerate() {
            solid(&dir.join(format!("raven/{name}.png")), w, h, c, None);
            let mut part = json!({"name": name, "file": format!("raven/{name}.png"),
                "origin": [origin.0, origin.1], "pivot": [pivot.0, pivot.1], "z": z,
                "eye_mask": null, "accent_mask": null});
            if name == "head" {
                paint_pixel(&dir.join("raven/head.png"), EYE_PIXEL, EYE_ART);
                solid(&dir.join("raven/head_eye.png"), w, h, (255, 255, 255), Some(EYE_PIXEL));
                part["eye_mask"] = json!("raven/head_eye.png");
            }
            parts.push(part);
        }
        let m = json!({"version": 1, "raven": {"parts": parts, "beak_tip": [11, -17]}});
        std::fs::write(dir.join("parts.json"), serde_json::to_string_pretty(&m).unwrap()).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cairo::{Context, Format};
    use serde_json::json;

    fn png(path: &Path, w: i32, h: i32) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let s = ImageSurface::create(Format::ARgb32, w, h).unwrap();
        let cx = Context::new(&s).unwrap();
        cx.set_source_rgba(0.2, 0.2, 0.3, 1.0);
        cx.paint().unwrap();
        // Cairo writes a fully opaque surface as an RGB PNG; one clear pixel
        // keeps the alpha channel the loader requires.
        cx.set_operator(cairo::Operator::Clear);
        cx.rectangle(0.0, 0.0, 1.0, 1.0);
        cx.fill().unwrap();
        drop(cx);
        s.write_to_png(&mut File::create(path).unwrap()).unwrap();
    }

    /// Shared-manifest view of `load_art`: both ravens must agree, and the
    /// result is Huginn's, so the older tests read as before.
    fn load(dir: &Path) -> (Option<RavenArt>, Option<BranchArt>) {
        let (r, b) = load_art(dir);
        assert_eq!(r.huginn.is_some(), r.muninn.is_some(), "a shared set gives both ravens or neither");
        (r.huginn, b)
    }

    fn manifest() -> Value {
        let parts: Vec<Value> = RAVEN_PARTS
            .iter()
            .enumerate()
            .map(|(i, n)| {
                json!({"name": n, "file": format!("raven/{n}.png"), "origin": [-10, -20],
                       "pivot": [-5, -10], "z": i, "eye_mask": null, "accent_mask": null})
            })
            .collect();
        let slice = |n: &str| json!({"file": format!("branch/{n}.png"),
                                     "centreline": [[0, 26], [40, 24]], "perch": [[0, 8], [40, 4]]});
        json!({"version": 1,
               "raven": {"parts": parts, "beak_tip": [29, -25]},
               "branch": {"height": 48, "tip": slice("tip"), "middle": slice("middle"), "base": slice("base")}})
    }

    fn write_manifest(dir: &Path, m: &Value) {
        std::fs::write(dir.join("parts.json"), serde_json::to_string_pretty(m).unwrap()).unwrap();
    }

    fn write_fixture(dir: &Path) {
        for n in RAVEN_PARTS {
            png(&dir.join(format!("raven/{n}.png")), 20, 30);
        }
        for n in ["tip", "middle", "base"] {
            png(&dir.join(format!("branch/{n}.png")), 40, 30);
        }
        write_manifest(dir, &manifest());
    }

    /// Fixture whose manifest is edited by `f` before it is written.
    fn fixture_with(f: impl FnOnce(&mut Value)) -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        write_fixture(t.path());
        let mut m = manifest();
        f(&mut m);
        write_manifest(t.path(), &m);
        t
    }

    #[test]
    fn loads_a_valid_set() {
        let t = tempfile::tempdir().unwrap();
        write_fixture(t.path());
        let (r, b) = load(t.path());
        let r = r.expect("raven loads");
        let b = b.expect("branch loads");
        let order: Vec<&str> = r.parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(order, RAVEN_PARTS);
        assert_eq!(r.beak_tip, (29.0, -25.0));
        assert_eq!(r.parts[0].origin, (-10.0, -20.0));
        assert_eq!(r.parts[0].pivot, (-5.0, -10.0));
        assert_eq!((r.parts[0].image.width(), r.parts[0].image.height()), (20, 30));
        assert!(r.parts[0].eye_mask.is_none());
        assert_eq!(b.height, 48.0);
        assert_eq!(b.middle.centreline, vec![(0.0, 26.0), (40.0, 24.0)]);
        assert_eq!(b.base.perch, vec![(0.0, 8.0), (40.0, 4.0)]);
        assert_eq!(b.tip.image.width(), 40);
    }

    #[test]
    fn masks_load_when_sized_right() {
        let t = fixture_with(|m| {
            m["raven"]["parts"][3]["eye_mask"] = json!("raven/body_eye.png");
        });
        png(&t.path().join("raven/body_eye.png"), 20, 30);
        let (r, _) = load(t.path());
        let body = r.unwrap().parts.into_iter().find(|p| p.name == "body").unwrap();
        assert!(body.eye_mask.is_some());
        assert!(body.accent_mask.is_none());
    }

    /// A PNG without an alpha channel loads as `Rgb24`, which would read as
    /// fully opaque; the raven half must be rejected, the branch kept.
    fn rgb_png(path: &Path, w: i32, h: i32) {
        let s = ImageSurface::create(Format::Rgb24, w, h).unwrap();
        s.write_to_png(&mut File::create(path).unwrap()).unwrap();
        let back = ImageSurface::create_from_png(&mut File::open(path).unwrap()).unwrap();
        assert_eq!(back.format(), Format::Rgb24, "fixture really has no alpha");
    }

    #[test]
    fn part_image_without_alpha_rejects_the_raven_half() {
        let t = tempfile::tempdir().unwrap();
        write_fixture(t.path());
        rgb_png(&t.path().join("raven/head.png"), 20, 30);
        let (r, b) = load(t.path());
        assert!(r.is_none());
        assert!(b.is_some());
    }

    #[test]
    fn slice_image_without_alpha_rejects_the_branch_half() {
        let t = tempfile::tempdir().unwrap();
        write_fixture(t.path());
        rgb_png(&t.path().join("branch/middle.png"), 40, 30);
        let (r, b) = load(t.path());
        assert!(r.is_some());
        assert!(b.is_none());
    }

    #[test]
    fn tip_narrower_than_middle_rejects_the_branch_half() {
        let t = tempfile::tempdir().unwrap();
        write_fixture(t.path());
        png(&t.path().join("branch/tip.png"), 30, 30);
        let (r, b) = load(t.path());
        assert!(r.is_some());
        assert!(b.is_none());
        // Equal widths are fine.
        png(&t.path().join("branch/tip.png"), 40, 30);
        assert!(load(t.path()).1.is_some());
    }

    #[test]
    fn mask_without_alpha_rejects_the_raven_half() {
        let t = fixture_with(|m| m["raven"]["parts"][3]["eye_mask"] = json!("raven/body_eye.png"));
        rgb_png(&t.path().join("raven/body_eye.png"), 20, 30);
        let (r, b) = load(t.path());
        assert!(r.is_none());
        assert!(b.is_some());
    }

    #[test]
    fn parts_sort_by_z_not_manifest_order() {
        let t = fixture_with(|m| {
            m["raven"]["parts"][0]["z"] = json!(9); // tail now on top
        });
        let (r, _) = load(t.path());
        assert_eq!(r.unwrap().parts.last().unwrap().name, "tail");
    }

    #[test]
    fn missing_dir_gives_none_both() {
        let t = tempfile::tempdir().unwrap();
        let (r, b) = load(&t.path().join("nope"));
        assert!(r.is_none() && b.is_none());
    }

    #[test]
    fn corrupt_png_drops_only_its_half() {
        let t = tempfile::tempdir().unwrap();
        write_fixture(t.path());
        std::fs::write(t.path().join("branch/middle.png"), b"not a png").unwrap();
        let (r, b) = load(t.path());
        assert!(r.is_some());
        assert!(b.is_none());
    }

    #[test]
    fn missing_file_drops_only_its_half() {
        let t = tempfile::tempdir().unwrap();
        write_fixture(t.path());
        std::fs::remove_file(t.path().join("raven/head.png")).unwrap();
        let (r, b) = load(t.path());
        assert!(r.is_none());
        assert!(b.is_some());
    }

    #[test]
    fn missing_part_name_rejected() {
        let t = fixture_with(|m| {
            m["raven"]["parts"].as_array_mut().unwrap().pop(); // no wing_near
        });
        let (r, b) = load(t.path());
        assert!(r.is_none());
        assert!(b.is_some());
    }

    #[test]
    fn duplicate_z_rejected() {
        let t = fixture_with(|m| m["raven"]["parts"][1]["z"] = json!(0));
        assert!(load(t.path()).0.is_none());
    }

    #[test]
    fn unknown_or_duplicate_part_name_rejected() {
        let t = fixture_with(|m| m["raven"]["parts"][1]["name"] = json!("tail"));
        assert!(load(t.path()).0.is_none());
    }

    #[test]
    fn mask_size_mismatch_rejected() {
        let t = fixture_with(|m| {
            m["raven"]["parts"][3]["accent_mask"] = json!("raven/body_accent.png");
        });
        png(&t.path().join("raven/body_accent.png"), 21, 30);
        let (r, b) = load(t.path());
        assert!(r.is_none());
        assert!(b.is_some());
    }

    #[test]
    fn polyline_not_increasing_rejected() {
        let t = fixture_with(|m| {
            m["branch"]["middle"]["centreline"] = json!([[0, 26], [20, 25], [20, 24], [40, 24]]);
        });
        let (r, b) = load(t.path());
        assert!(r.is_some());
        assert!(b.is_none());
    }

    #[test]
    fn polyline_too_short_or_not_spanning_rejected() {
        let t = fixture_with(|m| m["branch"]["tip"]["perch"] = json!([[0, 8]]));
        assert!(load(t.path()).1.is_none());
        let t = fixture_with(|m| m["branch"]["tip"]["perch"] = json!([[0, 8], [30, 4]]));
        assert!(load(t.path()).1.is_none());
    }

    #[test]
    fn height_out_of_range_rejected() {
        for h in [0, 97] {
            let t = fixture_with(|m| m["branch"]["height"] = json!(h));
            assert!(load(t.path()).1.is_none(), "height {h}");
        }
        let t = fixture_with(|m| m["branch"]["height"] = json!(96));
        assert!(load(t.path()).1.is_some());
    }

    /// A real, loadable PNG sits outside the art dir; only the path guard
    /// can reject a manifest that points at it.
    fn escape_case(file_for: impl FnOnce(&Path) -> String) -> (Option<RavenArt>, Option<BranchArt>) {
        let parent = tempfile::tempdir().unwrap();
        let dir = parent.path().join("art");
        write_fixture(&dir);
        let outside = parent.path().join("outside.png");
        png(&outside, 20, 30);
        let mut m = manifest();
        m["raven"]["parts"][0]["file"] = json!(file_for(&outside));
        write_manifest(&dir, &m);
        load(&dir)
    }

    #[test]
    fn path_escaping_the_art_dir_rejected() {
        let (r, b) = escape_case(|_| "../outside.png".to_owned());
        assert!(r.is_none());
        assert!(b.is_some());
    }

    #[test]
    fn absolute_path_rejected() {
        let (r, b) = escape_case(|p| p.to_str().unwrap().to_owned());
        assert!(r.is_none());
        assert!(b.is_some());
    }

    #[test]
    fn explicit_art_dir_that_is_not_a_directory_warns() {
        let t = tempfile::tempdir().unwrap();
        let bad = t.path().join("typo");
        let c = Config { art_dir: Some(bad.clone()), ..Config::default() };
        let w = config_art_dir_warning(&c).expect("warns");
        assert!(w.contains(bad.to_str().unwrap()) && !w.contains('\n'));
        let ok = Config { art_dir: Some(t.path().into()), ..Config::default() };
        assert_eq!(config_art_dir_warning(&ok), None);
        assert_eq!(config_art_dir_warning(&Config::default()), None);
        assert!(!NO_ART_MESSAGE.contains('\n'));
    }

    #[test]
    fn bad_version_or_json_gives_none_both() {
        let t = fixture_with(|m| m["version"] = json!(2));
        let (r, b) = load(t.path());
        assert!(r.is_none() && b.is_none());
        std::fs::write(t.path().join("parts.json"), "{ nope").unwrap();
        let (r, b) = load(t.path());
        assert!(r.is_none() && b.is_none());
    }

    #[test]
    fn art_dir_prefers_config() {
        let cfg_dir = tempfile::tempdir().unwrap();
        let xdg = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(xdg.path().join("yggdrasil-pet/art")).unwrap();
        let c = Config { art_dir: Some(cfg_dir.path().to_path_buf()), ..Config::default() };
        let got = art_dir_in(&c, Some(xdg.path().to_path_buf()), None);
        assert_eq!(got, Some(cfg_dir.path().to_path_buf()));
    }

    #[test]
    fn art_dir_falls_through_to_xdg_then_home() {
        let xdg = tempfile::tempdir().unwrap();
        let home = tempfile::tempdir().unwrap();
        let c = Config { art_dir: Some(xdg.path().join("missing")), ..Config::default() };
        assert_eq!(art_dir_in(&c, Some(xdg.path().into()), Some(home.path().into())), None);
        std::fs::create_dir_all(home.path().join(".local/share/yggdrasil-pet/art")).unwrap();
        let want = home.path().join(".local/share/yggdrasil-pet/art");
        assert_eq!(art_dir_in(&c, Some(xdg.path().into()), Some(home.path().into())), Some(want));
        std::fs::create_dir_all(xdg.path().join("yggdrasil-pet/art")).unwrap();
        let want = xdg.path().join("yggdrasil-pet/art");
        assert_eq!(art_dir_in(&c, Some(xdg.path().into()), Some(home.path().into())), Some(want));
    }
}

#[cfg(test)]
mod per_raven_tests {
    use super::*;
    use crate::art::sprite_fixture;
    use serde_json::json;

    /// Fixture art on disk with the manifest's `raven` section moved by `f`.
    fn dir_with(f: impl FnOnce(&mut Value)) -> tempfile::TempDir {
        let t = tempfile::tempdir().unwrap();
        sprite_fixture::write(t.path());
        let p = t.path().join("parts.json");
        let mut m: Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
        f(&mut m);
        std::fs::write(&p, serde_json::to_string(&m).unwrap()).unwrap();
        t
    }

    fn split(m: &mut Value) {
        let r = m.as_object_mut().unwrap().remove("raven").unwrap();
        m["huginn"] = r.clone();
        m["muninn"] = r;
    }

    #[test]
    fn shared_raven_gives_both_ravens_the_art() {
        let t = dir_with(|_| {});
        let (r, _) = load_art(t.path());
        let (h, m) = (r.huginn.expect("huginn"), r.muninn.expect("muninn"));
        assert_eq!(h.beak_tip, m.beak_tip);
        assert_eq!(h.parts.len(), 6);
        assert_eq!(m.parts.len(), 6);
    }

    #[test]
    fn per_raven_sections_load_separately() {
        let t = dir_with(|m| {
            split(m);
            m["muninn"]["beak_tip"] = json!([12, -18]);
        });
        let (r, _) = load_art(t.path());
        assert_eq!(r.huginn.expect("huginn").beak_tip, (11.0, -17.0));
        assert_eq!(r.muninn.expect("muninn").beak_tip, (12.0, -18.0));
    }

    #[test]
    fn raven_beside_per_raven_is_rejected() {
        let t = dir_with(|m| {
            let r = m["raven"].clone();
            m["huginn"] = r;
        });
        let (r, b) = load_art(t.path());
        assert!(r.huginn.is_none() && r.muninn.is_none());
        assert!(b.is_none(), "this fixture has no branch section either");
    }

    #[test]
    fn one_per_raven_section_leaves_the_other_procedural() {
        let t = dir_with(|m| {
            split(m);
            m.as_object_mut().unwrap().remove("muninn");
        });
        let (r, _) = load_art(t.path());
        assert!(r.huginn.is_some() && r.muninn.is_none());
    }

    #[test]
    fn each_raven_validates_alone() {
        let t = dir_with(|m| {
            split(m);
            m["muninn"]["parts"].as_array_mut().unwrap().pop(); // no wing_near
        });
        let (r, _) = load_art(t.path());
        assert!(r.huginn.is_some() && r.muninn.is_none());
    }

    #[test]
    fn messages_name_the_raven() {
        assert_eq!(missing_raven_message(Path::new("/a"), "muninn"), "yggd: art /a: no \"muninn\" section; using procedural muninn");
        assert!(!missing_raven_message(Path::new("/a"), "muninn").contains('\n'));
    }
}
