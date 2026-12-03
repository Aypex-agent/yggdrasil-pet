//! The summons overlay: a full-monitor, click-through layer surface that plays
//! a raven peek from a bottom corner and, for a summons, a flyby after it.

use std::cell::Cell;
use std::f64::consts::PI;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4 as gtk;
use gtk::prelude::*;
use gtk4_layer_shell::{Edge, Layer, LayerShell};
use ygg_core::geometry::Corner;
use ygg_core::hypr::Monitor;
use ygg_core::palette::Palette;
use ygg_core::protocol::Actor;
use ygg_core::session::{Cue, CueKind};

use crate::draw::raven::{Raven, RavenMode};
use crate::draw::skin::{RavenPose, RavenSkin};
use crate::perch::{ease_out, frame_due, gdk_monitor, overlay_window};

/// The peeking raven is drawn at this multiple of the perch scale.
const PEEK_SCALE: f64 = 3.0;
/// The flyby raven grows from far to near along its arc, as if it swoops
/// toward the screen and past it.
const FLY_SCALE_FAR: f64 = 2.5;
const FLY_SCALE_NEAR: f64 = 6.0;
const SLIDE_IN: f64 = 0.3;
const HOLD_END: f64 = 1.5;
const PEEK_END: f64 = 1.8;
/// Peck jabs in the peek's hold: start times and the length of each, seconds.
const PECK_STARTS: [f64; 2] = [0.55, 0.85];
const PECK_SECS: f64 = 0.12;
/// The tap flash shows while the peck is above this, as a square this many
/// raven units wide.
const FLASH_THRESHOLD: f64 = 0.8;
const FLASH_SIZE: f64 = 3.0;
const FLY_START: f64 = 2.8;
const FLY_SECS: f64 = 1.2;
const FLY_END: f64 = FLY_START + FLY_SECS;
/// How far the raven's feet sit below the bottom edge, in raven units (times
/// the scale for pixels): fully hidden, and holding with just the head up.
const HIDDEN_DROP: f64 = 35.0;
const SHOWN_DROP: f64 = 15.0;
/// Head tilt at its widest, radians.
const TILT: f64 = 0.14;
/// Distance of the raven's feet from the side edge while peeking, in raven
/// units.
const PEEK_INSET: f64 = 35.0;

/// The flyby arc as (distance in from the side edge, height above the bottom
/// edge), joined by straight segments: in from off-screen at the side, across
/// the corner, out below the bottom edge. Nothing within the screen goes past
/// 360 px of either edge.
const ARC: [(f64, f64); 8] = [
    (-80.0, 320.0), (40.0, 300.0), (120.0, 250.0), (190.0, 180.0),
    (240.0, 110.0), (275.0, 40.0), (295.0, -30.0), (305.0, -110.0),
];

/// Where the raven's feet are `t` seconds into the flyby, unclipped so the
/// raven slides across the screen edge. `None` once the flyby has ended; before
/// it starts, it waits at the first point.
pub fn flyby_raw(t: f64, corner: Corner, mon_w: f64, mon_h: f64) -> Option<(f64, f64)> {
    if t > FLY_SECS {
        return None;
    }
    let u = (t / FLY_SECS).clamp(0.0, 1.0) * (ARC.len() - 1) as f64;
    let i = (u.floor() as usize).min(ARC.len() - 2);
    let f = u - i as f64;
    let a = ARC[i].0 + (ARC[i + 1].0 - ARC[i].0) * f;
    let b = ARC[i].1 + (ARC[i + 1].1 - ARC[i].1) * f;
    let x = match corner {
        Corner::BottomRight => mon_w - a,
        Corner::BottomLeft => a,
    };
    Some((x, mon_h - b))
}

/// The peek `t` seconds in: how far the raven has risen (0 hidden, 1 holding)
/// and its head tilt. `None` once it has gone.
fn peek_pose(t: f64) -> Option<(f64, f64)> {
    if t < 0.0 || t >= PEEK_END {
        None
    } else if t < SLIDE_IN {
        Some((ease_out(t / SLIDE_IN), 0.0))
    } else if t < HOLD_END {
        Some((1.0, TILT * (PI * (t - SLIDE_IN) / (HOLD_END - SLIDE_IN)).sin()))
    } else {
        Some((1.0 - ease_out((t - HOLD_END) / (PEEK_END - HOLD_END)), 0.0))
    }
}

