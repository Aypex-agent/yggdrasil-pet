//! The raven drawn from paper-doll art parts: each part is a PNG painted
//! nearest-neighbour, moved about its pivot. At rest the art shows its own
//! colours (red eyes, cyan accents); when the raven is active its theme colour
//! floods the eye and accent masks, with a phosphor halo around them.

use gtk4::cairo::{Context, Filter, Format, ImageSurface, SurfacePattern};
use ygg_core::palette::Palette;
use ygg_core::protocol::Actor;

use super::skin::{RavenMetrics, RavenPose, RavenSkin};
use crate::art::{Part, RavenArt};

/// Radians the near and far wing swing per unit of spread (negative: up).
const WING_NEAR_SWING: f64 = -1.1;
const WING_FAR_SWING: f64 = -0.9;
/// Tail swing at the breathing amplitude (`stretch - 1 = 0.025`).
const TAIL_SWING: f64 = 0.08;
const BREATH_AMPLITUDE: f64 = 0.025;
/// Head offset and growth at the bottom of a peck, in raven units.
const PECK_DX: f64 = 3.0;
const PECK_DY: f64 = 1.0;
const PECK_GROW: f64 = 0.15;
/// Opacity of the theme-colour flood through the masks, per unit of glow. At
/// 1.0 the art's base colour is fully covered at full glow.
const FLOOD_ALPHA_PER_GLOW: f64 = 1.0;
/// Phosphor bloom: the theme colour painted 1 raven unit out from the masks
/// at `BLOOM_NEAR` of the glow, and 2 units out at `BLOOM_FAR`.
const BLOOM_NEAR: f64 = 0.45;
const BLOOM_FAR: f64 = 0.2;
/// How far the bloom reaches, in raven units, and so the margin of a halo image.
const BLOOM_REACH: i32 = 2;

/// The cached halo of one mask: coverage images (alpha 255) of the near ring
/// (within 1 unit of the mask, not on it) and the far ring (within 2, not
/// within 1), Chebyshev squares, each `BLOOM_REACH` larger than the mask on
/// every side. Built once, so a frame costs one `mask` per ring.
struct Halo {
    near: ImageSurface,
    far: ImageSurface,
}

impl Halo {
    fn new(mask: &ImageSurface) -> Option<Halo> {
        let (w, h) = (mask.width(), mask.height());
        let (hw, hh) = (w + 2 * BLOOM_REACH, h + 2 * BLOOM_REACH);
        // Copy the mask into a surface we own, offset by the margin, to read its alpha.
        let mut copy = ImageSurface::create(Format::ARgb32, hw, hh).ok()?;
        {
            let cr = Context::new(&copy).ok()?;
            cr.set_source_surface(mask, f64::from(BLOOM_REACH), f64::from(BLOOM_REACH)).ok()?;
            cr.paint().ok()?;
        }
        let stride = copy.stride() as usize;
        let data = copy.data().ok()?;
        let on = |x: i32, y: i32| {
            (0..hw).contains(&x) && (0..hh).contains(&y) && data[y as usize * stride + x as usize * 4 + 3] != 0
        };
        // Chebyshev distance to the nearest mask pixel, capped at the reach + 1.
        let dist = |x: i32, y: i32| {
            (1..=BLOOM_REACH)
                .find(|&r| (-r..=r).any(|dy| (-r..=r).any(|dx| on(x + dx, y + dy))))
                .unwrap_or(BLOOM_REACH + 1)
        };
        let ring = |d: i32| -> Option<ImageSurface> {
            let mut out = ImageSurface::create(Format::ARgb32, hw, hh).ok()?;
            let ostride = out.stride() as usize;
            {
                let mut o = out.data().ok()?;
                for y in 0..hh {
                    for x in 0..hw {
                        if !on(x, y) && dist(x, y) == d {
                            let i = y as usize * ostride + x as usize * 4;
                            o[i..i + 4].copy_from_slice(&[255; 4]);
                        }
                    }
                }
            }
            Some(out)
        };
        let (near, far) = (ring(1)?, ring(2)?);
        drop(data);
        Some(Halo { near, far })
    }
}

pub struct SpriteRaven {
    art: RavenArt,
    /// Per part (same order), the halos of its eye and accent masks.
    halos: Vec<[Option<Halo>; 2]>,
}

