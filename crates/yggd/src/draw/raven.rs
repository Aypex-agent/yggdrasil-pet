//! The two ravens: dark chamfered silhouettes with glowing eyes and wing
//! accents. The mode logic is pure; drawing is placeholder art behind the same
//! `SceneActor` trait the final art will implement.

use gtk4::cairo::Context;
use ygg_core::palette::{Palette, mix};
use ygg_core::protocol::{Actor, EventKind};

use super::branch::{self, pulse_x};
use super::shapes::{chamfer_poly, set_rgb};
use super::{SceneActor, SceneState};

/// `Peek` and `Flyby` are driven by the summons, not by the perch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RavenMode {
    Perch,
    Watch,
    Pace,
    Hop,
    Flare,
    Fly,
    Peek,
    Flyby,
}

/// A beat is the longest a raven finishes its current action before a
/// requested mode takes over.
const BEAT: f64 = 0.3;
const FLY_SECS: f64 = 1.4;
const FLY_EVERY: (f64, f64) = (3.0, 6.0);
const QUIRK_EVERY: (f64, f64) = (6.0, 14.0);
const QUIRK_SECS: f64 = 0.9;
const BREATH_HZ: f64 = 0.25;
const BREATH_AMP: f64 = 0.025;
/// Feet rest this far below the branch top.
const FEET_DROP: f64 = 2.0;
/// Tallest the silhouette gets, so a headroom flight keeps its head in the band.
const HEIGHT_PX: f64 = 31.0;
/// How far the drawn raven reaches either side of its feet (the outline
/// spans -22..29 facing right, mirrored facing left), plus a pixel of air.
const HALF_SPAN: f64 = 30.0;

/// Lead and other raven modes for a state. `focused_attention` is true when the
/// user is looking at the window that wants attention.
pub fn raven_mode_for_state(s: EventKind, focused_attention: bool) -> (RavenMode, RavenMode) {
    use RavenMode::*;
    match s {
        EventKind::Thinking => (Pace, Watch),
        EventKind::MemoryRead => (Hop, Watch),
        EventKind::ToolExec => (Watch, Watch),
        EventKind::Attention if focused_attention => (Flare, Flare),
        _ => (Perch, Perch),
    }
}

/// Who leads a state when the session names nobody.
fn default_lead(s: EventKind) -> Actor {
    if s == EventKind::MemoryRead { Actor::Muninn } else { Actor::Huginn }
}

/// 0 = idle accent colour, 1 = active.
fn glow_for(m: RavenMode) -> f64 {
    match m {
        RavenMode::Pace | RavenMode::Hop | RavenMode::Fly | RavenMode::Flare | RavenMode::Flyby => 1.0,
        RavenMode::Watch | RavenMode::Peek => 0.5,
        RavenMode::Perch => 0.0,
    }
}

pub struct Raven {
    pub who: Actor,
    pub x: f64,
    pub y: f64,
    /// -1 left, 1 right, 0 toward the viewer.
    pub facing: i8,
    pub mode: RavenMode,
    pending: Option<RavenMode>,
    beat_t: f64,
    clock: f64,
    home_x: f64,
    /// Where the feet rest: on the branch, which sits at the band's bottom.
    home_y: f64,
    dir: f64,
    glow: f64,
    jitter: f64,
    fly_t: f64,
    fly_in: f64,
    fly_min_y: f64,
    quirk_in: f64,
    quirk_t: f64,
    rng: u64,
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

impl Raven {
    pub fn new(who: Actor) -> Raven {
        // Until the first update says how tall the band is, assume the default.
        let home_y = branch::top(ygg_core::config::Config::default().pad as f64) + FEET_DROP;
        let mut r = Raven {
            who,
            x: 0.0,
            y: home_y,
            facing: if who == Actor::Muninn { -1 } else { 1 },
            mode: RavenMode::Perch,
            pending: None,
            beat_t: 0.0,
            clock: if who == Actor::Muninn { 1.7 } else { 0.0 },
            home_x: 0.0,
            home_y,
            dir: 1.0,
            glow: 0.0,
            jitter: 0.0,
            fly_t: 0.0,
            fly_in: 4.0,
            fly_min_y: home_y,
            quirk_in: 8.0,
            quirk_t: -1.0,
            rng: if who == Actor::Muninn { 0x9E37_79B9_7F4A_7C15 } else { 0xD1B5_4A32_D192_ED03 },
        };
        r.quirk_in = r.rand(QUIRK_EVERY);
        r
    }

