//! The placeholder raven: a dark chamfered silhouette with glowing eyes and
//! wing accents, built from straight segments.

use gtk4::cairo::Context;
use ygg_core::palette::{Palette, mix};
use ygg_core::protocol::Actor;

use super::shapes::{chamfer_poly, lerp, set_rgb};
use super::skin::{RavenMetrics, RavenPose, RavenSkin};

/// Raven units a peck shifts the body toward its facing.
const PECK_LEAN_PX: f64 = 2.0;
/// Fraction a peck grows the body.
const PECK_GROW: f64 = 0.08;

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

pub struct ProceduralRaven;

impl RavenSkin for ProceduralRaven {
    fn draw(&self, cr: &Context, pal: &Palette, pose: &RavenPose) {
        let sx = match pose.facing {
            0 => 0.75,
            f => f as f64,
        };
        let (idle, active) = match pose.who {
            Actor::Muninn => (pal.muninn_idle, pal.muninn_active),
            _ => (pal.huginn_idle, pal.huginn_active),
        };
        let glow = mix(idle, active, pose.glow);
        let spread = pose.spread;
        let lean = PECK_LEAN_PX * pose.peck * pose.facing as f64;
        let grow = 1.0 + PECK_GROW * pose.peck;

        cr.save().ok();
        cr.translate(pose.x + lean, pose.y);
        cr.rotate(pose.head_tilt * sx.signum());
        cr.scale(sx * grow, pose.stretch * grow);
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
        for ex in if pose.facing == 0 { vec![14.0, 18.5] } else { vec![17.0] } {
            chamfer_poly(cr, &[(ex - 1.5, -27.5), (ex + 1.5, -27.5), (ex + 2.5, -26.0), (ex + 1.0, -24.5), (ex - 1.0, -24.5), (ex - 2.5, -26.0)]);
            let _ = cr.fill();
        }
        cr.restore().ok();
    }

    fn metrics(&self) -> RavenMetrics {
        // The outline spans -22..29 facing right (mirrored facing left), plus a
        // pixel of air; the standing silhouette is 30 tall, plus a pixel.
        RavenMetrics { half_span: 30.0, height: 31.0, beak_tip: (29.0, -25.0) }
    }

    fn beak_tip_at(&self, pose: &RavenPose) -> (f64, f64) {
        // The draw transform, facing right: lean toward the facing, tilt, then
        // grow (and stretch) about the feet.
        let (bx, by) = self.metrics().beak_tip;
        let grow = 1.0 + PECK_GROW * pose.peck;
        let (x, y) = (grow * bx, pose.stretch * grow * by);
        let (sin, cos) = pose.head_tilt.sin_cos();
        (PECK_LEAN_PX * pose.peck + x * cos - y * sin, x * sin + y * cos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::raven::Raven;
    use std::rc::Rc;

    #[test]
    fn the_whole_raven_must_fit_in_the_lane() {
        // The raven reaches half_span either side of its feet; near a lane's
        // edge its wing would clip the bar segment beside the gap.
        let half = ProceduralRaven.metrics().half_span;
        let r = Raven::new(Actor::Huginn, Rc::new(ProceduralRaven));
        let lanes = [(100, 200)];
        assert!(r.may_enter_bar(100.0 + half, &lanes));
        assert!(r.may_enter_bar(200.0 - half, &lanes));
        assert!(!r.may_enter_bar(100.0 + half - 1.0, &lanes));
        assert!(!r.may_enter_bar(200.0 - half + 1.0, &lanes));
        // A lane narrower than the raven admits nothing.
        let narrow = [(100, 100 + (2.0 * half) as i32 - 2)];
        assert!(!(90..=200).any(|x| r.may_enter_bar(x as f64, &narrow)));
    }

    #[test]
    fn half_span_covers_the_drawn_outline() {
        let reach = BODY.iter().chain(&WING_SPREAD).chain(&WING_FOLDED).map(|p| p.0.abs());
        assert!(reach.fold(0.0, f64::max) <= ProceduralRaven.metrics().half_span);
    }
}