/// How hard the peek raven pecks `t` seconds in: 0 to 1 and back over each jab.
/// Only a repeat summons pecks (the user already missed one); a first summons
/// and a `waiting` peek never do.
fn peck_at(t: f64, repeat: u32, kind: CueKind) -> f64 {
    if repeat == 0 || kind != CueKind::Summons {
        return 0.0;
    }
    PECK_STARTS
        .iter()
        .find(|&&s| (s..s + PECK_SECS).contains(&t))
        .map_or(0.0, |s| (PI * (t - s) / PECK_SECS).sin())
}

/// The flyby raven's scale `t` seconds into the flyby: slow growth while far,
/// fast as it nears.
fn flyby_scale(t: f64) -> f64 {
    let u = (t / FLY_SECS).clamp(0.0, 1.0);
    FLY_SCALE_FAR + (FLY_SCALE_NEAR - FLY_SCALE_FAR) * u * u
}

/// Total running time of a cue.
fn total_secs(kind: CueKind) -> f64 {
    match kind {
        CueKind::Peek => PEEK_END,
        CueKind::Summons => FLY_END,
    }
}

/// How long after creation a cue's window is destroyed no matter what: the
/// cue's length plus 2 s for a slow map. Without frames (output off, session
/// locked) the tick that normally ends the cue never runs.
fn watchdog(kind: CueKind) -> Duration {
    Duration::from_secs_f64(total_secs(kind) + 2.0)
}

/// A cue's timeline: starts at the first frame, not when the window is made,
/// so a slow map does not clip the peek.
#[derive(Default)]
struct CueClock(Cell<Option<Instant>>);

impl CueClock {
    /// Seconds into the cue at `now`; the first call starts the clock.
    fn t(&self, now: Instant) -> f64 {
        let start = self.0.get().unwrap_or(now);
        self.0.set(Some(start));
        now.duration_since(start).as_secs_f64()
    }
}

/// Which way a raven faces to look into the screen from `corner`.
fn facing(corner: Corner) -> i8 {
    match corner {
        Corner::BottomLeft => 1,
        Corner::BottomRight => -1,
    }
}

/// One raven to draw: mode, feet position, facing, head tilt and scale.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Frame {
    mode: RavenMode,
    x: f64,
    y: f64,
    face: i8,
    tilt: f64,
    scale: f64,
    peck: f64,
}

/// Every raven to draw `t` seconds into a cue on a `w` x `h` monitor. The
/// overlay draws exactly this.
fn summons_frame(t: f64, corner: Corner, kind: CueKind, repeat: u32, w: f64, h: f64) -> Vec<Frame> {
    let mut out = Vec::new();
    if let Some((rise, tilt)) = peek_pose(t) {
        let x = match corner {
            Corner::BottomLeft => PEEK_INSET * PEEK_SCALE,
            Corner::BottomRight => w - PEEK_INSET * PEEK_SCALE,
        };
        let y = h + (HIDDEN_DROP + (SHOWN_DROP - HIDDEN_DROP) * rise) * PEEK_SCALE;
        let face = facing(corner);
        out.push(Frame { mode: RavenMode::Peek, x, y, face, tilt, scale: PEEK_SCALE, peck: peck_at(t, repeat, kind) });
    }
    if kind == CueKind::Summons && t >= FLY_START
        && let Some((x, y)) = flyby_raw(t - FLY_START, corner, w, h)
    {
        let scale = flyby_scale(t - FLY_START);
        out.push(Frame { mode: RavenMode::Flyby, x, y, face: facing(corner), tilt: 0.0, scale, peck: 0.0 });
    }
    out
}

/// Centre of the tap flash in raven units about the feet: the skin's beak tip
/// for `pose` (peck included), mirrored with `face`.
fn flash_centre(skin: &dyn RavenSkin, pose: &RavenPose, face: i8) -> (f64, f64) {
    let (bx, by) = skin.beak_tip_at(pose);
    (bx * f64::from(face), by)
}

