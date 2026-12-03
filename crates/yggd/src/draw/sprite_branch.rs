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
/// overlap, and every join is one the art was drawn for: the base is
/// right-aligned at `w - base_w`; whole middle tiles are laid leftward from the
/// base's left edge, so a tile's last column always meets the next tile's or
/// the base's first; what remains at the left is the tip, cropped from its left
/// (`src_x = tip_w - shown`), so its last column meets a tile's first.
///
/// When the space left of the base is smaller than one middle tile, or what
/// remains after the whole tiles is wider than the tip, the leftmost middle
/// tile is cropped from its left instead and the tip is not drawn. Below
/// `base_w`, the base is cropped from its left. `w <= 0` gives no pieces.
pub fn layout(w: f64, tip_w: f64, mid_w: f64, base_w: f64) -> Vec<(SliceKind, f64, f64, f64)> {
    let mut out = Vec::new();
    if w.is_nan() || w <= 0.0 {
        return out;
    }
    let base_shown = base_w.min(w).max(0.0);
    let left = w - base_shown;
    if left > 0.0 {
        if mid_w > 0.0 {
            let whole = (left / mid_w).floor();
            let rest = left - whole * mid_w;
            let mut x = 0.0;
            if rest > 0.0 {
                let tip_fits = whole >= 1.0 && rest <= tip_w;
                let (kind, full) = if tip_fits { (SliceKind::Tip, tip_w) } else { (SliceKind::Middle, mid_w) };
                out.push((kind, 0.0, full - rest, rest));
                x = rest;
            }
            for _ in 0..whole as usize {
                out.push((SliceKind::Middle, x, 0.0, mid_w));
                x += mid_w;
            }
        } else {
            // No tile to lay: the tip alone, right-aligned against the base.
            let shown = tip_w.min(left).max(0.0);
            if shown > 0.0 {
                out.push((SliceKind::Tip, left - shown, tip_w - shown, shown));
            }
        }
    }
    if base_shown > 0.0 {
        out.push((SliceKind::Base, left, base_w - base_shown, base_shown));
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
        // 400 - 60 = 340 left of the base: three whole tiles and a whole tip.
        let p = layout(400.0, FIX.0, FIX.1, FIX.2);
        use SliceKind::*;
        assert_eq!(
            p,
            vec![
                (Tip, 0.0, 0.0, FIX.0),
                (Middle, FIX.0, 0.0, FIX.1),
                (Middle, FIX.0 + FIX.1, 0.0, FIX.1),
                (Middle, FIX.0 + 2.0 * FIX.1, 0.0, FIX.1),
                (Base, 400.0 - FIX.2, 0.0, FIX.2),
            ]
        );
    }

    /// Every join between pieces is one the art was drawn for: the tip's last
    /// column meets a middle's first, a middle's last meets the next middle's
    /// first or the base's first. Only the leftmost piece and (below base_w)
    /// the base are cropped, both from their left.
    fn assert_native_joins(w: f64, (tip_w, mid_w, base_w): (f64, f64, f64)) {
        use SliceKind::*;
        let p = layout(w, tip_w, mid_w, base_w);
        for (i, &(kind, _, src_x, width)) in p.iter().enumerate() {
            let full = match kind {
                Tip => tip_w,
                Middle => mid_w,
                Base => base_w,
            };
            // Everything ends at its slice's last column: crops are from the left.
            assert_eq!(src_x + width, full, "w={w}: {kind:?} piece {i} not cropped from its left: {p:?}");
            if i > 0 {
                assert_eq!(src_x, 0.0, "w={w}: {kind:?} piece {i} is cropped but not leftmost: {p:?}");
            }
            if kind == Tip {
                assert_eq!(i, 0, "w={w}: the tip is leftmost");
            }
        }
        for pair in p.windows(2) {
            let (a, b) = (pair[0].0, pair[1].0);
            assert!(
                matches!((a, b), (Tip, Middle) | (Middle, Middle) | (Middle, Base)),
                "w={w}: {a:?} -> {b:?} is not a native join: {p:?}"
            );
        }
    }

    #[test]
    fn every_join_is_native() {
        let mut w = 1;
        while w <= 4000 {
            assert_native_joins(f64::from(w), FIX);
            // A tip wider than a middle tile, too.
            assert_native_joins(f64::from(w), (130.0, FIX.1, FIX.2));
            w += 1;
        }
        for wf in [0.5, 130.25, 949.75] {
            assert_native_joins(wf, FIX);
        }
    }

    #[test]
    fn tip_is_cropped_from_its_left() {
        use SliceKind::*;
        // 60 + 3 * 100 + 25: the tip shows its right 25 px.
        let p = layout(385.0, FIX.0, FIX.1, FIX.2);
        assert_eq!(p[0], (Tip, 0.0, FIX.0 - 25.0, 25.0));
        assert_eq!(p[1], (Middle, 25.0, 0.0, FIX.1));
        // Exactly whole tiles: no tip.
        let p = layout(360.0, FIX.0, FIX.1, FIX.2);
        assert_eq!(p[0], (Middle, 0.0, 0.0, FIX.1));
        assert!(p.iter().all(|q| q.0 != Tip));
    }

    #[test]
    fn short_of_one_tile_the_middle_is_cropped_and_no_tip() {
        use SliceKind::*;
        // 5 px left of the base: the right 5 px of a middle tile.
        assert_eq!(layout(FIX.2 + 5.0, FIX.0, FIX.1, FIX.2), vec![(Middle, 0.0, FIX.1 - 5.0, 5.0), (Base, 5.0, 0.0, FIX.2)]);
        // Below the base's width, the base is cropped from its left.
        assert_eq!(layout(FIX.2 - 10.0, FIX.0, FIX.1, FIX.2), vec![(Base, 0.0, 10.0, FIX.2 - 10.0)]);
    }

    #[test]
    fn remainder_wider_than_the_tip_is_a_cropped_tile() {
        use SliceKind::*;
        // 60 + 3 * 100 + 70: 70 px do not fit the 40 px tip.
        let p = layout(430.0, FIX.0, FIX.1, FIX.2);
        assert_eq!(p[0], (Middle, 0.0, FIX.1 - 70.0, 70.0));
        assert_eq!(p.len(), 5);
        assert!(p.iter().all(|q| q.0 != Tip));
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
        for w in [900.0, 950.0] {
            let line = s.centreline(w, 48.0, 48.0);
            // Local x 50 is mid-slope in every whole tile.
            let starts: Vec<f64> = s
                .pieces(w)
                .iter()
                .filter(|p| p.0 == SliceKind::Middle && p.2 == 0.0)
                .map(|p| p.1)
                .collect();
            assert_eq!(starts.len(), 8, "w={w}");
            for x in starts {
                let y = crate::draw::skin::y_at(&line, x + 50.0);
                assert!((y - (96.0 - 45.0)).abs() < 0.1, "w={w}: tile at {x}: y {y}");
            }
            assert!(line.windows(2).all(|p| p[1].0 > p[0].0));
        }
    }

    #[test]
    fn centreline_sits_on_the_band_bottom() {
        // A whole tip: its centreline starts 22 above its image bottom; band bottom = 96.
        let line = skin().centreline(900.0, 48.0, 48.0);
        assert_eq!(line[0], (0.0, 96.0 - 22.0));
        // A tip cropped to its right 25 px starts mid-way along its line.
        let line = skin().centreline(885.0, 48.0, 48.0);
        let tip = &sprite_fixture::branch_art().tip.centreline;
        assert_eq!(line[0], (0.0, 96.0 + crate::draw::skin::y_at(tip, 15.0)));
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
