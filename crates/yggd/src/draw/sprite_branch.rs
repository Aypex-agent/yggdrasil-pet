//! The branch drawn from three art slices: a tip at the left, a middle that
//! tiles, and a base at the right. The slices sit on the band's bottom, and
//! their polylines are joined into the skin's centreline and perch line.

use gtk4::cairo::{Context, Filter, SurfacePattern};
use ygg_core::palette::Palette;

use super::skin::BranchSkin;
use crate::art::{BranchArt, Slice};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SliceKind {
    Tip,
    Middle,
    Base,
}

/// How a branch `w` wide is cut from the slices, left to right: each piece is
/// (slice, band x, source x within the slice, width). Pieces touch and never
/// overlap. Below tip + base width the tip is cropped first, then the base
/// from its left. `w <= 0` gives no pieces.
pub fn layout(w: f64, tip_w: f64, mid_w: f64, base_w: f64) -> Vec<(SliceKind, f64, f64, f64)> {
    let mut out = Vec::new();
    if w.is_nan() || w <= 0.0 {
        return out;
    }
    let base_shown = base_w.min(w).max(0.0);
    let base_x = w - base_shown;
    let tip_shown = tip_w.min(base_x).max(0.0);
    if tip_shown > 0.0 {
        out.push((SliceKind::Tip, 0.0, 0.0, tip_shown));
    }
    if mid_w > 0.0 {
        let mut x = tip_shown;
        while x < base_x {
            let width = mid_w.min(base_x - x);
            out.push((SliceKind::Middle, x, 0.0, width));
            x += width;
        }
    }
    if base_shown > 0.0 {
        out.push((SliceKind::Base, base_x, base_w - base_shown, base_shown));
    }
    out
}

/// How far right of a seam the next piece's polyline starts, in px.
const SEAM_NUDGE: f64 = 1e-3;

pub struct SpriteBranch {
    art: BranchArt,
}

impl SpriteBranch {
    pub fn new(art: BranchArt) -> SpriteBranch {
        SpriteBranch { art }
    }

    fn slice(&self, kind: SliceKind) -> &Slice {
        match kind {
            SliceKind::Tip => &self.art.tip,
            SliceKind::Middle => &self.art.middle,
            SliceKind::Base => &self.art.base,
        }
    }

    fn pieces(&self, w: f64) -> Vec<(SliceKind, f64, f64, f64)> {
        let wd = |k| f64::from(self.slice(k).image.width());
        layout(w, wd(SliceKind::Tip), wd(SliceKind::Middle), wd(SliceKind::Base))
    }

    /// One band-space polyline per piece, clipped to the piece's source range.
    fn piece_lines(
        &self,
        w: f64,
        top: f64,
        height: f64,
        pick: impl Fn(&Slice) -> &[(f64, f64)],
    ) -> Vec<Vec<(f64, f64)>> {
        let bottom = top + height;
        self.pieces(w)
            .into_iter()
            .map(|(kind, x, src_x, width)| {
                let line = pick(self.slice(kind));
                let (lo, hi) = (src_x, src_x + width);
                let mut pts = vec![(lo, super::skin::y_at(line, lo))];
                pts.extend(line.iter().copied().filter(|p| p.0 > lo && p.0 < hi));
                pts.push((hi, super::skin::y_at(line, hi)));
                pts.into_iter().map(|(px, py)| (x + px - src_x, bottom + py)).collect()
            })
            .collect()
    }

    /// The pieces' polylines joined left to right over 0..=w. A piece's first
    /// point sits a hair right of the seam, so a step between slices stays a
    /// near-vertical segment and each tile keeps its own slope, while x stays
    /// strictly increasing.
    fn stitched(&self, w: f64, top: f64, height: f64, pick: impl Fn(&Slice) -> &[(f64, f64)]) -> Vec<(f64, f64)> {
        let mut out: Vec<(f64, f64)> = Vec::new();
        for (n, mut line) in self.piece_lines(w, top, height, pick).into_iter().enumerate() {
            if n > 0 && line.len() >= 2 {
                line[0].0 += SEAM_NUDGE.min((line[1].0 - line[0].0) / 2.0);
            }
            for p in line {
                if out.last().is_none_or(|l| p.0 > l.0) {
                    out.push(p);
                }
            }
        }
        if out.len() < 2 {
            // Nothing drawn (w <= 0): a flat line on the band's bottom.
            let y = top + height;
            return vec![(0.0, y), (w.max(0.0), y)];
        }
        out
    }
}