impl SpriteRaven {
    pub fn new(art: RavenArt) -> SpriteRaven {
        let halos = art
            .parts
            .iter()
            .map(|p| [&p.eye_mask, &p.accent_mask].map(|m| m.as_ref().and_then(Halo::new)))
            .collect();
        SpriteRaven { art, halos }
    }
}

/// Paint `img` with its top-left at `origin`, nearest-neighbour: as the
/// source when `rgb` is `None`, else as a mask for that flat colour at `alpha`.
fn blit(cr: &Context, img: &ImageSurface, origin: (f64, f64), rgb: Option<((f64, f64, f64), f64)>) {
    let pat = SurfacePattern::create(img);
    pat.set_filter(Filter::Nearest);
    cr.save().ok();
    cr.translate(origin.0, origin.1);
    match rgb {
        None => {
            let _ = cr.set_source(&pat);
            let _ = cr.paint();
        }
        Some(((r, g, b), alpha)) => {
            cr.set_source_rgba(r, g, b, alpha);
            let _ = cr.mask(&pat);
        }
    }
    cr.restore().ok();
}

fn draw_part(cr: &Context, part: &Part, halos: &[Option<Halo>; 2], pose: &RavenPose, active: (f64, f64, f64)) {
    cr.save().ok();
    let (px, py) = part.pivot;
    cr.translate(px, py);
    match part.name.as_str() {
        "wing_near" => cr.rotate(WING_NEAR_SWING * pose.spread),
        "wing_far" => cr.rotate(WING_FAR_SWING * pose.spread),
        "head" => {
            cr.translate(PECK_DX * pose.peck, PECK_DY * pose.peck);
            cr.rotate(pose.head_tilt);
            let grow = 1.0 + PECK_GROW * pose.peck;
            cr.scale(grow, grow);
        }
        "tail" => cr.rotate(TAIL_SWING * (pose.stretch - 1.0) / BREATH_AMPLITUDE),
        _ => {}
    }
    cr.translate(-px, -py);
    blit(cr, &part.image, part.origin, None);
    let glow = pose.glow.clamp(0.0, 1.0);
    if glow > 0.0 {
        let masks = [&part.eye_mask, &part.accent_mask];
        // Halo first (below a visible alpha it is skipped), the flood on top of it.
        let reach = f64::from(BLOOM_REACH);
        let halo_origin = (part.origin.0 - reach, part.origin.1 - reach);
        for halo in halos.iter().flatten() {
            for (img, strength) in [(&halo.far, BLOOM_FAR), (&halo.near, BLOOM_NEAR)] {
                if strength * glow >= 1.0 / 255.0 {
                    blit(cr, img, halo_origin, Some((active, strength * glow)));
                }
            }
        }
        for mask in masks.into_iter().flatten() {
            blit(cr, mask, part.origin, Some((active, (FLOOD_ALPHA_PER_GLOW * glow).min(1.0))));
        }
    }
    cr.restore().ok();
}

impl RavenSkin for SpriteRaven {
    fn draw(&self, cr: &Context, pal: &Palette, pose: &RavenPose) {
        let sx = match pose.facing {
            0 => 0.75,
            f => f as f64,
        };
        let active = match pose.who {
            Actor::Muninn => pal.muninn_active,
            _ => pal.huginn_active,
        };
        cr.save().ok();
        cr.translate(pose.x, pose.y);
        cr.scale(sx, pose.stretch);
        for (part, halos) in self.art.parts.iter().zip(&self.halos) {
            draw_part(cr, part, halos, pose, (active.0, active.1, active.2));
        }
        cr.restore().ok();
    }

    fn metrics(&self) -> RavenMetrics {
        let parts = &self.art.parts;
        let reach = |p: &Part| {
            let (x, w) = (p.origin.0, f64::from(p.image.width()));
            (x.abs()).max((x + w).abs())
        };
        RavenMetrics {
            half_span: parts.iter().map(reach).fold(0.0, f64::max) + 1.0,
            height: parts.iter().map(|p| -p.origin.1).fold(0.0, f64::max),
            beak_tip: self.art.beak_tip,
        }
    }

