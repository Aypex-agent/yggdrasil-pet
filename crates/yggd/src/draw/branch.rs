//! The cyber-Yggdrasil branch: bark body, circuit veins, runes, and the
//! per-state vein effects (pulses, sweep, error flicker).

use gtk4::cairo::Context;
use ygg_core::palette::{Palette, Rgb};
use ygg_core::protocol::{Actor, EventKind};

use super::shapes::{chamfer_poly, chamfer_rect, set_rgb};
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

pub struct Branch {
    w: f64,
    /// Y of the branch top and its height: the band is `top + height` tall.
    top: f64,
    height: f64,
    state: EventKind,
    lead: Actor,
    t: f64,
}

impl Branch {
    pub fn new() -> Branch {
        Branch { w: 0.0, top: 0.0, height: 0.0, state: EventKind::Idle, lead: Actor::Huginn, t: 0.0 }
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

    fn body(&self, cr: &Context, pal: &Palette) {
        let w = self.w;
        set_rgb(cr, pal.branch_body, 1.0);
        chamfer_poly(
            cr,
            &[
                (0.0, self.top + 8.0),
                (10.0, self.top),
                (w - 10.0, self.top),
                (w, self.top + 8.0),
                (w, self.top + self.height - 10.0),
                (w - 14.0, self.top + self.height),
                (14.0, self.top + self.height),
                (0.0, self.top + self.height - 10.0),
            ],
        );
        let _ = cr.fill();
        // Bark plates.
        set_rgb(cr, pal.bark, 1.0);
        let mut x = 24.0;
        let mut n = 0u32;
        while x < w - 40.0 {
            let len = 28.0 + (n * 17 % 40) as f64;
            let y = self.top + 5.0 + (n * 7 % 3) as f64 * 3.0;
            chamfer_rect(cr, x, y, len, 5.0, 2.0);
            let _ = cr.fill();
            x += len + 36.0 + (n * 13 % 30) as f64;
            n += 1;
        }
    }

    /// Circuit veins: two rails with right-angle steps and diamond nodes.
    fn vein_path(&self, cr: &Context) {
        let w = self.w;
        for (y0, dy) in [(self.top + 20.0, 6.0), (self.top + 32.0, -6.0)] {
            let mut x = 0.0;
            let mut up = false;
            cr.move_to(0.0, y0);
            while x < w {
                let nx = (x + VEIN_STEP).min(w);
                let y = if up { y0 + dy } else { y0 };
                cr.line_to(x + 12.0_f64.min(nx - x), y);
                cr.line_to(nx - 12.0_f64.min(nx - x), y);
                up = !up;
                let ny = if up { y0 + dy } else { y0 };
                cr.line_to(nx - 6.0_f64.min(nx - x), ny);
                cr.line_to(nx, ny);
                x = nx;
            }
        }
    }

    fn nodes(&self, cr: &Context) {
        let mut x = VEIN_STEP;
        while x < self.w {
            for y in [self.top + 20.0, self.top + 32.0] {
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
        let y = self.top + 26.0;
        while x < self.w - 30.0 {
            rune(cr, x, y, n);
            let _ = cr.stroke();
            x += RUNE_STEP;
            n += 1;
        }
    }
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
        self.w = s.band.w as f64;
        self.top = top(s.band.h as f64);
        self.height = height(s.band.h as f64);
        self.state = s.view.state;
        self.lead = s.view.lead.unwrap_or(Actor::Huginn);
        self.t = s.t;
    }

    fn draw(&self, cr: &Context, pal: &Palette) {
        if self.w <= 0.0 {
            return;
        }
        self.body(cr, pal);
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
                    cr.rectangle(px - half, self.top, half * 2.0, self.height);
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
            chamfer_poly(
                cr,
                &[
                    (front - 90.0 + skew, self.top),
                    (front + skew, self.top),
                    (front, self.top + self.height),
                    (front - 90.0, self.top + self.height),
                ],
            );
            let _ = cr.fill();
            cr.save().ok();
            cr.rectangle(front - 90.0, self.top, 90.0, self.height);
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
