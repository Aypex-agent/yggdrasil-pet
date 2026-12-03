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
/// overlap. The base is right-aligned at `w - base_w`; whole middle tiles are
/// laid leftward from its left edge, so a tile's last column meets the next
/// tile's or the base's first; the tip fills what remains at the left, cropped
/// from its left (`src_x = tip_w - shown`), so its last column meets a tile's
/// first.
///
/// The art guarantees `tip_w >= mid_w`, so a tip always shows once anything is
/// left of the base. With `left = w - base_w`: `left <= tip_w` gives the tip
/// alone (cropped to `left`); otherwise the tip fills `rest = left - n * mid_w`
/// where `n` is the most whole tiles leaving `rest > 0`, so `rest` is in
/// `(0, mid_w]` and, at an exact multiple, a full `mid_w` of tip shows. Below
/// `base_w`, the base is cropped from its left. `w <= 0` gives no pieces.
pub fn layout(w: f64, tip_w: f64, mid_w: f64, base_w: f64) -> Vec<(SliceKind, f64, f64, f64)> {
    let mut out = Vec::new();
    if w.is_nan() || w <= 0.0 {
        return out;
    }
    let base_shown = base_w.min(w).max(0.0);
    let left = w - base_shown;
    if left > 0.0 {
        let tiles = if mid_w > 0.0 && left > tip_w { (left / mid_w).ceil() - 1.0 } else { 0.0 };
        let rest = left - tiles * mid_w;
        // Rounding must not let the tip's share exceed the tip itself.
        let rest = if tiles > 0.0 { rest.min(tip_w) } else { rest };
        out.push((SliceKind::Tip, 0.0, tip_w - rest, rest));
        let mut x = rest;
        for _ in 0..tiles as usize {
            out.push((SliceKind::Middle, x, 0.0, mid_w));
            x += mid_w;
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
    use crate::art::sprite_fixture::{self, TIP_W};
    use gtk4::cairo::{Format, ImageSurface};

    /// The brief's sweep geometry: tip 130, middle 100, base 90.
    const SWEEP: (f64, f64, f64) = (130.0, 100.0, 90.0);

    fn sweep_widths() -> Vec<f64> {
        let mut ws: Vec<f64> = (0..=4000).map(f64::from).collect();
        ws.extend([0.5, 90.25, 130.25, 190.5, 220.0 + 1e-9, 949.75, 3999.999]);
        ws
    }

    #[test]
    fn layout_covers_every_width_once() {
        for wf in sweep_widths() {
            let pieces = layout(wf, SWEEP.0, SWEEP.1, SWEEP.2);
            let mut at = 0.0;
            for &(_, x, _, width) in &pieces {
                assert!(width > 0.0, "w={wf}: empty piece");
                assert_eq!(x, at, "w={wf}: gap or overlap");
                at = x + width;
            }
            assert!((at - wf).abs() < 1e-6, "w={wf}: pieces sum to {at}");
        }
        assert!(layout(-5.0, SWEEP.0, SWEEP.1, SWEEP.2).is_empty());
        assert!(layout(f64::NAN, SWEEP.0, SWEEP.1, SWEEP.2).is_empty());
    }

    #[test]
    fn wide_layout_is_tip_tiles_base() {
        // 400 - 90 = 310 left of the base: three whole tiles and a 10 px tip.
        use SliceKind::*;
        let (t, m, b) = SWEEP;
        assert_eq!(
            layout(400.0, t, m, b),
            vec![
                (Tip, 0.0, t - 10.0, 10.0),
                (Middle, 10.0, 0.0, m),
                (Middle, 10.0 + m, 0.0, m),
                (Middle, 10.0 + 2.0 * m, 0.0, m),
                (Base, 310.0, 0.0, b),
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
            assert!((src_x + width - full).abs() < 1e-6, "w={w}: {kind:?} piece {i} not cropped from its left: {p:?}");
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
                matches!((a, b), (Tip, Middle) | (Middle, Middle) | (Middle, Base) | (Tip, Base)),
                "w={w}: {a:?} -> {b:?} is not a native join: {p:?}"
            );
        }
    }

    #[test]
    fn every_join_is_native() {
        for wf in sweep_widths() {
            assert_native_joins(wf, SWEEP);
        }
    }

    #[test]
    fn a_tip_shows_whenever_anything_is_left_of_the_base() {
        use SliceKind::*;
        let (t, m, b) = SWEEP;
        for wf in sweep_widths() {
            let p = layout(wf, t, m, b);
            let has_tip = p.first().is_some_and(|q| q.0 == Tip);
            assert_eq!(has_tip, wf - b > 0.0, "w={wf}: {p:?}");
            // No tip-less middle crop: a middle piece is only ever whole.
            assert!(p.iter().all(|q| q.0 != Middle || (q.2 == 0.0 && q.3 == m)), "w={wf}: {p:?}");
        }
        // At exact multiples a whole mid_w of tip shows, never a zero-width one.
        for k in 1..=39 {
            let w = b + f64::from(k) * m;
            let p = layout(w, t, m, b);
            assert_eq!(p[0], (Tip, 0.0, t - m, m), "w={w}");
            assert_eq!(p.iter().filter(|q| q.0 == Middle).count(), k as usize - 1, "w={w}");
        }
    }

    #[test]
    fn short_of_the_tip_only_the_tip_shows() {
        use SliceKind::*;
        let (t, m, b) = SWEEP;
        // 5 px left of the base: the right 5 px of the tip, no middle tile.
        assert_eq!(layout(b + 5.0, t, m, b), vec![(Tip, 0.0, t - 5.0, 5.0), (Base, 5.0, 0.0, b)]);
        // Left of the base exactly the tip's width: the whole tip.
        assert_eq!(layout(b + t, t, m, b), vec![(Tip, 0.0, 0.0, t), (Base, t, 0.0, b)]);
        // Below the base's width, the base is cropped from its left.
        assert_eq!(layout(b - 10.0, t, m, b), vec![(Base, 0.0, 10.0, b - 10.0)]);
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
        // A whole tip (130 of 130 left of the base): its centreline starts 22 above its image bottom; band bottom = 96.
        let line = skin().centreline(190.0, 48.0, 48.0);
        assert_eq!(line[0], (0.0, 96.0 - 22.0));
        // A tip cropped to its right 25 px (of 130) starts part-way along its line.
        let line = skin().centreline(885.0, 48.0, 48.0);
        let tip = &sprite_fixture::branch_art().tip.centreline;
        assert_eq!(line[0], (0.0, 96.0 + crate::draw::skin::y_at(tip, 105.0)));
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