    fn beak_tip_at(&self, pose: &RavenPose) -> (f64, f64) {
        // The head part's transform in `draw_part`, applied to the beak tip:
        // shift by the peck, tilt and grow about the head's pivot; then the
        // whole raven's stretch.
        let (bx, by) = self.art.beak_tip;
        let Some(head) = self.art.parts.iter().find(|p| p.name == "head") else {
            return (bx, by * pose.stretch);
        };
        let (px, py) = head.pivot;
        let grow = 1.0 + PECK_GROW * pose.peck;
        let (dx, dy) = (grow * (bx - px), grow * (by - py));
        let (sin, cos) = pose.head_tilt.sin_cos();
        let x = px + PECK_DX * pose.peck + dx * cos - dy * sin;
        let y = py + PECK_DY * pose.peck + dx * sin + dy * cos;
        (x, y * pose.stretch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::art::{load_art, sprite_fixture as fx};
    use gtk4::cairo::{Format, ImageSurface};
    use ygg_core::palette::{Rgb, mix};
    use ygg_core::protocol::Actor;

    const W: i32 = 200;
    const H: i32 = 240;
    /// Where the feet are drawn; at 6x the 20-unit-tall raven still fits.
    const FEET: (i32, i32) = (100, 220);

    fn skin() -> (tempfile::TempDir, SpriteRaven) {
        let t = tempfile::tempdir().unwrap();
        fx::write(t.path());
        let art = load_art(t.path()).0.huginn.expect("fixture raven loads");
        (t, SpriteRaven::new(art))
    }

    fn pose() -> RavenPose {
        RavenPose {
            who: Actor::Huginn,
            x: f64::from(FEET.0),
            y: f64::from(FEET.1),
            facing: 1,
            stretch: 1.0,
            head_tilt: 0.0,
            spread: 0.0,
            glow: 0.0,
            peck: 0.0,
        }
    }

    /// Straight (un-premultiplied) RGBA per pixel, row-major.
    struct Img(Vec<[u8; 4]>);

    impl Img {
        fn at(&self, x: i32, y: i32) -> [u8; 4] {
            self.0[(y * W + x) as usize]
        }
        fn pixels(&self, c: (u8, u8, u8)) -> Vec<(i32, i32)> {
            (0..H)
                .flat_map(|y| (0..W).map(move |x| (x, y)))
                .filter(|&(x, y)| self.at(x, y) == [c.0, c.1, c.2, 255])
                .collect()
        }
        fn centroid(&self, c: (u8, u8, u8)) -> (f64, f64) {
            let p = self.pixels(c);
            assert!(!p.is_empty(), "no pixels of {c:?}");
            let n = p.len() as f64;
            (p.iter().map(|q| f64::from(q.0)).sum::<f64>() / n, p.iter().map(|q| f64::from(q.1)).sum::<f64>() / n)
        }
    }

    fn render(s: &SpriteRaven, pal: &Palette, p: &RavenPose, scale: f64) -> Img {
        let mut surf = ImageSurface::create(Format::ARgb32, W, H).unwrap();
        {
            let cr = Context::new(&surf).unwrap();
            // Scale about the feet, as the summons does.
            cr.translate(p.x, p.y);
            cr.scale(scale, scale);
            cr.translate(-p.x, -p.y);
            s.draw(&cr, pal, p);
        }
        let stride = surf.stride() as usize;
        let data = surf.data().unwrap();
        let mut out = Vec::new();
        for y in 0..H as usize {
            for x in 0..W as usize {
                let o = y * stride + x * 4;
                let (b, g, r, a) = (data[o], data[o + 1], data[o + 2], data[o + 3]);
                // Premultiplied; undo it.
                let un = |v: u8| if a == 0 { 0 } else { (f64::from(v) * 255.0 / f64::from(a)).round() as u8 };
                out.push([un(r), un(g), un(b), a]);
            }
        }
        Img(out)
    }

    fn byte(v: f64) -> f64 {
        v * 255.0
    }

    fn close(px: [u8; 4], c: Rgb) {
        for (got, want) in px.iter().zip([c.0, c.1, c.2]) {
            assert!((f64::from(*got) - byte(want)).abs() <= 2.0, "{px:?} vs {c:?}");
        }
        assert_eq!(px[3], 255);
    }

    // Eye pixel on screen at facing 1, upright: head origin + eye pixel.
    const EYE: (i32, i32) = (FEET.0 + 4 + fx::EYE_PIXEL.0, FEET.1 - 20 + fx::EYE_PIXEL.1);

    /// A palette whose active colours are far from the art's red eye.
    fn pal_distinct() -> Palette {
        let mut p = Palette::fallback_cybr();
        p.huginn_active = Rgb(0.1, 0.9, 0.3);
        p.muninn_active = Rgb(0.9, 0.2, 0.9);
        p
    }

    fn art_eye() -> Rgb {
        Rgb(f64::from(fx::EYE_ART.0) / 255.0, f64::from(fx::EYE_ART.1) / 255.0, f64::from(fx::EYE_ART.2) / 255.0)
    }

    fn glowing(g: f64) -> RavenPose {
        RavenPose { glow: g, ..pose() }
    }

    #[test]
    fn rest_shows_art_colours() {
        let (_t, s) = skin();
        // Whatever the palette, at glow 0 the pixels are the art's own.
        for pal in [Palette::fallback_cybr(), pal_distinct()] {
            for who in [Actor::Huginn, Actor::Muninn] {
                let img = render(&s, &pal, &RavenPose { who, ..pose() }, 1.0);
                close(img.at(EYE.0, EYE.1), art_eye());
                // Masks add nothing: no halo outside the eye.
                assert_eq!(img.at(EYE.0 + 1, EYE.1)[3], 0);
                assert_eq!(img.at(EYE.0, EYE.1 - 1)[3], 0);
            }
        }
    }

    #[test]
    fn active_floods_theme_colour() {
        let (_t, s) = skin();
        let pal = pal_distinct();
        close(render(&s, &pal, &glowing(1.0), 1.0).at(EYE.0, EYE.1), pal.huginn_active);
        // Muninn floods with his own colour over the same art.
        let p = RavenPose { who: Actor::Muninn, ..glowing(1.0) };
        close(render(&s, &pal, &p, 1.0).at(EYE.0, EYE.1), pal.muninn_active);
    }

    #[test]
    fn flood_rises_with_glow() {
        let (_t, s) = skin();
        let pal = pal_distinct();
        close(render(&s, &pal, &glowing(0.5), 1.0).at(EYE.0, EYE.1), mix(art_eye(), pal.huginn_active, 0.5));
    }

    #[test]
    fn bloom_spills_one_unit() {
        let (_t, s) = skin();
        let pal = pal_distinct();
        let hue = |px: [u8; 4]| {
            for (got, want) in px.iter().zip([pal.huginn_active.0, pal.huginn_active.1, pal.huginn_active.2]) {
                assert!((f64::from(*got) - byte(want)).abs() <= 2.0, "{px:?} is not the theme hue");
            }
        };
        let on = render(&s, &pal, &glowing(1.0), 1.0);
        // One unit out (right of the eye and above it, over clear background): alpha 0.45.
        for (dx, dy) in [(1, 0), (0, -1), (1, -1)] {
            let px = on.at(EYE.0 + dx, EYE.1 + dy);
            assert!((i32::from(px[3]) - 115).abs() <= 2, "alpha {px:?}");
            hue(px);
        }
        // Two units out: 0.2.
        let px = on.at(EYE.0 + 2, EYE.1);
        assert!((i32::from(px[3]) - 51).abs() <= 2, "alpha {px:?}");
        hue(px);
        // The far ring is a filled Chebyshev square, not dots on the axes: the
        // knight-move and corner pixels (all over clear background) get 0.2 too.
        for (dx, dy) in [(2, -1), (2, -2), (1, -2), (0, -2), (-1, -2)] {
            let px = on.at(EYE.0 + dx, EYE.1 + dy);
            assert!((i32::from(px[3]) - 51).abs() <= 2, "alpha at ({dx},{dy}): {px:?}");
            hue(px);
        }
        assert_eq!(on.at(EYE.0 + 3, EYE.1 - 1)[3], 0);
        // Three units out: nothing.
        assert_eq!(on.at(EYE.0 + 3, EYE.1)[3], 0);
        // At rest it is clear; at half glow the halo is half as strong.
        assert_eq!(render(&s, &pal, &glowing(0.0), 1.0).at(EYE.0 + 1, EYE.1)[3], 0);
        let half = render(&s, &pal, &glowing(0.5), 1.0).at(EYE.0 + 1, EYE.1);
        assert!((i32::from(half[3]) - 57).abs() <= 2, "alpha {half:?}");
    }

    #[test]
    fn theme_change_recolours() {
        let (_t, s) = skin();
        let pal = Palette::fallback_cybr();
        let before = render(&s, &pal, &glowing(1.0), 1.0).at(EYE.0, EYE.1);
        let mut other = pal.clone();
        other.huginn_active = Rgb(0.9, 0.1, 0.8);
        let after = render(&s, &other, &glowing(1.0), 1.0).at(EYE.0, EYE.1);
        assert_ne!(before, after);
        close(after, other.huginn_active);
    }

    /// No fully empty row or column inside the bounding box of head + body.
    fn assert_connected(img: &Img) {
        let solid: Vec<(i32, i32)> = [fx::HEAD, fx::BODY].iter().flat_map(|&c| img.pixels(c)).collect();
        let (x0, x1) = (solid.iter().map(|p| p.0).min().unwrap(), solid.iter().map(|p| p.0).max().unwrap());
        let (y0, y1) = (solid.iter().map(|p| p.1).min().unwrap(), solid.iter().map(|p| p.1).max().unwrap());
        for x in x0..=x1 {
            assert!(solid.iter().any(|p| p.0 == x), "gap at column {x}");
        }
        for y in y0..=y1 {
            assert!(solid.iter().any(|p| p.1 == y), "gap at row {y}");
        }
    }

    #[test]
    fn facing_left_mirrors_about_the_feet() {
        let (_t, s) = skin();
        let pal = Palette::fallback_cybr();
        let right = render(&s, &pal, &pose(), 1.0);
        let mut p = pose();
        p.facing = -1;
        let left = render(&s, &pal, &p, 1.0);
        let (cr, cl) = (right.centroid(fx::HEAD).0, left.centroid(fx::HEAD).0);
        assert!(cr > 100.0 && cl < 100.0, "head right of feet when facing right, left otherwise: {cr} {cl}");
        // Pixel i covers [i, i+1), so the mirror of index i about x=100 is 199 - i.
        assert!((cr + cl - 199.0).abs() < 1e-6, "{cr} + {cl}");
        assert_connected(&right);
        assert_connected(&left);
    }

    #[test]
    fn nearest_at_six_x() {
        assert_crisp_at_six_x(&pose());
    }

    #[test]
    fn nearest_at_six_x_while_rotated() {
        // Every moving part turned: wings spread, head tilted and pecking.
        assert_crisp_at_six_x(&RavenPose { spread: 0.7, head_tilt: 0.14, peck: 0.6, ..pose() });
    }

    #[test]
    fn nearest_at_six_x_glowing() {
        assert_crisp_at_six_x(&glowing(1.0));
    }

    /// At 6x every pixel is fully clear or fully opaque, in a fixture colour.
    /// At full glow the bloom is alpha-blended by design, so pixels within its
    /// reach (2 units = 12 px) of the eye are exempt; the flood itself, the
    /// eye block, is still checked: solid theme colour.
    fn assert_crisp_at_six_x(p: &RavenPose) {
        let (_t, s) = skin();
        let pal = pal_distinct();
        let img = render(&s, &pal, p, 6.0);
        let active = pal.huginn_active;
        let rgb = |c: Rgb| [byte(c.0).round() as u8, byte(c.1).round() as u8, byte(c.2).round() as u8];
        let mut allowed: Vec<[u8; 3]> =
            [fx::LEGS, fx::BODY, fx::TAIL, fx::WING_FAR, fx::HEAD, fx::WING_NEAR].iter().map(|c| [c.0, c.1, c.2]).collect();
        allowed.push(rgb(art_eye()));
        allowed.push(rgb(active));
        // The eye pixel, scaled 6x about the feet.
        let (ex0, ey0) = (FEET.0 + 6 * (4 + fx::EYE_PIXEL.0), FEET.1 + 6 * (-20 + fx::EYE_PIXEL.1));
        let in_bloom = |x: i32, y: i32| p.glow > 0.0 && (ex0 - 12..ex0 + 6 + 12).contains(&x) && (ey0 - 12..ey0 + 6 + 12).contains(&y);
        let mut seen = 0;
        for y in 0..H {
            for x in 0..W {
                let px = img.at(x, y);
                if in_bloom(x, y) && !((ex0..ex0 + 6).contains(&x) && (ey0..ey0 + 6).contains(&y)) {
                    continue;
                }
                assert!(px[3] == 0 || px[3] == 255, "blended alpha {px:?} at {x},{y}");
                if px[3] == 255 {
                    seen += 1;
                    assert!(
                        allowed.iter().any(|a| a.iter().zip(px).all(|(a, p)| (i32::from(*a) - i32::from(p)).abs() <= 1)),
                        "colour {px:?} is not in the fixture palette"
                    );
                }
            }
        }
        assert!(seen > 1000, "something big was drawn, got {seen} pixels");
        // The head only sits where `ex0, ey0` say while it is upright.
        if p.head_tilt == 0.0 && p.peck == 0.0 {
            let want = if p.glow >= 1.0 { rgb(active) } else { rgb(art_eye()) };
            let eye = img.at(ex0 + 3, ey0 + 3);
            assert!(eye[..3].iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 1), "the eye block at 6x: {eye:?} vs {want:?}");
        }
    }

    #[test]
    fn wings_rotate_with_spread() {
        let (_t, s) = skin();
        let pal = Palette::fallback_cybr();
        let mut p = pose();
        let mut last = f64::MAX;
        for spread in [0.0, 0.5, 1.0] {
            p.spread = spread;
            let y = render(&s, &pal, &p, 1.0).centroid(fx::WING_NEAR).1;
            assert!(y < last, "wing centroid y {y} should be above {last} at spread {spread}");
            last = y;
        }
    }

    #[test]
    fn peck_moves_the_head_forward_and_down() {
        let (_t, s) = skin();
        let pal = Palette::fallback_cybr();
        let up = render(&s, &pal, &pose(), 1.0).centroid(fx::HEAD);
        let mut p = pose();
        p.peck = 1.0;
        let down = render(&s, &pal, &p, 1.0).centroid(fx::HEAD);
        assert!(down.0 > up.0 + 1.0 && down.1 > up.1 + 0.25, "{up:?} -> {down:?}");
    }

    #[test]
    fn metrics_from_art() {
        let (_t, s) = skin();
        let m = s.metrics();
        // Widest reach: tail at x = -14, plus a pixel; tallest: head top at y = -20.
        assert_eq!(m.half_span, 15.0);
        assert_eq!(m.height, 20.0);
        assert_eq!(m.beak_tip, (11.0, -17.0));
    }
}

/// A manual check of real art, not a regression test: with `YGGD_ART_CHECK_DIR`
/// set to a packed art dir, print each raven's metrics and render it at 1x,
/// 4x and 8x, glow 0 and 1, into `YGGD_ART_CHECK_OUT` (default `/tmp`):
/// `YGGD_ART_CHECK_DIR=/path cargo test -p yggd art_check -- --ignored --nocapture`.
#[cfg(test)]
mod art_check {
    use super::*;
    use crate::art::load_art;
    use gtk4::cairo::{Format, ImageSurface};
    use std::path::PathBuf;
    use ygg_core::protocol::Actor;