impl BranchSkin for SpriteBranch {
    fn body(&self, cr: &Context, _pal: &Palette, w: f64, top: f64, height: f64) {
        let bottom = top + height;
        for (kind, x, src_x, width) in self.pieces(w) {
            let img = &self.slice(kind).image;
            let h = f64::from(img.height());
            let pat = SurfacePattern::create(img);
            pat.set_filter(Filter::Nearest);
            cr.save().ok();
            cr.rectangle(x, bottom - h, width, h);
            cr.clip();
            cr.translate(x - src_x, bottom - h);
            let _ = cr.set_source(&pat);
            let _ = cr.paint();
            cr.restore().ok();
        }
    }

    fn centreline(&self, w: f64, top: f64, height: f64) -> Vec<(f64, f64)> {
        self.stitched(w, top, height, |s| &s.centreline)
    }

    fn perch_line(&self, w: f64, top: f64, height: f64) -> Vec<(f64, f64)> {
        self.stitched(w, top, height, |s| &s.perch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::sprite_fixture::{self, BASE_W, MID_W, TIP_W};
    use gtk4::cairo::{Format, ImageSurface};

    const FIX: (f64, f64, f64) = (TIP_W as f64, MID_W as f64, BASE_W as f64);

    #[test]
    fn layout_covers_every_width_once() {
        let mut w = 0;
        while w <= 4000 {
            let wf = f64::from(w);
            let pieces = layout(wf, FIX.0, FIX.1, FIX.2);
            let mut at = 0.0;
            for &(_, x, _, width) in &pieces {
                assert!(width > 0.0, "w={w}: empty piece");
                assert_eq!(x, at, "w={w}: gap or overlap");
                at = x + width;
            }
            assert_eq!(at, wf, "w={w}");
            w += 7;
        }
        // Fractional widths too.
        for wf in [0.5, 130.25, 949.75] {
            let end = layout(wf, FIX.0, FIX.1, FIX.2).last().map(|p| p.1 + p.3);
            assert_eq!(end, Some(wf));
        }
        assert!(layout(-5.0, FIX.0, FIX.1, FIX.2).is_empty());
        assert!(layout(f64::NAN, FIX.0, FIX.1, FIX.2).is_empty());
    }

    #[test]
    fn wide_layout_is_tip_tiles_base() {
        let p = layout(400.0, FIX.0, FIX.1, FIX.2);
        let kinds: Vec<_> = p.iter().map(|q| q.0).collect();
        use SliceKind::*;
        assert_eq!(kinds, [Tip, Middle, Middle, Middle, Base]);
        assert_eq!(p[0], (Tip, 0.0, 0.0, FIX.0));
        assert_eq!(p[1].1, FIX.0);
        // The last tile is cropped, the base is right-aligned and whole.
        assert_eq!(p[3].3, 400.0 - FIX.2 - FIX.0 - 2.0 * FIX.1);
        assert_eq!(p[4], (Base, 400.0 - FIX.2, 0.0, FIX.2));
    }

    #[test]
    fn narrow_crops_tip_then_base() {
        let p = layout(FIX.2 + 5.0, FIX.0, FIX.1, FIX.2);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0], (SliceKind::Tip, 0.0, 0.0, 5.0));
        assert_eq!(p[1], (SliceKind::Base, 5.0, 0.0, FIX.2));
        let p = layout(FIX.2 - 10.0, FIX.0, FIX.1, FIX.2);
        assert_eq!(p, vec![(SliceKind::Base, 0.0, 10.0, FIX.2 - 10.0)]);
    }

    fn skin() -> SpriteBranch {
        SpriteBranch::new(sprite_fixture::branch_art())
    }

