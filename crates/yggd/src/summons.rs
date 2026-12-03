//! The summons overlay: a full-monitor, click-through layer surface that plays
//! a raven peek from a bottom corner and, for a summons, a flyby after it.

use std::cell::Cell;
use std::f64::consts::PI;
use std::time::Instant;

use gtk4 as gtk;
use gtk::prelude::*;
use gtk4_layer_shell::{Edge, LayerShell};
use ygg_core::geometry::Corner;
use ygg_core::hypr::Monitor;
use ygg_core::palette::Palette;
use ygg_core::protocol::Actor;
use ygg_core::session::CueKind;

use crate::draw::raven::{Raven, RavenMode};
use crate::perch::{ease_out, gdk_monitor, overlay_window};

/// Ravens are drawn at twice the perch scale.
const SCALE: f64 = 2.0;
const SLIDE_IN: f64 = 0.3;
const HOLD_END: f64 = 1.5;
const PEEK_END: f64 = 1.8;
const FLY_START: f64 = 2.8;
const FLY_SECS: f64 = 1.2;
const FLY_END: f64 = FLY_START + FLY_SECS;
/// How far the raven's feet sit below the bottom edge: fully hidden, and
/// holding with just the head up.
const HIDDEN_DROP: f64 = 70.0;
const SHOWN_DROP: f64 = 30.0;
/// Head tilt at its widest, radians.
const TILT: f64 = 0.14;
/// Distance of the raven's feet from the side edge while peeking.
const PEEK_INSET: f64 = 70.0;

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

/// Total running time of a cue.
fn total_secs(kind: CueKind) -> f64 {
    match kind {
        CueKind::Peek => PEEK_END,
        CueKind::Summons => FLY_END,
    }
}

/// Which way a raven faces to look into the screen from `corner`.
fn facing(corner: Corner) -> i8 {
    match corner {
        Corner::BottomLeft => 1,
        Corner::BottomRight => -1,
    }
}

/// One raven to draw: mode, feet position, facing and head tilt.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Frame {
    mode: RavenMode,
    x: f64,
    y: f64,
    face: i8,
    tilt: f64,
}

/// Every raven to draw `t` seconds into a cue on a `w` x `h` monitor. The
/// overlay draws exactly this.
fn summons_frame(t: f64, corner: Corner, kind: CueKind, w: f64, h: f64) -> Vec<Frame> {
    let mut out = Vec::new();
    if let Some((rise, tilt)) = peek_pose(t) {
        let x = match corner {
            Corner::BottomLeft => PEEK_INSET,
            Corner::BottomRight => w - PEEK_INSET,
        };
        let y = h + HIDDEN_DROP + (SHOWN_DROP - HIDDEN_DROP) * rise;
        out.push(Frame { mode: RavenMode::Peek, x, y, face: facing(corner), tilt });
    }
    if kind == CueKind::Summons && t >= FLY_START {
        if let Some((x, y)) = flyby_raw(t - FLY_START, corner, w, h) {
            out.push(Frame { mode: RavenMode::Flyby, x, y, face: facing(corner), tilt: 0.0 });
        }
    }
    out
}

fn paint(cr: &gtk::cairo::Context, pal: &Palette, kind: CueKind, corner: Corner, t: f64, w: f64, h: f64) {
    cr.save().ok();
    cr.set_operator(gtk::cairo::Operator::Clear);
    let _ = cr.paint();
    cr.restore().ok();

    let mut raven = Raven::new(Actor::Huginn);
    for f in summons_frame(t, corner, kind, w, h) {
        raven.pose_for_cue(f.mode, 0.0, 0.0, f.face, t);
        cr.save().ok();
        cr.translate(f.x, f.y);
        cr.rotate(f.tilt * f.face as f64);
        cr.scale(SCALE, SCALE);
        raven.draw_at(cr, pal, 1.0);
        cr.restore().ok();
    }
}

thread_local! {
    static PLAYING: Cell<bool> = const { Cell::new(false) };
}

/// Play a cue on `monitor`. A cue that arrives while another is playing is
/// dropped, not queued.
pub fn play(app: &gtk::Application, monitor: &Monitor, corner: Corner, kind: CueKind, palette: &Palette) {
    if PLAYING.get() {
        return;
    }
    let Some(gdk_mon) = gdk_monitor(&monitor.name) else {
        eprintln!("yggd: summons: no output named {}", monitor.name);
        return;
    };
    PLAYING.set(true);

    let window = overlay_window(app, "yggdrasil-summons", "yggd-summons");
    for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
        window.set_anchor(e, true);
    }
    window.set_monitor(Some(&gdk_mon));
    window.connect_destroy(|_| PLAYING.set(false));

    let start = Instant::now();
    let pal = palette.clone();
    let area = gtk::DrawingArea::new();
    area.set_draw_func(move |_, cr, w, h| {
        paint(cr, &pal, kind, corner, start.elapsed().as_secs_f64(), w as f64, h as f64);
    });
    window.set_child(Some(&area));

    let total = total_secs(kind);
    window.add_tick_callback(move |win, _| {
        if start.elapsed().as_secs_f64() >= total {
            win.destroy();
            return gtk::glib::ControlFlow::Break;
        }
        win.child().inspect(|c| c.queue_draw());
        gtk::glib::ControlFlow::Continue
    });
    window.set_visible(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: f64 = 1920.0;
    const H: f64 = 1080.0;

    /// Flyby ravens the overlay draws at `t` seconds into a summons.
    fn drawn_flyby(t: f64, corner: Corner) -> Option<Frame> {
        summons_frame(t, corner, CueKind::Summons, W, H).into_iter().find(|f| f.mode == RavenMode::Flyby)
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
    fn frames_follow_the_cue_kind() {
        let c = Corner::BottomRight;
        assert_eq!(summons_frame(1.0, c, CueKind::Peek, W, H).len(), 1);
        assert!(summons_frame(2.3, c, CueKind::Summons, W, H).is_empty(), "pause between peek and flyby");
        assert!(summons_frame(3.0, c, CueKind::Peek, W, H).is_empty(), "a peek has no flyby");
        assert_eq!(summons_frame(3.0, c, CueKind::Summons, W, H).len(), 1);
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
