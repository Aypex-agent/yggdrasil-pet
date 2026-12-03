//! The cyber-Yggdrasil branch: bark body, circuit veins, runes, and the
//! per-state vein effects (pulses, sweep, error flicker).

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::cairo::{Context, Format, ImageSurface};
use ygg_core::palette::{Palette, Rgb};
use ygg_core::protocol::{Actor, EventKind};

use super::shapes::{chamfer_poly, set_rgb};
use super::skin::{BranchSkin, y_at};
use super::{SceneActor, SceneState};

/// Height of the branch in a band `band_h` px tall: its bottom half. The
/// headroom above takes the rest.
pub fn height(band_h: f64) -> f64 {
    (band_h / 2.0).floor().max(0.0)
}

/// Y of the branch top in a band `band_h` px tall.
pub fn top(band_h: f64) -> f64 {
    band_h.max(0.0) - height(band_h)
}

const SWEEP_SECS: f64 = 0.8;
const FLICKER_SECS: f64 = 0.6;
const PULSE_SPEED: f64 = 260.0;
const PULSES: usize = 3;
const VEIN_STEP: f64 = 64.0;
const RUNE_STEP: f64 = 112.0;

/// X of the lead travelling pulse at `t` seconds into ToolExec, for a branch
/// `w` wide. The ravens face it.
pub fn pulse_x(t: f64, w: f64) -> f64 {
    pulse_pos(t, w, 0)
}

fn pulse_pos(t: f64, w: f64, k: usize) -> f64 {
    let span = w + 120.0;
    (t * PULSE_SPEED + k as f64 * span / PULSES as f64).rem_euclid(span) - 60.0
}

/// True during the "on" beats of the error flicker (3 flashes in 0.6 s).
pub fn flicker_on(t: f64) -> bool {
    t < FLICKER_SECS && ((t / 0.1) as u32).is_multiple_of(2)
}

/// The painted body and what it was painted for.
struct BodyCache {
    key: (f64, f64, f64, Palette, (f64, f64)),
    surface: ImageSurface,
}

pub struct Branch {
    skin: Rc<dyn BranchSkin>,
    centre: Vec<(f64, f64)>,
    perch: Rc<[(f64, f64)]>,
    cache: RefCell<Option<BodyCache>>,
    w: f64,
    /// Y of the branch top and its height: the band is `top + height` tall.
    top: f64,
    height: f64,
    state: EventKind,
    lead: Actor,
    t: f64,
}

impl Branch {
    pub fn new(skin: Rc<dyn BranchSkin>) -> Branch {
        Branch {
            skin,
            centre: Vec::new(),
            perch: Rc::from([]),
            cache: RefCell::new(None),
            w: 0.0,
            top: 0.0,
            height: 0.0,
            state: EventKind::Idle,
            lead: Actor::Huginn,
            t: 0.0,
        }
    }

    /// The upper edge feet rest on, as of the last update.
    pub fn perch_line(&self) -> Rc<[(f64, f64)]> {
        self.perch.clone()
    }

    /// Quantized look of the branch: state effects at whole-pixel steps.
    pub fn pose_key(&self) -> [i32; 6] {
        let w = self.w as i32;
        let fx = match self.state {
            EventKind::ToolExec => (0..PULSES).map(|k| pulse_pos(self.t, self.w, k).round() as i32).sum(),
            EventKind::Complete if self.t < SWEEP_SECS => ((self.t / SWEEP_SECS) * (self.w + 90.0)).round() as i32,
            EventKind::Error if self.t < FLICKER_SECS => 1 + flicker_on(self.t) as i32,
            _ => 0,
        };
        [w, self.top as i32, self.height as i32, self.state as i32, self.lead as i32, fx]
    }

    /// Circuit veins: two rails with right-angle steps and diamond nodes.
    fn vein_path(&self, cr: &Context) {
        for (off, dy) in RAILS {
            let pts = rail_points(&self.centre, self.w, off, dy);
            cr.move_to(pts[0].0, pts[0].1);
            for p in &pts[1..] {
                cr.line_to(p.0, p.1);
            }
        }
    }

    fn nodes(&self, cr: &Context) {
        let mut x = VEIN_STEP;
        while x < self.w {
            for (off, _) in RAILS {
                let y = y_at(&self.centre, x) + off;
                chamfer_poly(cr, &[(x, y - 3.0), (x + 3.0, y), (x, y + 3.0), (x - 3.0, y)]);
            }
            x += VEIN_STEP;
        }
    }

