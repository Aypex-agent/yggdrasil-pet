//! The placeholder branch body: a chamfered dark slab with bark plates.

use gtk4::cairo::Context;
use ygg_core::palette::Palette;

use super::shapes::{chamfer_poly, chamfer_rect, set_rgb};
use super::skin::BranchSkin;

pub struct ProceduralBranch;

impl BranchSkin for ProceduralBranch {
    fn body(&self, cr: &Context, pal: &Palette, w: f64, top: f64, height: f64) {
        set_rgb(cr, pal.branch_body, 1.0);
        chamfer_poly(
            cr,
            &[
                (0.0, top + 8.0),
                (10.0, top),
                (w - 10.0, top),
                (w, top + 8.0),
                (w, top + height - 10.0),
                (w - 14.0, top + height),
                (14.0, top + height),
                (0.0, top + height - 10.0),
            ],
        );
        let _ = cr.fill();
        // Bark plates.
        set_rgb(cr, pal.bark, 1.0);
        let mut x = 24.0;
        let mut n = 0u32;
        while x < w - 40.0 {
            let len = 28.0 + (n * 17 % 40) as f64;
            let y = top + 5.0 + (n * 7 % 3) as f64 * 3.0;
            chamfer_rect(cr, x, y, len, 5.0, 2.0);
            let _ = cr.fill();
            x += len + 36.0 + (n * 13 % 30) as f64;
            n += 1;
        }
    }

    fn centreline(&self, w: f64, top: f64, _height: f64) -> Vec<(f64, f64)> {
        vec![(0.0, top + 26.0), (w, top + 26.0)]
    }

    fn perch_line(&self, w: f64, top: f64, _height: f64) -> Vec<(f64, f64)> {
        vec![(0.0, top), (w, top)]
    }
}
