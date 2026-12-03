//! The perch scene: the branch and the two ravens. What they do lives here;
//! how they look is a skin (`skin.rs`): procedural shapes or paper-doll art.

pub mod branch;
pub mod procedural_branch;
pub mod procedural_raven;
pub mod raven;
pub mod shapes;
pub mod skin;
pub mod sprite_branch;
pub mod sprite_raven;

use gtk4::cairo::Context;
use ygg_core::geometry::Rect;
use ygg_core::palette::Palette;
use ygg_core::protocol::Actor;
use ygg_core::session::PerchView;

use std::rc::Rc;

use branch::Branch;
use raven::Raven;
use skin::{BranchSkin, RavenSkin};

/// What an actor sees each frame. `band` is in surface coordinates; actors
/// draw in band coordinates (origin at the band's top-left).
#[derive(Clone)]
pub struct SceneState {
    pub view: PerchView,
    pub band: Rect,
    pub lanes: Vec<(i32, i32)>,
    /// Seconds since the renderer last saw the state or lead change.
    pub t: f64,
    pub focused_on_attention: bool,
    /// The branch's upper edge, left to right: where feet rest. `Scene`
    /// fills it from the branch before the ravens update.
    pub perch: Rc<[(f64, f64)]>,
}

/// One drawable, animated thing in the scene. Its look comes from a skin: a
/// new look implements `RavenSkin` or `BranchSkin`, not this.
pub trait SceneActor {
    fn update(&mut self, dt: f64, scene: &SceneState);
    fn draw(&self, cr: &Context, pal: &Palette);
    fn is_animating(&self) -> bool;
    /// Seconds until the drawn pose next changes if the view stays the same,
    /// or `None` while something moves and needs every frame. The default
    /// never sleeps.
    fn next_change(&self) -> Option<f64> {
        None
    }
}

/// Flight lanes are monitor x-ranges; the actors work in surface coordinates,
/// and the surface sits at monitor-relative `surface_x`.
pub fn lanes_to_surface(lanes: &[(i32, i32)], surface_x: i32) -> Vec<(i32, i32)> {
    lanes.iter().map(|&(a, b)| (a - surface_x, b - surface_x)).collect()
}

pub struct Scene {
    branch: Branch,
    ravens: [Raven; 2],
}

impl Scene {
    /// Each raven wears its own skin.
    pub fn new(huginn_skin: Rc<dyn RavenSkin>, muninn_skin: Rc<dyn RavenSkin>, branch_skin: Rc<dyn BranchSkin>) -> Scene {
        Scene {
            branch: Branch::new(branch_skin),
            ravens: [Raven::new(Actor::Huginn, huginn_skin), Raven::new(Actor::Muninn, muninn_skin)],
        }
    }

    pub fn update(&mut self, dt: f64, s: &SceneState) {
        self.branch.update(dt, s);
        let mut s = s.clone();
        s.perch = self.branch.perch_line();
        for r in &mut self.ravens {
            r.update(dt, &s);
        }
    }

    /// Draw into band coordinates: the caller has translated to the band origin.
    pub fn draw(&self, cr: &Context, pal: &Palette) {
        self.branch.draw(cr, pal);
        for r in &self.ravens {
            r.draw(cr, pal);
        }
    }

    /// Quantized snapshot of everything drawn. Equal keys mean the next frame
    /// would look the same, so the repaint can be skipped.
    pub fn pose_key(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        self.branch.pose_key().hash(&mut h);
        for r in &self.ravens {
            r.pose_key().hash(&mut h);
        }
        h.finish()
    }

    pub fn is_animating(&self) -> bool {
        self.branch.is_animating() || self.ravens.iter().any(|r| r.is_animating())
    }