    fn runes(&self, cr: &Context, color: Rgb, alpha: f64) {
        set_rgb(cr, color, alpha);
        cr.set_line_width(1.5);
        let mut x = 50.0;
        let mut n = 0usize;
        while x < self.w - 30.0 {
            rune(cr, x, y_at(&self.centre, x), n);
            let _ = cr.stroke();
            x += RUNE_STEP;
            n += 1;
        }
    }

    /// Paint the skin's body, or blit it if nothing it depends on changed.
    pub(super) fn paint_body(&self, cr: &Context, pal: &Palette) {
        let scale = cr.target().device_scale();
        let key = (self.w, self.top, self.height, pal.clone(), scale);
        let mut cache = self.cache.borrow_mut();
        if cache.as_ref().is_none_or(|c| c.key != key) {
            // Match the target's device scale so a scaled output stays crisp.
            let size = ((self.w * scale.0).ceil() as i32, ((self.top + self.height) * scale.1).ceil() as i32);
            let painted = ImageSurface::create(Format::ARgb32, size.0, size.1).ok().and_then(|surface| {
                surface.set_device_scale(scale.0, scale.1);
                let bc = Context::new(&surface).ok()?;
                self.skin.body(&bc, pal, self.w, self.top, self.height);
                drop(bc);
                Some(surface)
            });
            *cache = painted.map(|surface| BodyCache { key, surface });
        }
        match cache.as_ref() {
            Some(c) => {
                if cr.set_source_surface(&c.surface, 0.0, 0.0).is_ok() {
                    let _ = cr.paint();
                }
            }
            // No surface to cache into: paint straight.
            None => self.skin.body(cr, pal, self.w, self.top, self.height),
        }
    }
}

/// Vein rails: offset from the centreline, and which way each steps.
const RAILS: [(f64, f64); 2] = [(-6.0, 6.0), (6.0, -6.0)];

/// Vertices of one rail, left to right: right-angle steps every `VEIN_STEP`,
/// the step levels sitting `off` from the centreline.
fn rail_points(centre: &[(f64, f64)], w: f64, off: f64, dy: f64) -> Vec<(f64, f64)> {
    let lvl = |x: f64, up: bool| y_at(centre, x) + off + if up { dy } else { 0.0 };
    let mut pts = vec![(0.0, lvl(0.0, false))];
    let mut x = 0.0;
    let mut up = false;
    while x < w {
        let nx = (x + VEIN_STEP).min(w);
        let (a, b) = (x + 12.0_f64.min(nx - x), nx - 12.0_f64.min(nx - x));
        pts.push((a, lvl(a, up)));
        pts.push((b, lvl(b, up)));
        up = !up;
        pts.push((nx - 6.0_f64.min(nx - x), lvl(nx - 6.0_f64.min(nx - x), up)));
        pts.push((nx, lvl(nx, up)));
        x = nx;
    }
    pts
}

/// A small glyph built from straight strokes, 8 wide and 12 tall.
fn rune(cr: &Context, x: f64, y: f64, n: usize) {
    let strokes: &[&[(f64, f64)]] = match n % 4 {
        0 => &[&[(0.0, -6.0), (0.0, 6.0)], &[(0.0, -2.0), (5.0, -6.0)], &[(0.0, 2.0), (5.0, -2.0)]],
        1 => &[&[(0.0, -6.0), (0.0, 6.0)], &[(0.0, -6.0), (5.0, -3.0), (0.0, 0.0)], &[(0.0, 0.0), (5.0, 6.0)]],
        2 => &[&[(0.0, -6.0), (0.0, 6.0)], &[(0.0, -4.0), (5.0, 0.0), (0.0, 4.0)]],
        _ => &[&[(-3.0, -6.0), (3.0, 0.0), (-3.0, 6.0)], &[(3.0, -6.0), (-3.0, 0.0), (3.0, 6.0)]],
    };
    for s in strokes {
        cr.move_to(x + s[0].0, y + s[0].1);
        for p in &s[1..] {
            cr.line_to(x + p.0, y + p.1);
        }
    }
}

impl SceneActor for Branch {
    fn update(&mut self, _dt: f64, s: &SceneState) {
        let (w, t, h) = (s.band.w as f64, top(s.band.h as f64), height(s.band.h as f64));
        if (w, t, h) != (self.w, self.top, self.height) || self.centre.is_empty() {
            (self.w, self.top, self.height) = (w, t, h);
            self.centre = self.skin.centreline(w, t, h);
            self.perch = self.skin.perch_line(w, t, h).into();
        }
        self.state = s.view.state;
        self.lead = s.view.lead.unwrap_or(Actor::Huginn);
        self.t = s.t;
    }