    #[test]
    fn centreline_is_continuous() {
        let s = skin();
        for w in [950.0, 1000.5, 1910.0] {
            for pick in [0, 1] {
                let line = if pick == 0 { s.centreline(w, 48.0, 48.0) } else { s.perch_line(w, 48.0, 48.0) };
                assert_eq!(line[0].0, 0.0);
                assert_eq!(line.last().unwrap().0, w);
                assert!(line.windows(2).all(|p| p[1].0 > p[0].0), "x increasing at w={w}");
            }
            // The slices' own polylines meet at each seam.
            for lines in
                [s.piece_lines(w, 48.0, 48.0, |s| &s.centreline), s.piece_lines(w, 48.0, 48.0, |s| &s.perch)]
            {
                for pair in lines.windows(2) {
                    let (a, b) = (pair[0].last().unwrap(), pair[1][0]);
                    assert_eq!(a.0, b.0);
                    assert!((a.1 - b.1).abs() <= 2.0, "seam jump {} vs {} at x={}", a.1, b.1, a.0);
                }
            }
        }
    }

    #[test]
    fn sloped_tiles_keep_their_slope_after_stitching() {
        let mut art = sprite_fixture::branch_art();
        art.middle.centreline = vec![(0.0, -60.0), (100.0, -30.0)];
        let s = SpriteBranch::new(art);
        let line = s.centreline(950.0, 48.0, 48.0);
        // Tiles start at x = 40 + 100k; local x 50 is mid-slope in every tile.
        for k in 0..4 {
            let y = crate::draw::skin::y_at(&line, 90.0 + 100.0 * f64::from(k));
            assert!((y - (96.0 - 45.0)).abs() < 0.1, "tile {k}: y {y}");
        }
        assert!(line.windows(2).all(|p| p[1].0 > p[0].0));
    }

    #[test]
    fn centreline_sits_on_the_band_bottom() {
        // Tip centreline starts 22 above its image bottom; band bottom = 96.
        let line = skin().centreline(950.0, 48.0, 48.0);
        assert_eq!(line[0], (0.0, 96.0 - 22.0));
    }

    #[test]
    fn no_panic_any_width() {
        let s = skin();
        let pal = Palette::fallback_cybr();
        for w in [0.0, 1.0, 3.0, 949.0, 950.0, 1910.0, 4000.0] {
            let surface = ImageSurface::create(Format::ARgb32, 64, 96).unwrap();
            let cr = Context::new(&surface).unwrap();
            s.body(&cr, &pal, w, 48.0, 48.0);
            for l in [s.centreline(w, 48.0, 48.0), s.perch_line(w, 48.0, 48.0)] {
                assert!(l.len() >= 2 && l.iter().all(|p| p.0.is_finite() && p.1.is_finite()), "w={w}");
                assert_eq!(l.last().unwrap().0, w);
            }
        }
    }

    /// (r, g, b, a) at a pixel, un-premultiplied: the fixture is opaque.
    fn px(surface: &mut ImageSurface, x: usize, y: usize) -> (u8, u8, u8, u8) {
        surface.flush();
        let stride = surface.stride() as usize;
        let d = surface.data().unwrap();
        let i = y * stride + x * 4;
        (d[i + 2], d[i + 1], d[i], d[i + 3])
    }

    #[test]
    fn body_paints_slices_on_the_bottom() {
        let s = skin();
        let pal = Palette::fallback_cybr();
        let w = 400;
        let mut surface = ImageSurface::create(Format::ARgb32, w, 96).unwrap();
        let cr = Context::new(&surface).unwrap();
        s.body(&cr, &pal, f64::from(w), 48.0, 48.0);
        drop(cr);
        let (tip, mid, base) = (sprite_fixture::TIP, sprite_fixture::MIDDLE, sprite_fixture::BASE);
        let rgb = |c: (u8, u8, u8)| (c.0, c.1, c.2, 255);
        // Slice images sit on y = 96: the tip is 30 tall, the base 70 (above top = 48).
        assert_eq!(px(&mut surface, 5, 95), rgb(tip));
        assert_eq!(px(&mut surface, 5, 65), (0, 0, 0, 0), "above the 30 px tip is empty");
        assert_eq!(px(&mut surface, TIP_W as usize + 3, 95), rgb(mid));
        assert_eq!(px(&mut surface, w as usize - 3, 95), rgb(base));
        assert_eq!(px(&mut surface, w as usize - 3, 30), rgb(base), "base rises above the branch top");
    }
}
