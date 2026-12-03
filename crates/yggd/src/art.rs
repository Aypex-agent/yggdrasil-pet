#![allow(dead_code)] // fields are read by the sprite skins that land after this module
//! Paper-doll art sets: the `parts.json` manifest plus PNG files, loaded into
//! Cairo surfaces. The raven half and the branch half load independently; a
//! missing or broken half logs one line and is `None`, so the caller falls
//! back to the procedural look for it. Format: docs/art-format.md.

use std::fs::File;
use std::io::BufReader;
use std::path::{Component, Path, PathBuf};

use cairo::ImageSurface;
use serde_json::Value;
use ygg_core::config::Config;

pub const RAVEN_PARTS: [&str; 6] = ["tail", "wing_far", "legs", "body", "head", "wing_near"];

pub struct RavenArt {
    pub parts: Vec<Part>,
    pub beak_tip: (f64, f64),
}

pub struct Part {
    pub name: String,
    pub image: ImageSurface,
    pub origin: (f64, f64),
    pub pivot: (f64, f64),
    pub z: i32,
    pub eye_mask: Option<ImageSurface>,
    pub accent_mask: Option<ImageSurface>,
}

pub struct Slice {
    pub image: ImageSurface,
    pub centreline: Vec<(f64, f64)>,
    pub perch: Vec<(f64, f64)>,
}

pub struct BranchArt {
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

/// Load both halves of the set in `dir`. Each half fails alone.
pub fn load_art(dir: &Path) -> (Option<RavenArt>, Option<BranchArt>) {
    let manifest = match read_manifest(dir) {
        Ok(m) => m,
        Err(e) => {
            for half in ["raven", "branch"] {
                eprintln!("yggd: art {}: {e}; using procedural {half}", dir.display());
            }
            return (None, None);
        }
    };
    let raven = report(dir, "raven", manifest.get("raven").ok_or("no \"raven\" section".to_string()).and_then(|v| load_raven(dir, v)));
    let branch = report(dir, "branch", manifest.get("branch").ok_or("no \"branch\" section".to_string()).and_then(|v| load_branch(dir, v)));
    (raven, branch)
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
    Ok(BranchArt {
        height,
        tip: load_slice(dir, "tip", v.get("tip"))?,
        middle: load_slice(dir, "middle", v.get("middle"))?,
        base: load_slice(dir, "base", v.get("base"))?,
    })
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
        drop(cx);
        s.write_to_png(&mut File::create(path).unwrap()).unwrap();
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
        let (r, b) = load_art(t.path());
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
        let (r, _) = load_art(t.path());
        let body = r.unwrap().parts.into_iter().find(|p| p.name == "body").unwrap();
        assert!(body.eye_mask.is_some());
        assert!(body.accent_mask.is_none());
    }

    #[test]
    fn parts_sort_by_z_not_manifest_order() {
        let t = fixture_with(|m| {
            m["raven"]["parts"][0]["z"] = json!(9); // tail now on top
        });
        let (r, _) = load_art(t.path());
        assert_eq!(r.unwrap().parts.last().unwrap().name, "tail");
    }

    #[test]
    fn missing_dir_gives_none_both() {
        let t = tempfile::tempdir().unwrap();
        let (r, b) = load_art(&t.path().join("nope"));
        assert!(r.is_none() && b.is_none());
    }

    #[test]
    fn corrupt_png_drops_only_its_half() {
        let t = tempfile::tempdir().unwrap();
        write_fixture(t.path());
        std::fs::write(t.path().join("branch/middle.png"), b"not a png").unwrap();
        let (r, b) = load_art(t.path());
        assert!(r.is_some());
        assert!(b.is_none());
    }

    #[test]
    fn missing_file_drops_only_its_half() {
        let t = tempfile::tempdir().unwrap();
        write_fixture(t.path());
        std::fs::remove_file(t.path().join("raven/head.png")).unwrap();
        let (r, b) = load_art(t.path());
        assert!(r.is_none());
        assert!(b.is_some());
    }

    #[test]
    fn missing_part_name_rejected() {
        let t = fixture_with(|m| {
            m["raven"]["parts"].as_array_mut().unwrap().pop(); // no wing_near
        });
        let (r, b) = load_art(t.path());
        assert!(r.is_none());
        assert!(b.is_some());
    }

    #[test]
    fn duplicate_z_rejected() {
        let t = fixture_with(|m| m["raven"]["parts"][1]["z"] = json!(0));
        assert!(load_art(t.path()).0.is_none());
    }

    #[test]
    fn unknown_or_duplicate_part_name_rejected() {
        let t = fixture_with(|m| m["raven"]["parts"][1]["name"] = json!("tail"));
        assert!(load_art(t.path()).0.is_none());
    }

    #[test]
    fn mask_size_mismatch_rejected() {
        let t = fixture_with(|m| {
            m["raven"]["parts"][3]["accent_mask"] = json!("raven/body_accent.png");
        });
        png(&t.path().join("raven/body_accent.png"), 21, 30);
        let (r, b) = load_art(t.path());
        assert!(r.is_none());
        assert!(b.is_some());
    }

    #[test]
    fn polyline_not_increasing_rejected() {
        let t = fixture_with(|m| {
            m["branch"]["middle"]["centreline"] = json!([[0, 26], [20, 25], [20, 24], [40, 24]]);
        });
        let (r, b) = load_art(t.path());
        assert!(r.is_some());
        assert!(b.is_none());
    }

    #[test]
    fn polyline_too_short_or_not_spanning_rejected() {
        let t = fixture_with(|m| m["branch"]["tip"]["perch"] = json!([[0, 8]]));
        assert!(load_art(t.path()).1.is_none());
        let t = fixture_with(|m| m["branch"]["tip"]["perch"] = json!([[0, 8], [30, 4]]));
        assert!(load_art(t.path()).1.is_none());
    }

    #[test]
    fn height_out_of_range_rejected() {
        for h in [0, 97] {
            let t = fixture_with(|m| m["branch"]["height"] = json!(h));
            assert!(load_art(t.path()).1.is_none(), "height {h}");
        }
        let t = fixture_with(|m| m["branch"]["height"] = json!(96));
        assert!(load_art(t.path()).1.is_some());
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
        load_art(&dir)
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
        let (r, b) = load_art(t.path());
        assert!(r.is_none() && b.is_none());
        std::fs::write(t.path().join("parts.json"), "{ nope").unwrap();
        let (r, b) = load_art(t.path());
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