    fn draw(&self, cr: &Context, pal: &Palette) {
        if self.w <= 0.0 {
            return;
        }
        self.paint_body(cr, pal);
        cr.set_line_width(2.0);

        let flicker = self.state == EventKind::Error && self.t < FLICKER_SECS;
        let base = if flicker && flicker_on(self.t) { pal.error } else { pal.vein_idle };
        let base_alpha = if flicker && !flicker_on(self.t) { 0.25 } else { 0.8 };
        set_rgb(cr, base, base_alpha);
        self.vein_path(cr);
        let _ = cr.stroke();
        self.nodes(cr);
        let _ = cr.fill();

        // Runes: dim at rest, lit while a raven thinks or remembers.
        match self.state {
            EventKind::Thinking => self.runes(cr, pal.huginn_active, 1.0),
            EventKind::MemoryRead => self.runes(cr, pal.muninn_active, 1.0),
            _ => self.runes(cr, pal.vein_idle, 0.35),
        }

        if self.state == EventKind::ToolExec {
            for k in 0..PULSES {
                let px = pulse_pos(self.t, self.w, k);
                for (half, alpha) in [(30.0, 0.35), (18.0, 0.7), (7.0, 1.0)] {
                    cr.save().ok();
                    cr.rectangle(px - half, 0.0, half * 2.0, self.top + self.height);
                    cr.clip();
                    set_rgb(cr, pal.vein_active, alpha);
                    self.vein_path(cr);
                    let _ = cr.stroke();
                    cr.restore().ok();
                }
            }
        }

        if self.state == EventKind::Complete && self.t < SWEEP_SECS {
            let front = (self.t / SWEEP_SECS) * (self.w + 90.0);
            let skew = 14.0;
            set_rgb(cr, pal.sweep, 0.35);
            let half = self.height / 2.0;
            let at = |x: f64, d: f64| (x, y_at(&self.centre, x) + d);
            chamfer_poly(
                cr,
                &[at(front - 90.0 + skew, -half), at(front + skew, -half), at(front, half), at(front - 90.0, half)],
            );
            let _ = cr.fill();
            cr.save().ok();
            cr.rectangle(front - 90.0, 0.0, 90.0, self.top + self.height);
            cr.clip();
            set_rgb(cr, pal.sweep, 1.0);
            self.vein_path(cr);
            let _ = cr.stroke();
            cr.restore().ok();
        }
    }

    fn is_animating(&self) -> bool {
        match self.state {
            EventKind::ToolExec => true,
            EventKind::Complete => self.t < SWEEP_SECS,
            EventKind::Error => self.t < FLICKER_SECS,
            _ => false,
        }
    }

