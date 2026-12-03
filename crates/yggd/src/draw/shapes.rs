//! Hard-edged shape helpers. Everything is built from straight segments; there
//! are no arcs or curves anywhere in the actors.

use gtk4::cairo::Context;
use ygg_core::palette::Rgb;

pub fn set_rgb(cr: &Context, c: Rgb, a: f64) {
    cr.set_source_rgba(c.0, c.1, c.2, a);
}

/// Closed polygon through `pts`, lines only. Chamfers are just short diagonal
/// edges in the point list.
pub fn chamfer_poly(cr: &Context, pts: &[(f64, f64)]) {
    let Some((first, rest)) = pts.split_first() else { return };
    cr.move_to(first.0, first.1);
    for p in rest {
        cr.line_to(p.0, p.1);
    }
    cr.close_path();
}

/// Rectangle with all four corners cut by `cut` pixels (clamped to half the
/// shorter side).
pub fn chamfer_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64, cut: f64) {
    let c = cut.clamp(0.0, w.min(h) / 2.0);
    chamfer_poly(
        cr,
        &[
            (x + c, y),
            (x + w - c, y),
            (x + w, y + c),
            (x + w, y + h - c),
            (x + w - c, y + h),
            (x + c, y + h),
            (x, y + h - c),
            (x, y + c),
        ],
    );
}

/// `a` at `t` = 0, `b` at `t` = 1.
pub fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