    /// Seconds until the next pose change if nothing moves, else `None`:
    /// the renderer can sleep that long instead of ticking every frame.
    pub fn next_change(&self) -> Option<f64> {
        let mut next = self.branch.next_change()?;
        for r in &self.ravens {
            next = next.min(r.next_change()?);
        }
        Some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use procedural_branch::ProceduralBranch;
    use procedural_raven::ProceduralRaven;
    use std::time::Instant;
    use ygg_core::protocol::EventKind;

    pub(crate) fn state(kind: EventKind, t: f64) -> SceneState {
        SceneState {
            view: PerchView { state: kind, lead: None, since: Instant::now() },
            band: Rect { x: 0, y: 35, w: 900, h: 96 },
            lanes: Vec::new(),
            t,
            focused_on_attention: false,
            perch: Rc::from([]),
        }
    }

    const FRAME: f64 = 1.0 / 30.0;

    /// A skin that records the `who` of every pose it is asked to draw.
    struct Recorder(std::cell::RefCell<Vec<Actor>>);

    impl RavenSkin for Recorder {
        fn draw(&self, _: &Context, _: &Palette, pose: &skin::RavenPose) {
            self.0.borrow_mut().push(pose.who);
        }
        fn metrics(&self) -> skin::RavenMetrics {
            ProceduralRaven.metrics()
        }
    }

    #[test]
    fn each_raven_draws_with_its_own_skin() {
        let (h, m) = (Rc::new(Recorder(Default::default())), Rc::new(Recorder(Default::default())));
        let mut s = Scene::new(h.clone(), m.clone(), Rc::new(ProceduralBranch));
        s.update(0.0, &state(EventKind::Idle, 0.0));
        let surf = gtk4::cairo::ImageSurface::create(gtk4::cairo::Format::ARgb32, 900, 200).unwrap();
        s.draw(&Context::new(&surf).unwrap(), &Palette::fallback_cybr());
        assert_eq!(*h.0.borrow(), [Actor::Huginn]);
        assert_eq!(*m.0.borrow(), [Actor::Muninn]);
    }

    #[test]
    fn scene_sleeps_only_when_nothing_moves() {
        let mut s = Scene::new(Rc::new(ProceduralRaven), Rc::new(ProceduralRaven), Rc::new(ProceduralBranch));
        for n in 0..90 {
            s.update(FRAME, &state(EventKind::Idle, n as f64 * FRAME));
        }
        // Settled Idle may sleep; the first quirk is at least 6 s away.
        assert!(!s.is_animating());
        assert!(s.next_change().is_some_and(|d| d > 0.0));
        for k in [EventKind::Thinking, EventKind::MemoryRead, EventKind::ToolExec] {
            let mut s = Scene::new(Rc::new(ProceduralRaven), Rc::new(ProceduralRaven), Rc::new(ProceduralBranch));
            for n in 0..30 {
                s.update(FRAME, &state(k, n as f64 * FRAME));
                assert_eq!(s.next_change(), None, "{k:?} frame {n}");
            }
        }
    }

    /// Run `secs` of `kind`, either ticking every frame or sleeping whenever
    /// the scene allows it. Returns, for every component of every actor's pose
    /// key (branch, then each raven), each distinct value and when it appeared.
    fn timeline(kind: EventKind, secs: f64, sleep: bool) -> Vec<Vec<(f64, i32)>> {
        let mut s = Scene::new(Rc::new(ProceduralRaven), Rc::new(ProceduralRaven), Rc::new(ProceduralBranch));
        let mut t = 0.0;
        let mut out: Vec<Vec<(f64, i32)>> = Vec::new();
        s.update(0.0, &state(kind, t));
        loop {
            let keys: Vec<i32> =
                s.branch.pose_key().into_iter().chain(s.ravens.iter().flat_map(|r| r.pose_key())).collect();
            out.resize(keys.len(), Vec::new());
            for (o, k) in out.iter_mut().zip(keys) {
                if o.last().is_none_or(|l| l.1 != k) {
                    o.push((t, k));
                }
            }
            if t >= secs {
                return out;
            }
            let dt = match s.next_change() {
                Some(d) if sleep => d + 0.001,
                _ => FRAME,
            };
            t += dt;
            s.update(dt, &state(kind, t));
        }
    }

    #[test]
    fn sleeping_keeps_the_same_timeline() {
        // Idle has breathing and quirks; Attention (unfocused) only breathing.
        for kind in [EventKind::Idle, EventKind::Attention] {
            let tick = timeline(kind, 40.0, false);
            let slept = timeline(kind, 40.0, true);
            let changes: usize = tick.iter().map(Vec::len).sum();
            assert!(changes > 60, "{kind:?}: only {changes} changes");
            for (n, (a, b)) in tick.iter().zip(&slept).enumerate() {
                // Leave out the last second: one run may stop just past a change.
                let a: Vec<_> = a.iter().filter(|e| e.0 < 39.0).collect();
                let b: Vec<_> = b.iter().filter(|e| e.0 < 39.0).collect();
                assert_eq!(a.len(), b.len(), "{kind:?} key {n}: number of changes");
                for (&&(ta, ka), &&(tb, kb)) in a.iter().zip(&b) {
                    assert_eq!(ka, kb, "{kind:?} key {n} at {ta:.3}/{tb:.3}");
                    // Ticking sees a change up to a frame late, and each quirk's
                    // countdown restarts from that late frame, so quirks drift
                    // a little; sleeping wakes on the change itself.
                    assert!((ta - tb).abs() <= 2.0 * FRAME, "{kind:?} key {n}: {ta:.3} vs {tb:.3}");
                }
            }
        }
    }

    /// Profile: `cargo test --release -p yggd bench_frame_cost -- --ignored --nocapture`.
    /// Mean microseconds per frame, split by part, on a 1910x96 offscreen band.
    #[test]
    #[ignore]
    fn bench_frame_cost() {
        use gtk4::cairo::{Context, Format, ImageSurface};
        let pal = Palette::fallback_cybr();
        let surface = ImageSurface::create(Format::ARgb32, 1910, 96).unwrap();
        let cr = Context::new(&surface).unwrap();
        const N: u32 = 600;
        type Mk = fn() -> Rc<dyn BranchSkin>;
        let skins: [(&str, Mk); 2] = [
            ("procedural", || Rc::new(ProceduralBranch)),
            ("sprite", || Rc::new(sprite_branch::SpriteBranch::new(crate::art::sprite_fixture::branch_art()))),
        ];
        for ((name, mk), (kind, w)) in skins.into_iter().flat_map(|sk| {
            [EventKind::Idle, EventKind::Thinking, EventKind::MemoryRead, EventKind::ToolExec]
                .into_iter()
                .flat_map(move |k| [(k, 900), (k, 1910)])
                .map(move |kw| (sk, kw))
        }) {
            let mut st = state(kind, 0.0);
            st.band.w = w;
            let mut s = Scene::new(Rc::new(ProceduralRaven), Rc::new(ProceduralRaven), mk());
            let (mut upd, mut body, mut branch, mut ravens) = (0.0, 0.0, 0.0, 0.0);
            for n in 0..N {
                st.t = n as f64 * FRAME;
                let t = Instant::now();
                s.update(FRAME, &st);
                upd += t.elapsed().as_secs_f64();
                cr.set_operator(gtk4::cairo::Operator::Clear);
                let _ = cr.paint();
                cr.set_operator(gtk4::cairo::Operator::Over);
                let t = Instant::now();
                s.branch.paint_body(&cr, &pal);
                body += t.elapsed().as_secs_f64();
                let t = Instant::now();
                s.branch.draw(&cr, &pal);
                branch += t.elapsed().as_secs_f64();
                let t = Instant::now();
                for r in &s.ravens {
                    r.draw(&cr, &pal);
                }
                ravens += t.elapsed().as_secs_f64();
            }
            let us = |x: f64| x / N as f64 * 1e6;
            println!(
                "{name} {kind:?} w={w}: update {:.0} us, body blit {:.0} us, branch total {:.0} us (cyber {:.0}), ravens {:.0} us",
                us(upd), us(body), us(branch), us(branch - body), us(ravens)
            );
        }
    }

    /// A manual check of a packed art dir, not a regression test: renders the
    /// whole band (branch + both ravens, settled) at a few widths, idle and
    /// thinking, at 1x and 3x, into `YGGD_ART_CHECK_OUT` (default `/tmp`):
    /// `YGGD_ART_CHECK_DIR=/path cargo test -p yggd band_check -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs YGGD_ART_CHECK_DIR"]
    fn band_check() {
        use gtk4::cairo::{Context, Filter, Format, ImageSurface, SurfacePattern};
        let Ok(dir) = std::env::var("YGGD_ART_CHECK_DIR") else { return };
        let out = std::path::PathBuf::from(std::env::var("YGGD_ART_CHECK_OUT").unwrap_or_else(|_| "/tmp".into()));
        let (ravens, branch) = crate::art::load_art(std::path::Path::new(&dir));
        let raven = |a: Option<crate::art::RavenArt>| -> Rc<dyn RavenSkin> {
            match a {
                Some(a) => Rc::new(sprite_raven::SpriteRaven::new(a)),
                None => Rc::new(ProceduralRaven),
            }
        };
        let (h, m) = (raven(ravens.huginn), raven(ravens.muninn));
        let b: Rc<dyn BranchSkin> = match branch {
            Some(a) => Rc::new(sprite_branch::SpriteBranch::new(a)),
            None => Rc::new(ProceduralBranch),
        };
        let pal = Palette::fallback_cybr();
        for w in [640, 950, 1910] {
            for kind in [EventKind::Idle, EventKind::Thinking] {
                let mut st = state(kind, 0.0);
                st.band.w = w;
                let mut s = Scene::new(h.clone(), m.clone(), b.clone());
                for n in 0..90 {
                    st.t = f64::from(n) * FRAME;
                    s.update(FRAME, &st);
                }
                let band = ImageSurface::create(Format::ARgb32, w, 96).unwrap();
                {
                    let cr = Context::new(&band).unwrap();
                    cr.set_source_rgb(0.06, 0.08, 0.13);
                    cr.paint().unwrap();
                    s.draw(&cr, &pal);
                }
                for scale in [1, 3] {
                    let surf = ImageSurface::create(Format::ARgb32, w * scale, 96 * scale).unwrap();
                    {
                        let cr = Context::new(&surf).unwrap();
                        cr.scale(f64::from(scale), f64::from(scale));
                        let p = SurfacePattern::create(&band);
                        p.set_filter(Filter::Nearest);
                        cr.set_source(&p).unwrap();
                        cr.paint().unwrap();
                    }
                    let path = out.join(format!("band_{w}_{kind:?}_{scale}x.png").to_lowercase());
                    surf.write_to_png(&mut std::fs::File::create(&path).unwrap()).unwrap();
                    println!("wrote {}", path.display());
                }
            }
        }
    }

    /// A sloped-middle branch (so each tile is a saw tooth, far from a
    /// straight line) drawn offscreen: the vein rails must sit at centreline
    /// y +/- 6 and not at the straight-line position. With `YGG_RENDER_DIR`
    /// set, the renders are also written there for a look.
    #[test]
    fn cyber_layer_follows_the_art_centreline() {
        use crate::art::sprite_fixture::{BASE_W, MID_W, MIDDLE, TIP_W, branch_art};
        use gtk4::cairo::{Context, Format, ImageSurface};
        let pal = Palette::fallback_cybr();
        let bottom = 96.0;
        for w in [950, 1910] {
            let mut art = branch_art();
            // A tall middle, so the rails ride over body, not empty band.
            let tall = ImageSurface::create(Format::ARgb32, 100, 90).unwrap();
            let c = Context::new(&tall).unwrap();
            c.set_source_rgb(f64::from(MIDDLE.0) / 255.0, f64::from(MIDDLE.1) / 255.0, f64::from(MIDDLE.2) / 255.0);
            c.paint().unwrap();
            drop(c);
            art.middle.image = tall;
            art.middle.centreline = vec![(0.0, -60.0), (100.0, -30.0)];
            let skin = Rc::new(sprite_branch::SpriteBranch::new(art));
            let mut st = state(EventKind::Idle, 0.0);
            st.band.w = w;
            let mut s = Scene::new(Rc::new(ProceduralRaven), Rc::new(ProceduralRaven), skin.clone());
            s.update(FRAME, &st);
            let mut surface = ImageSurface::create(Format::ARgb32, w, 96).unwrap();
            let cr = Context::new(&surface).unwrap();
            s.branch.draw(&cr, &pal);
            drop(cr);
            if let Some(dir) = std::env::var_os("YGG_RENDER_DIR") {
                let mut f = std::fs::File::create(std::path::Path::new(&dir).join(format!("ygg-sprite-branch-{w}.png"))).unwrap();
                surface.write_to_png(&mut f).unwrap();
            }
            let centre = skin.centreline(f64::from(w), branch::top(96.0), branch::height(96.0));
            let straight = bottom - 24.0;
            surface.flush();
            let stride = surface.stride() as usize;
            let data = surface.data().unwrap();
            // Any pixel within +/-2 rows of `y` at column `x` that is not plain body.
            let vein_near = |x: usize, y: f64| {
                (-2..=2).any(|d| {
                    let row = (y.round() as i32 + d) as usize;
                    let i = row * stride + x * 4;
                    let (r, g, b) = (data[i + 2], data[i + 1], data[i]);
                    let diff = |a: u8, c: u8| i32::from(a).abs_diff(i32::from(c));
                    diff(r, MIDDLE.0).max(diff(g, MIDDLE.1)).max(diff(b, MIDDLE.2)) > 30
                })
            };
            // Columns inside even vein steps (rails at +/-6, flat from 128j + 12
            // to 128j + 52) whose flat span lies wholly within one whole middle
            // tile (a rail is straight between its vertices), 5..=45 into it,
            // where the centreline is far from straight.
            let tiles: Vec<f64> = sprite_branch::layout(f64::from(w), f64::from(TIP_W), f64::from(MID_W), f64::from(BASE_W))
                .into_iter()
                .filter(|p| p.0 == sprite_branch::SliceKind::Middle && p.2 == 0.0)
                .map(|p| p.1)
                .collect();
            let cols: Vec<usize> = (0..w as usize)
                .filter(|&x| (14..=50).contains(&(x % 128)))
                .filter(|&x| {
                    let flat = ((x / 128 * 128 + 12) as f64, (x / 128 * 128 + 52) as f64);
                    tiles.iter().any(|&t| t <= flat.0 && flat.1 <= t + f64::from(MID_W) && (5.0..=45.0).contains(&(x as f64 - t)))
                })
                .collect();
            assert!(cols.len() >= 20, "w={w}: only {} columns to check", cols.len());
            for x in cols {
                let cy = skin::y_at(&centre, x as f64);
                assert!((cy - straight).abs() > 8.0, "w={w} x={x}: centreline too close to straight to tell");
                for off in [-6.0, 6.0] {
                    assert!(vein_near(x, cy + off), "w={w} x={x}: no vein at centre{off:+}");
                    assert!(!vein_near(x, straight + off), "w={w} x={x}: vein at the straight position");
                }
            }
        }
    }
}