    /// Between effects the branch is static.
    fn next_change(&self) -> Option<f64> {
        if self.is_animating() { None } else { Some(f64::INFINITY) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use super::super::procedural_branch::ProceduralBranch;
    use std::cell::Cell;
    use ygg_core::geometry::Rect;
    use ygg_core::session::PerchView;

    fn scene_state(w: i32, h: i32) -> SceneState {
        SceneState {
            view: PerchView { state: EventKind::Idle, lead: None, since: std::time::Instant::now() },
            band: Rect { x: 0, y: 35, w, h },
            lanes: Vec::new(),
            t: 0.0,
            focused_on_attention: false,
            perch: Rc::from([]),
        }
    }

    #[test]
    fn straight_centreline_matches_old_rails() {
        let mut b = Branch::new(Rc::new(ProceduralBranch));
        b.update(0.0, &scene_state(900, 96));
        let top = 48.0;
        for (off, dy, base, stepped) in [(-6.0, 6.0, top + 20.0, top + 26.0), (6.0, -6.0, top + 32.0, top + 26.0)] {
            let pts = rail_points(&b.centre, 900.0, off, dy);
            assert_eq!(pts[0], (0.0, base), "rail starts at the old y0");
            assert!(pts.iter().all(|p| p.1 == base || p.1 == stepped), "rail {off}: {pts:?}");
            assert!(pts.iter().any(|p| p.1 == stepped), "rail {off} steps");
        }
        assert_eq!(b.perch.first().map(|p| p.0), Some(0.0));
        for x in [0.0, 1.0, 450.5, 899.0, 900.0] {
            assert_eq!(y_at(&b.perch, x), top, "perch at {x}");
        }
    }

    #[test]
    fn y_at_interpolates_and_clamps() {
        let line = [(0.0, 10.0), (100.0, 30.0)];
        assert_eq!(y_at(&line, 50.0), 20.0);
        assert_eq!(y_at(&line, -5.0), 10.0);
        assert_eq!(y_at(&line, 200.0), 30.0);
        let bent = [(0.0, 0.0), (10.0, 10.0), (20.0, 0.0)];
        assert_eq!(y_at(&bent, 15.0), 5.0);
    }

    struct CountingSkin(Rc<Cell<u32>>);

    impl BranchSkin for CountingSkin {
        fn body(&self, _cr: &Context, _pal: &Palette, _w: f64, _top: f64, _height: f64) {
            self.0.set(self.0.get() + 1);
        }
        fn centreline(&self, w: f64, top: f64, _height: f64) -> Vec<(f64, f64)> {
            vec![(0.0, top + 26.0), (w, top + 26.0)]
        }
        fn perch_line(&self, w: f64, top: f64, _height: f64) -> Vec<(f64, f64)> {
            vec![(0.0, top), (w, top)]
        }
    }

    #[test]
    fn body_cache_repaints_on_palette_change() {
        let count = Rc::new(Cell::new(0));
        let mut b = Branch::new(Rc::new(CountingSkin(count.clone())));
        b.update(0.0, &scene_state(900, 96));
        let surface = ImageSurface::create(Format::ARgb32, 900, 96).unwrap();
        let cr = Context::new(&surface).unwrap();
        let pal = Palette::fallback_cybr();
        b.draw(&cr, &pal);
        b.draw(&cr, &pal);
        assert_eq!(count.get(), 1, "same palette paints the body once");
        let mut other = pal.clone();
        other.bark = Rgb(0.9, 0.1, 0.1);
        b.draw(&cr, &other);
        assert_eq!(count.get(), 2, "a changed palette paints again");
        b.update(0.0, &scene_state(800, 96));
        b.draw(&cr, &other);
        assert_eq!(count.get(), 3, "a resized band paints again");
    }

    #[test]
    fn body_cache_follows_the_device_scale() {
        let count = Rc::new(Cell::new(0));
        let mut b = Branch::new(Rc::new(CountingSkin(count.clone())));
        b.update(0.0, &scene_state(900, 96));
        let pal = Palette::fallback_cybr();
        let surface = ImageSurface::create(Format::ARgb32, 1800, 192).unwrap();
        surface.set_device_scale(2.0, 2.0);
        let cr = Context::new(&surface).unwrap();
        b.draw(&cr, &pal);
        {
            let cache = b.cache.borrow();
            let c = &cache.as_ref().unwrap().surface;
            assert_eq!((c.width(), c.height()), (1800, 192), "2x pixels for a 2x target");
            assert_eq!(c.device_scale(), (2.0, 2.0));
        }
        let one = ImageSurface::create(Format::ARgb32, 900, 96).unwrap();
        b.draw(&Context::new(&one).unwrap(), &pal);
        assert_eq!(count.get(), 2, "a different scale paints again");
        assert_eq!(b.cache.borrow().as_ref().unwrap().surface.width(), 900);
    }

    #[test]
    fn branch_is_bottom_half_of_band() {
        assert_eq!((top(96.0), height(96.0)), (48.0, 48.0));
        assert_eq!((top(80.0), height(80.0)), (40.0, 40.0));
        assert_eq!(top(81.0) + height(81.0), 81.0, "branch reaches the band bottom");
    }

    #[test]
    fn error_flickers_three_times_in_point_six() {
        let mut flashes = 0;
        let mut prev = false;
        let mut t = 0.0;
        while t < 0.7 {
            let on = flicker_on(t);
            if on && !prev {
                flashes += 1;
            }
            prev = on;
            t += 0.005;
        }
        assert_eq!(flashes, 3);
        assert!(!flicker_on(0.65));
    }

    #[test]
    fn pulse_stays_in_range_and_moves_right() {
        let a = pulse_x(0.1, 900.0);
        let b = pulse_x(0.2, 900.0);
        assert!(b > a);
        for n in 0..200 {
            let x = pulse_x(n as f64 * 0.05, 900.0);
            assert!((-60.0..960.0).contains(&x));
        }
    }
}