    #[test]
    #[ignore = "needs YGGD_ART_CHECK_DIR"]
    fn render_real_art() {
        let Ok(dir) = std::env::var("YGGD_ART_CHECK_DIR") else { return };
        let out = PathBuf::from(std::env::var("YGGD_ART_CHECK_OUT").unwrap_or_else(|_| "/tmp".into()));
        let arts = load_art(std::path::Path::new(&dir)).0;
        let pal = Palette::fallback_cybr();
        for (who, art) in [(Actor::Huginn, arts.huginn), (Actor::Muninn, arts.muninn)] {
            let name = if who == Actor::Huginn { "huginn" } else { "muninn" };
            let Some(art) = art else {
                println!("{name}: not loaded");
                continue;
            };
            let sk = SpriteRaven::new(art);
            let m = sk.metrics();
            println!("{name}: half_span {} height {} beak_tip {:?}", m.half_span, m.height, m.beak_tip);
            for scale in [1.0, 4.0, 8.0] {
                for glow in [0.0, 1.0] {
                    let (w, h) = (((m.half_span * 2.0 + 12.0) * scale) as i32, ((m.height + 16.0) * scale) as i32);
                    let surf = ImageSurface::create(Format::ARgb32, w, h).unwrap();
                    {
                        let cr = Context::new(&surf).unwrap();
                        cr.set_source_rgb(0.06, 0.08, 0.13);
                        cr.paint().unwrap();
                        let feet = (f64::from(w) / 2.0, f64::from(h) - 6.0 * scale);
                        cr.translate(feet.0, feet.1);
                        cr.scale(scale, scale);
                        let pose = RavenPose {
                            who,
                            x: 0.0,
                            y: 0.0,
                            facing: 1,
                            stretch: 1.0,
                            head_tilt: 0.0,
                            spread: 0.0,
                            glow,
                            peck: 0.0,
                        };
                        sk.draw(&cr, &pal, &pose);
                    }
                    let path = out.join(format!("{name}_{}x_glow{}.png", scale as i32, glow as i32));
                    surf.write_to_png(&mut std::fs::File::create(&path).unwrap()).unwrap();
                    println!("  wrote {}", path.display());
                }
            }
        }
    }
}