fn paint(cr: &gtk::cairo::Context, pal: &Palette, skin: &Rc<dyn RavenSkin>, cue: &Cue, corner: Corner, t: f64, (w, h): (f64, f64)) {
    cr.save().ok();
    cr.set_operator(gtk::cairo::Operator::Clear);
    let _ = cr.paint();
    cr.restore().ok();

    let mut raven = Raven::new(Actor::Huginn, skin.clone());
    for f in summons_frame(t, corner, cue.kind, cue.repeat, w, h) {
        raven.pose_for_cue(f.mode, 0.0, 0.0, f.face, t);
        cr.save().ok();
        cr.translate(f.x, f.y);
        cr.rotate(f.tilt * f.face as f64);
        cr.scale(f.scale, f.scale);
        // A cue raven does not breathe: neutral stretch.
        let pose = RavenPose { stretch: 1.0, peck: f.peck, ..raven.pose() };
        skin.draw(cr, pal, &pose);
        if f.peck > FLASH_THRESHOLD {
            let (bx, by) = flash_centre(skin.as_ref(), &pose, f.face);
            let c = pal.huginn_active;
            cr.set_source_rgba(c.0, c.1, c.2, f.peck);
            cr.rectangle(bx - FLASH_SIZE / 2.0, by - FLASH_SIZE / 2.0, FLASH_SIZE, FLASH_SIZE);
            let _ = cr.fill();
        }
        cr.restore().ok();
    }
}

thread_local! {
    /// The id of the cue playing now, if any.
    static PLAYING: Cell<Option<u64>> = const { Cell::new(None) };
    static LAST_ID: Cell<u64> = const { Cell::new(0) };
}

/// Cue `id` is over. A late watchdog from an earlier cue leaves a newer one be.
fn finish(id: u64) {
    if PLAYING.get() == Some(id) {
        PLAYING.set(None);
    }
}