    fn rand(&mut self, (lo, hi): (f64, f64)) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        lo + (self.rng >> 11) as f64 / (1u64 << 53) as f64 * (hi - lo)
    }

    /// True when a raven at `x` may rise above the band top: its whole span,
    /// wings included, fits inside a lane. With no lanes it never may: it
    /// flies only inside the headroom.
    pub fn may_enter_bar(x: f64, lanes: &[(i32, i32)]) -> bool {
        lanes.iter().any(|&(a, b)| x - HALF_SPAN >= a as f64 && x + HALF_SPAN <= b as f64)
    }

    /// Pose for a summons: a fixed place, facing and mode at full glow, with
    /// `clock` driving the wing flap. Draw with `draw_at`.
    pub fn pose_for_cue(&mut self, mode: RavenMode, x: f64, y: f64, facing: i8, clock: f64) {
        self.mode = mode;
        self.x = x;
        self.y = y;
        self.facing = facing;
        self.clock = clock;
        self.glow = 1.0;
    }

    /// Ask for a mode. It takes effect at the next beat boundary (at most
    /// `BEAT` away) so the current action finishes; leaving `Perch` is instant.
    pub fn request_mode(&mut self, m: RavenMode) {
        self.pending = if m == self.mode { None } else { Some(m) };
    }

    /// Advance the beat clock and apply a pending mode switch.
    pub fn step(&mut self, dt: f64) {
        self.beat_t += dt;
        if let Some(m) = self.pending
            && (self.mode == RavenMode::Perch || self.beat_t >= BEAT)
        {
            self.enter(m);
        }
        if self.beat_t >= BEAT {
            self.beat_t %= BEAT;
        }
    }

    fn enter(&mut self, m: RavenMode) {
        self.mode = m;
        self.pending = None;
        self.beat_t = 0.0;
        if m == RavenMode::Hop {
            self.fly_in = self.rand(FLY_EVERY);
        }
    }

    fn home_for(&self, w: f64) -> f64 {
        if self.who == Actor::Muninn { w * 0.7 } else { w * 0.3 }
    }

    /// Where the other raven sits, as a facing.
    fn toward_other(&self) -> i8 {
        if self.who == Actor::Muninn { -1 } else { 1 }
    }

    /// Ease back to the home perch after pacing or hopping.
    fn settle_x(&mut self, dt: f64) {
        self.x += (self.home_x - self.x) * (dt * 10.0).min(1.0);
    }

    fn move_for_mode(&mut self, dt: f64, s: &SceneState) {
        let w = s.band.w as f64;
        let mut target_y = self.home_y;
        match self.mode {
            RavenMode::Pace => {
                self.x += self.dir * 55.0 * dt;
                if (self.x - self.home_x).abs() > 70.0 {
                    self.dir = -self.dir;
                    self.x = self.home_x + 70.0 * (self.x - self.home_x).signum();
                }
                self.facing = if self.dir > 0.0 { 1 } else { -1 };
                target_y -= (self.clock * 9.0).sin().abs() * 1.5;
            }
            RavenMode::Hop => {
                self.x = self.home_x + 18.0 * (self.clock * 1.3).sin();
                target_y -= (self.clock * 7.0).sin().abs() * 6.0;
                self.facing = self.toward_other();
                self.fly_in -= dt;
                if self.fly_in <= 0.0 {
                    self.fly_t = 0.0;
                    self.mode = RavenMode::Fly;
                    let lanes = Self::may_enter_bar(self.x, &s.lanes);
                    let up = if lanes { (32.0 - s.band.y as f64).max(-30.0) } else { HEIGHT_PX + 1.0 };
                    self.fly_min_y = up.min(self.home_y);
                }
            }
            RavenMode::Fly => {
                self.fly_t += dt;
                let u = (self.fly_t / FLY_SECS).min(1.0);
                self.y = lerp(self.home_y, self.fly_min_y, (u * std::f64::consts::PI).sin());
                if self.fly_t >= FLY_SECS {
                    self.enter(RavenMode::Hop);
                    self.y = self.home_y;
                }
                return;
            }
            RavenMode::Flare => {
                self.settle_x(dt);
                self.facing = 0;
            }
            RavenMode::Watch => {
                self.settle_x(dt);
                self.facing = if s.view.state == EventKind::ToolExec {
                    if pulse_x(s.t, w) >= self.x { 1 } else { -1 }
                } else {
                    self.toward_other()
                };
            }
            _ => {
                self.settle_x(dt);
                if self.facing == 0 {
                    self.facing = self.toward_other();
                }
            }
        }
        // Back to the branch, never above the band outside `Fly`.
        self.y = (self.y + (target_y - self.y) * (dt * 16.0).min(1.0)).max(0.0);
    }
}

