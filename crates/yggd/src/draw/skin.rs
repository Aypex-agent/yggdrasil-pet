//! The seam between what a raven does and how it looks. `raven.rs` decides the
//! pose each frame; a skin turns a pose into pixels.

use gtk4::cairo::Context;
use ygg_core::palette::Palette;
use ygg_core::protocol::Actor;

/// Everything a skin needs to draw one raven, in the raven's own units.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RavenPose {
    pub who: Actor,
    /// Where the feet rest.
    pub x: f64,
    pub y: f64,
    /// -1 left, 1 right, 0 toward the viewer.
    pub facing: i8,
    /// Vertical scale from breathing and the error ruffle; 1.0 is neutral.
    pub stretch: f64,
    /// Idle-quirk head tilt in radians, before the facing flips its sign.
    pub head_tilt: f64,
    /// Wings: 0 folded, 1 fully spread.
    pub spread: f64,
    /// Eye and accent glow: 0 idle colour, 1 active.
    pub glow: f64,
    /// Lean into a peck: 0 upright, 1 at the bottom of the peck.
    pub peck: f64,
}

/// How big a skin draws, in raven units facing right with the feet at the
/// origin. The mode logic sizes flights and lane checks from this.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RavenMetrics {
    /// How far the drawing reaches either side of the feet.
    pub half_span: f64,
    /// Tallest the drawing gets above the feet.
    pub height: f64,
    /// Beak tip, for effects that start there.
    pub beak_tip: (f64, f64),
}

/// A way of drawing a raven. Draws at `pose.x, pose.y` in the current
/// coordinate system, so a caller may translate, rotate and scale first.
pub trait RavenSkin {
    fn draw(&self, cr: &Context, pal: &Palette, pose: &RavenPose);
    fn metrics(&self) -> RavenMetrics;
    /// Where the beak tip is drawn for `pose`, in the same units as
    /// `RavenMetrics::beak_tip` (facing right, feet at the origin): a skin that
    /// moves its head (a peck, a tilt) says where that puts the beak.
    fn beak_tip_at(&self, _pose: &RavenPose) -> (f64, f64) {
        self.metrics().beak_tip
    }
}

/// A way of drawing the branch body. The cyber layer (veins, runes, effects)
/// is not part of the skin: it rides along the skin's centreline.
pub trait BranchSkin {
    /// Paint the branch body for a band `w` wide; the branch spans top..top+height.
    fn body(&self, cr: &Context, pal: &Palette, w: f64, top: f64, height: f64);
    /// Centreline, left to right, covering x = 0..=w (band coordinates).
    fn centreline(&self, w: f64, top: f64, height: f64) -> Vec<(f64, f64)>;
    /// The branch's upper edge, left to right, covering 0..=w: where feet rest.
    fn perch_line(&self, w: f64, top: f64, height: f64) -> Vec<(f64, f64)>;
}

/// Y of a left-to-right polyline at `x`: linear between points, clamped to the
/// first and last y outside them. An empty line is 0.
pub fn y_at(line: &[(f64, f64)], x: f64) -> f64 {
    let (Some(first), Some(last)) = (line.first(), line.last()) else {
        return 0.0;
    };
    if x <= first.0 {
        return first.1;
    }
    if x >= last.0 {
        return last.1;
    }
    let i = line.partition_point(|p| p.0 <= x);
    let (a, b) = (line[i - 1], line[i]);
    let span = b.0 - a.0;
    if span <= 0.0 { b.1 } else { a.1 + (b.1 - a.1) * (x - a.0) / span }
}