/// Play a cue on `monitor`, repainting at most `fps` times a second. A cue that
/// arrives while another is playing is dropped, not queued.
pub fn play(
    app: &gtk::Application,
    monitor: &Monitor,
    corner: Corner,
    cue: &Cue,
    palette: &Palette,
    skin: &Rc<dyn RavenSkin>,
    fps: u32,
) {
    if PLAYING.get().is_some() {
        return;
    }
    let Some(gdk_mon) = gdk_monitor(&monitor.name) else {
        eprintln!("yggd: summons: no output named {}", monitor.name);
        return;
    };
    let id = LAST_ID.get() + 1;
    LAST_ID.set(id);
    PLAYING.set(Some(id));

    // Overlay, so the summons shows over fullscreen games too.
    let window = overlay_window(app, "yggdrasil-summons", "yggd-summons", Layer::Overlay);
    for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        window.set_anchor(e, true);
    }
    window.set_monitor(Some(&gdk_mon));
    window.connect_destroy(move |_| finish(id));

    let kind = cue.kind;
    let cue = cue.clone();
    let clock = Rc::new(CueClock::default());
    let pal = palette.clone();
    let skin = skin.clone();
    let area = gtk::DrawingArea::new();
    let c = clock.clone();
    area.set_draw_func(move |_, cr, w, h| {
        paint(cr, &pal, &skin, &cue, corner, c.t(Instant::now()), (w as f64, h as f64));
    });
    window.set_child(Some(&area));

    let total = total_secs(kind);
    let last_frame = Cell::new(None);
    window.add_tick_callback(move |win, frame_clock| {
        if clock.t(Instant::now()) >= total {
            win.destroy();
            return gtk::glib::ControlFlow::Break;
        }
        let now = frame_clock.frame_time();
        if frame_due(last_frame.get(), now, fps) {
            last_frame.set(Some(now));
            win.child().inspect(|c| c.queue_draw());
        }
        gtk::glib::ControlFlow::Continue
    });

    let weak = window.downgrade();
    gtk::glib::timeout_add_local_once(watchdog(kind), move || {
        if let Some(w) = weak.upgrade() {
            w.destroy();
        }
        finish(id);
    });
    window.set_visible(true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn peck_peaks(repeat: u32, kind: CueKind) -> Vec<f64> {
        let v: Vec<f64> = (0..=800).map(|i| peck_at(i as f64 * 0.005, repeat, kind)).collect();
        (1..v.len() - 1).filter(|&i| v[i] >= 0.99 && v[i] >= v[i - 1] && v[i] > v[i + 1]).map(|i| i as f64 * 0.005).collect()
    }

    #[test]
    fn first_summons_never_pecks() {
        assert!((0..=800).all(|i| peck_at(i as f64 * 0.005, 0, CueKind::Summons) == 0.0));
    }

    #[test]
    fn repeat_pecks_twice_in_the_hold() {
        for repeat in [1, 2] {
            let peaks = peck_peaks(repeat, CueKind::Summons);
            assert_eq!(peaks.len(), 2, "{peaks:?}");
            assert!(peaks.iter().all(|t| (0.55..1.0).contains(t)), "{peaks:?}");
        }
    }

    #[test]
    fn the_drawn_peek_pecks_only_on_a_repeat() {
        // 0.61 s is the middle of the first jab.
        let peek = |repeat| {
            summons_frame(0.61, Corner::BottomRight, CueKind::Summons, repeat, W, H)
                .into_iter()
                .find(|f| f.mode == RavenMode::Peek)
                .expect("the peek is on screen")
        };
        assert!(peek(1).peck > 0.99, "{}", peek(1).peck);
        assert_eq!(peek(0).peck, 0.0);
    }

    #[test]
    fn waiting_peek_never_pecks() {
        assert!((0..=800).all(|i| peck_at(i as f64 * 0.005, 1, CueKind::Peek) == 0.0));
    }

    #[test]
    fn flyby_raven_never_pecks() {
        for i in 0..=800 {
            let t = i as f64 * 0.005;
            for f in summons_frame(t, Corner::BottomLeft, CueKind::Summons, 1, W, H) {
                if f.mode == RavenMode::Flyby {
                    assert_eq!(f.peck, 0.0);
                }
            }
        }
    }

    const W: f64 = 1920.0;
    const H: f64 = 1080.0;

    /// Flyby ravens the overlay draws at `t` seconds into a summons.
    fn drawn_flyby(t: f64, corner: Corner) -> Option<Frame> {
        summons_frame(t, corner, CueKind::Summons, 0, W, H).into_iter().find(|f| f.mode == RavenMode::Flyby)
    }

    #[test]
    fn flyby_path_stays_in_corner_region() {
        for corner in [Corner::BottomLeft, Corner::BottomRight] {
            let mut seen = 0;
            for i in 0..50 {
                let t = FLY_START + FLY_SECS * i as f64 / 49.0;
                let Some(f) = drawn_flyby(t, corner) else { continue };
                if !(0.0..=W).contains(&f.x) || !(0.0..=H).contains(&f.y) {
                    continue;
                }
                seen += 1;
                let side = if corner == Corner::BottomLeft { f.x } else { W - f.x };
                assert!(side <= 360.0, "{corner:?} t={t}: {side} px from the side edge");
                assert!(H - f.y <= 360.0, "{corner:?} t={t}: {} px from the bottom edge", H - f.y);
            }
            assert!(seen >= 20, "{corner:?}: only {seen} of 50 samples on screen");
        }
    }

    #[test]
    fn flyby_enters_at_the_side_and_leaves_below() {
        for corner in [Corner::BottomLeft, Corner::BottomRight] {
            let (x0, y0) = flyby_raw(0.0, corner, W, H).unwrap();
            assert!(x0 < 0.0 || x0 > W, "starts off the side edge");
            assert!(y0 < H);
            let (_, y1) = flyby_raw(FLY_SECS, corner, W, H).unwrap();
            assert!(y1 > H, "ends below the bottom edge");
            assert_eq!(flyby_raw(FLY_SECS + 0.1, corner, W, H), None);
            assert!(drawn_flyby(FLY_END + 0.1, corner).is_none());
        }
    }

    #[test]
    fn peek_is_drawn_larger_and_still_hides_below_the_edge() {
        let c = Corner::BottomLeft;
        let hidden = &summons_frame(0.0, c, CueKind::Peek, 0, W, H)[0];
        assert_eq!(hidden.scale, PEEK_SCALE);
        // Offsets are in raven units, so they grow with the raven.
        assert_eq!(hidden.y, H + HIDDEN_DROP * PEEK_SCALE);
        assert_eq!(hidden.x, PEEK_INSET * PEEK_SCALE);
        let holding = &summons_frame(1.0, c, CueKind::Peek, 0, W, H)[0];
        assert_eq!(holding.y, H + SHOWN_DROP * PEEK_SCALE);
    }

    #[test]
    fn flyby_grows_as_it_approaches() {
        for corner in [Corner::BottomLeft, Corner::BottomRight] {
            let scales: Vec<f64> = (0..40)
                .filter_map(|i| drawn_flyby(FLY_START + FLY_SECS * i as f64 / 40.0, corner))
                .map(|f| f.scale)
                .collect();
            assert_eq!(scales.len(), 40);
            assert!((scales[0] - FLY_SCALE_FAR).abs() < 1e-9);
            assert!(*scales.last().unwrap() > FLY_SCALE_NEAR - 0.2);
            assert!((flyby_scale(FLY_SECS) - FLY_SCALE_NEAR).abs() < 1e-9);
            assert!(scales.windows(2).all(|w| w[1] >= w[0]), "never shrinks");
            // Perspective: it grows faster as it gets closer.
            let late = scales[39] - scales[19];
            let mid = scales[19] - scales[0];
            assert!(late > mid);
        }
    }

    #[test]
    fn frames_follow_the_cue_kind() {
        let c = Corner::BottomRight;
        assert_eq!(summons_frame(1.0, c, CueKind::Peek, 0, W, H).len(), 1);
        assert!(summons_frame(2.3, c, CueKind::Summons, 0, W, H).is_empty(), "pause between peek and flyby");
        assert!(summons_frame(3.0, c, CueKind::Peek, 0, W, H).is_empty(), "a peek has no flyby");
        assert_eq!(summons_frame(3.0, c, CueKind::Summons, 0, W, H).len(), 1);
    }

    #[test]
    fn cue_clock_starts_at_first_frame() {
        let created = Instant::now();
        let clock = CueClock::default();
        // The first frame comes 0.5 s after creation (a slow map): the peek
        // still starts at t = 0.
        let first = created + Duration::from_millis(500);
        assert_eq!(clock.t(first), 0.0);
        assert_eq!(clock.t(first + Duration::from_millis(250)), 0.25);
        assert_eq!(clock.t(first + Duration::from_secs(1)), 1.0);
    }

    #[test]
    fn watchdog_outlasts_the_cue() {
        for k in [CueKind::Peek, CueKind::Summons] {
            assert_eq!(watchdog(k), Duration::from_secs_f64(total_secs(k) + 2.0));
        }
    }

    fn cue_pose(peck: f64, facing: i8) -> RavenPose {
        RavenPose {
            who: Actor::Huginn,
            x: 0.0,
            y: 0.0,
            facing,
            stretch: 1.0,
            head_tilt: 0.0,
            spread: 0.0,
            glow: 1.0,
            peck,
        }
    }

    fn assert_flash_on(skin: &dyn RavenSkin, want: (f64, f64)) {
        for face in [1, -1] {
            let (x, y) = flash_centre(skin, &cue_pose(1.0, face), face);
            let want = (want.0 * f64::from(face), want.1);
            let d = ((x - want.0).powi(2) + (y - want.1).powi(2)).sqrt();
            assert!(d <= 0.5, "face {face}: flash at {:?}, beak drawn at {want:?}", (x, y));
        }
    }

    #[test]
    fn flash_lands_on_the_pecking_procedural_beak() {
        use crate::draw::procedural_raven::ProceduralRaven;
        // The whole body leans 2 units toward the facing and grows by 8%.
        let (bx, by) = ProceduralRaven.metrics().beak_tip;
        let grow = 1.08;
        assert_flash_on(&ProceduralRaven, (2.0 + grow * bx, grow * by));
    }

    #[test]
    fn flash_lands_on_the_pecking_sprite_beak() {
        use crate::art::{load_art, sprite_fixture};
        use crate::draw::sprite_raven::SpriteRaven;
        let t = tempfile::tempdir().unwrap();
        sprite_fixture::write(t.path());
        let art = load_art(t.path()).0.huginn.expect("fixture raven loads");
        let pivot = art.parts.iter().find(|p| p.name == "head").unwrap().pivot;
        let beak = art.beak_tip;
        let skin = SpriteRaven::new(art);
        // The head moves (3, 1) and grows by 15% about its pivot.
        let grow = 1.15;
        let want = (pivot.0 + 3.0 + grow * (beak.0 - pivot.0), pivot.1 + 1.0 + grow * (beak.1 - pivot.1));
        assert_flash_on(&skin, want);
    }

    #[test]
    fn peek_rises_holds_and_leaves() {
        assert_eq!(peek_pose(0.0), Some((0.0, 0.0)));
        assert_eq!(peek_pose(SLIDE_IN).map(|p| p.0), Some(1.0));
        let (rise, tilt) = peek_pose(0.9).unwrap();
        assert_eq!(rise, 1.0);
        assert!(tilt > 0.1);
        assert!(peek_pose(1.7).unwrap().0 < 1.0);
        assert_eq!(peek_pose(PEEK_END), None);
        assert_eq!(total_secs(CueKind::Peek), 1.8);
        assert_eq!(total_secs(CueKind::Summons), 4.0);
    }
}