impl SceneActor for Raven {
    fn update(&mut self, dt: f64, s: &SceneState) {
        self.clock += dt;
        let w = s.band.w as f64;
        self.home_x = self.home_for(w);
        self.home_y = branch::top(s.band.h as f64) + FEET_DROP;
        if self.x == 0.0 {
            // First frame: start on the perch.
            self.x = self.home_x;
            self.y = self.home_y;
        }
        let lead = s.view.lead.unwrap_or_else(|| default_lead(s.view.state));
        let (lead_m, other_m) = raven_mode_for_state(s.view.state, s.focused_on_attention);
        let want = if self.who == lead { lead_m } else { other_m };
        // A flight in progress ends on its own unless the beat gives it up.
        if !(self.mode == RavenMode::Fly && want == RavenMode::Hop) {
            self.request_mode(want);
        }
        self.step(dt);
        self.move_for_mode(dt, s);

        self.glow += (glow_for(self.mode) - self.glow) * (dt * 8.0).min(1.0);
        let ruffle = s.view.state == EventKind::Error && s.t < 0.6;
        self.jitter = if ruffle { 0.06 * (self.clock * 90.0).sin() } else { 0.0 };

        // Idle quirk: an occasional head tilt.
        if self.quirk_t >= 0.0 {
            self.quirk_t += dt;
            if self.quirk_t > QUIRK_SECS {
                self.quirk_t = -1.0;
            }
        } else if self.mode == RavenMode::Perch {
            self.quirk_in -= dt;
            if self.quirk_in <= 0.0 {
                self.quirk_t = 0.0;
                self.quirk_in = self.rand(QUIRK_EVERY);
            }
        }
    }

    fn draw(&self, cr: &Context, pal: &Palette) {
        self.draw_at(cr, pal, self.stretch());
    }

    fn is_animating(&self) -> bool {
        self.mode != RavenMode::Perch || self.pending.is_some() || self.quirk_t >= 0.0
    }

    /// A raven holding still (perched, watching or flaring, settled on its
    /// spot and glow) changes only at its next breath step or idle quirk.
    fn next_change(&self) -> Option<f64> {
        use RavenMode::*;
        let still = matches!(self.mode, Perch | Watch | Flare) && self.pending.is_none() && self.quirk_t < 0.0;
        let settled = (self.x - self.home_x).abs() < SETTLED_PX
            && (self.y - self.home_y).abs() < SETTLED_PX
            && (self.glow - glow_for(self.mode)).abs() < SETTLED_GLOW
            && self.jitter == 0.0;
        if !(still && settled) {
            return None;
        }
        let breath = next_breath_step(self.clock);
        Some(if self.mode == Perch { breath.min(self.quirk_in.max(0.0)) } else { breath })
    }
}

/// Within this of its spot (px) and glow, a raven counts as settled: what is
/// left of the ease is under a quantization step.
const SETTLED_PX: f64 = 0.05;
const SETTLED_GLOW: f64 = 0.01;

/// Vertical scale from breathing at `clock`, plus the error ruffle.
fn stretch_at(clock: f64, jitter: f64) -> f64 {
    1.0 + BREATH_AMP * (std::f64::consts::TAU * BREATH_HZ * clock).sin() + jitter
}

/// Breathing as `pose_key` quantizes it: half pixels of height.
fn breath_key(clock: f64, jitter: f64) -> i32 {
    ((stretch_at(clock, jitter) - 1.0) * HEIGHT_PX * 2.0).round() as i32
}

/// Seconds after `clock` until the (ruffle-free) breath key next changes.
fn next_breath_step(clock: f64) -> f64 {
    const SCAN: f64 = 0.01;
    let k = breath_key(clock, 0.0);
    let (mut lo, mut hi) = (0.0, SCAN);
    while breath_key(clock + hi, 0.0) == k {
        if hi > 1.0 / BREATH_HZ {
            return f64::INFINITY;
        }
        lo = hi;
        hi += SCAN;
    }
    // Narrow to well under a millisecond; `hi` is always past the change.
    for _ in 0..16 {
        let mid = (lo + hi) / 2.0;
        if breath_key(clock + mid, 0.0) == k {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    hi
}

// Silhouette, facing right, feet at the origin, y up is negative.
const BODY: [(f64, f64); 15] = [
    (-18.0, -2.0), (-14.0, -9.0), (-8.0, -17.0), (2.0, -21.0), (7.0, -24.0), (11.0, -30.0),
    (17.0, -30.0), (20.0, -27.0), (29.0, -25.0), (21.0, -23.0), (19.0, -19.0), (14.0, -10.0),
    (8.0, -5.0), (-6.0, -5.0), (-12.0, -4.0),
];
const WING_FOLDED: [(f64, f64); 7] =
    [(-14.0, -8.0), (-6.0, -18.0), (4.0, -17.0), (10.0, -12.0), (2.0, -9.0), (-8.0, -5.0), (-12.0, -6.0)];
const WING_SPREAD: [(f64, f64); 7] =
    [(-14.0, -8.0), (-22.0, -34.0), (-6.0, -31.0), (8.0, -24.0), (10.0, -14.0), (0.0, -9.0), (-10.0, -6.0)];
const ACCENT_A_FOLDED: [(f64, f64); 4] = [(-10.0, -9.0), (-4.0, -14.0), (-2.0, -13.0), (-8.0, -8.0)];
const ACCENT_A_SPREAD: [(f64, f64); 4] = [(-14.0, -14.0), (-14.0, -28.0), (-11.0, -28.0), (-10.0, -12.0)];
const ACCENT_B_FOLDED: [(f64, f64); 4] = [(-5.0, -8.0), (0.0, -12.0), (2.0, -11.0), (-3.0, -7.0)];
const ACCENT_B_SPREAD: [(f64, f64); 4] = [(-6.0, -12.0), (-5.0, -26.0), (-2.0, -25.0), (-3.0, -11.0)];

fn blend<const N: usize>(a: &[(f64, f64); N], b: &[(f64, f64); N], t: f64) -> Vec<(f64, f64)> {
    a.iter().zip(b).map(|(p, q)| (lerp(p.0, q.0, t), lerp(p.1, q.1, t))).collect()
}

impl Raven {
    /// Vertical scale from breathing and the error ruffle.
    fn stretch(&self) -> f64 {
        stretch_at(self.clock, self.jitter)
    }

    /// Quantized pose: position in half pixels, breathing in half pixels of
    /// height, glow in 1/16 steps. Equal keys draw identically.
    pub fn pose_key(&self) -> [i32; 8] {
        let tilt = if self.quirk_t >= 0.0 { (50.0 * (std::f64::consts::PI * self.quirk_t / QUIRK_SECS).sin()).round() as i32 } else { 0 };
        let spread = match self.mode {
            RavenMode::Fly | RavenMode::Flyby => (8.0 * (0.5 + 0.5 * (self.clock * 20.0).sin())).round() as i32,
            _ => 0,
        };
        [
            (self.x * 2.0).round() as i32,
            (self.y * 2.0).round() as i32,
            self.facing as i32,
            (self.glow * 16.0).round() as i32,
            breath_key(self.clock, self.jitter),
            tilt,
            spread,
            self.mode as i32,
        ]
    }

    /// Draw at the raven's own position with `scale` as the vertical stretch
    /// (breath, ruffle). Summons reuse this at other positions and sizes.
    pub fn draw_at(&self, cr: &Context, pal: &Palette, scale: f64) {
        let spread = match self.mode {
            RavenMode::Flare => 1.0,
            RavenMode::Fly | RavenMode::Flyby => 0.5 + 0.5 * (self.clock * 20.0).sin(),
            _ => 0.0,
        };
        let sx = match self.facing {
            0 => 0.75,
            f => f as f64,
        };
        let tilt = if self.quirk_t >= 0.0 {
            0.14 * (std::f64::consts::PI * self.quirk_t / QUIRK_SECS).sin()
        } else {
            0.0
        };
        let (idle, active) = match self.who {
            Actor::Muninn => (pal.muninn_idle, pal.muninn_active),
            _ => (pal.huginn_idle, pal.huginn_active),
        };
        let glow = mix(idle, active, self.glow);

        cr.save().ok();
        cr.translate(self.x, self.y);
        cr.rotate(tilt * sx.signum());
        cr.scale(sx, scale);
        cr.set_line_width(1.0);

        // Legs.
        set_rgb(cr, pal.raven_body, 1.0);
        for lx in [-2.0, 5.0] {
            chamfer_poly(cr, &[(lx, -5.0), (lx + 2.0, -5.0), (lx + 2.0, -1.0), (lx + 5.0, -1.0), (lx + 5.0, 0.0), (lx, 0.0)]);
            let _ = cr.fill();
        }
        // Body and wing: dark fill, thin edge.
        chamfer_poly(cr, &BODY);
        set_rgb(cr, pal.raven_body, 1.0);
        let _ = cr.fill_preserve();
        set_rgb(cr, pal.feather_edge, 0.9);
        let _ = cr.stroke();
        chamfer_poly(cr, &blend(&WING_FOLDED, &WING_SPREAD, spread));
        set_rgb(cr, pal.raven_body, 1.0);
        let _ = cr.fill_preserve();
        set_rgb(cr, pal.feather_edge, 0.9);
        let _ = cr.stroke();
        // Glowing parts are their own shapes.
        set_rgb(cr, glow, 1.0);
        chamfer_poly(cr, &blend(&ACCENT_A_FOLDED, &ACCENT_A_SPREAD, spread));
        let _ = cr.fill();
        chamfer_poly(cr, &blend(&ACCENT_B_FOLDED, &ACCENT_B_SPREAD, spread));
        let _ = cr.fill();
        for ex in if self.facing == 0 { vec![14.0, 18.5] } else { vec![17.0] } {
            chamfer_poly(cr, &[(ex - 1.5, -27.5), (ex + 1.5, -27.5), (ex + 2.5, -26.0), (ex + 1.0, -24.5), (ex - 1.0, -24.5), (ex - 2.5, -26.0)]);
            let _ = cr.fill();
        }
        cr.restore().ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use RavenMode::*;

    #[test]
    fn raven_mode_for_state_table() {
        use EventKind::*;
        assert_eq!(raven_mode_for_state(Idle, false), (Perch, Perch));
        assert_eq!(raven_mode_for_state(Thinking, false), (Pace, Watch));
        assert_eq!(raven_mode_for_state(MemoryRead, false), (Hop, Watch));
        assert_eq!(raven_mode_for_state(ToolExec, false), (Watch, Watch));
        assert_eq!(raven_mode_for_state(Complete, false), (Perch, Perch));
        assert_eq!(raven_mode_for_state(Error, false), (Perch, Perch));
        assert_eq!(raven_mode_for_state(Attention, true), (Flare, Flare));
        assert_eq!(raven_mode_for_state(Attention, false), (Perch, Perch));
    }

    #[test]
    fn flight_blocked_outside_lanes() {
        let lanes = [(100, 200), (400, 500)];
        assert!(!Raven::may_enter_bar(50.0, &lanes));
        assert!(!Raven::may_enter_bar(300.0, &lanes));
        assert!(!Raven::may_enter_bar(600.0, &lanes));
        assert!(Raven::may_enter_bar(150.0, &lanes));
        assert!(Raven::may_enter_bar(450.0, &lanes));
        assert!(!Raven::may_enter_bar(150.0, &[]));
    }

    #[test]
    fn the_whole_raven_must_fit_in_the_lane() {
        // The raven reaches HALF_SPAN either side of its feet; near a lane's
        // edge its wing would clip the bar segment beside the gap.
        let lanes = [(100, 200)];
        assert!(Raven::may_enter_bar(100.0 + HALF_SPAN, &lanes));
        assert!(Raven::may_enter_bar(200.0 - HALF_SPAN, &lanes));
        assert!(!Raven::may_enter_bar(100.0 + HALF_SPAN - 1.0, &lanes));
        assert!(!Raven::may_enter_bar(200.0 - HALF_SPAN + 1.0, &lanes));
        // A lane narrower than the raven admits nothing.
        let narrow = [(100, 100 + (2.0 * HALF_SPAN) as i32 - 2)];
        assert!(!(90..=200).any(|x| Raven::may_enter_bar(x as f64, &narrow)));
    }

    #[test]
    fn half_span_covers_the_drawn_outline() {
        let reach = BODY.iter().chain(&WING_SPREAD).chain(&WING_FOLDED).map(|p| p.0.abs());
        assert!(reach.fold(0.0, f64::max) <= HALF_SPAN);
    }

    #[test]
    fn lanes_are_monitor_coordinates() {
        // Surface at monitor x=500, lane (600,700) on the monitor.
        let lanes = crate::draw::lanes_to_surface(&[(600, 700)], 500);
        assert!(Raven::may_enter_bar(150.0, &lanes));
        assert!(!Raven::may_enter_bar(50.0, &lanes));
    }

    fn scene(state: EventKind, band_h: i32) -> SceneState {
        SceneState {
            view: ygg_core::session::PerchView { state, lead: None, since: std::time::Instant::now() },
            band: ygg_core::geometry::Rect { x: 0, y: 35, w: 900, h: band_h },
            lanes: Vec::new(),
            t: 0.0,
            focused_on_attention: false,
        }
    }

    #[test]
    fn raven_rests_on_the_branch_for_any_pad() {
        for (pad, feet) in [(96, 50.0), (80, 42.0), (120, 62.0)] {
            let mut r = Raven::new(Actor::Huginn);
            for _ in 0..60 {
                r.update(1.0 / 30.0, &scene(EventKind::Idle, pad));
            }
            assert!((r.y - feet).abs() < 0.01, "pad {pad}: feet at {}", r.y);
        }
    }

    #[test]
    fn breath_step_lands_on_the_next_change() {
        for c in [0.0, 0.37, 1.0, 2.5, 3.99] {
            let d = next_breath_step(c);
            assert!(d > 0.0 && d < 1.0 / BREATH_HZ, "clock {c}: {d}");
            assert_ne!(breath_key(c + d, 0.0), breath_key(c, 0.0), "clock {c}: no change at {d}");
            assert_eq!(breath_key(c + d - 0.001, 0.0), breath_key(c, 0.0), "clock {c}: changed before {d}");
        }
    }

    #[test]
    fn settled_raven_sleeps_until_breath_or_quirk() {
        let mut r = Raven::new(Actor::Huginn);
        for _ in 0..60 {
            r.update(1.0 / 30.0, &scene(EventKind::Idle, 96));
        }
        assert!(r.quirk_t < 0.0, "the first quirk is at least 6 s away");
        let d = r.next_change().expect("a settled perched raven may sleep");
        assert!(d <= next_breath_step(r.clock) && d <= r.quirk_in.max(0.0) + 1e-9);
        // A pacing raven never sleeps.
        let mut p = Raven::new(Actor::Huginn);
        for _ in 0..30 {
            p.update(1.0 / 30.0, &scene(EventKind::Thinking, 96));
            assert_eq!(p.next_change(), None);
        }
    }

    #[test]
    fn idle_pose_is_stable_between_breaths() {
        let mut r = Raven::new(Actor::Huginn);
        let k = r.pose_key();
        r.clock += 0.01;
        assert_eq!(r.pose_key(), k, "a sub-half-pixel breath must not change the pose");
    }

    #[test]
    fn lead_switch_waits_for_beat() {
        let mut r = Raven::new(Actor::Huginn);
        r.request_mode(Pace);
        r.step(0.0);
        assert_eq!(r.mode, Pace, "leaving Perch has no beat to finish");
        r.step(0.1);
        r.request_mode(Watch);
        r.step(0.0);
        assert_eq!(r.mode, Pace, "mid-beat switch must wait");
        let mut waited = 0.0;
        while r.mode == Pace {
            r.step(0.01);
            waited += 0.01;
            assert!(waited <= 0.3 + 1e-9, "switch took {waited}s");
        }
        assert_eq!(r.mode, Watch);
    }
}
