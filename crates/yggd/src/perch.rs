//! The perch: a click-through layer-shell surface over the band above a terminal.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk4 as gtk;
use gtk::prelude::*;
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use ygg_core::config::Config;
use ygg_core::geometry::Rect;
use ygg_core::palette::{Palette, Rgb};
use ygg_core::protocol::{Actor, EventKind};
use ygg_core::session::PerchView;

use crate::draw::skin::{BranchSkin, RavenSkin};
use crate::draw::{Scene, SceneState, branch, lanes_to_surface};

/// A position the surface can ease toward: margins and size, plus where the
/// band starts inside the surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Geo {
    rect: Rect,
    band_y: i32,
}

/// Cubic ease-out, `t` clamped to 0..=1.
pub fn ease_out(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

/// Quintic ease-out, `t` clamped to 0..=1: close to Hyprland's default
/// `easeOutQuint` window animation, so the perch moves with the window.
fn ease_out_quint(t: f64) -> f64 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(5)
}

/// ToolExec's travelling pulses repaint at most this often.
const TOOL_EXEC_FPS: u32 = 30;
/// Wake this long after a computed pose change, so the change has happened.
const WAKE_MARGIN: Duration = Duration::from_millis(1);

/// Whether a frame at `now` (µs) is due when the last drawn one was at `last`,
/// for a rate capped at `fps`. A frame may come up to 2 ms early so vsync
/// jitter does not push a due frame to the next vblank; more slack would let a
/// high-refresh display exceed the cap (4 ms gave 33 fps for 30 at 165 Hz).
pub(crate) fn frame_due(last: Option<i64>, now: i64, fps: u32) -> bool {
    match last {
        None => true,
        Some(last) => now - last >= 1_000_000 / fps.max(1) as i64 - 2_000,
    }
}

/// When the next moving frame is due (µs) after one drawn at `now` for a
/// rate of `fps`: a period after the previous due time, so timer rounding does
/// not drift the rate, unless that is already past (a late frame).
pub(crate) fn next_due(prev_due: Option<i64>, now: i64, fps: u32) -> i64 {
    let fps = i64::from(fps.max(1));
    let period = (1_000_000 + fps / 2) / fps;
    match prev_due.map(|d| d + period) {
        Some(d) if d > now => d,
        _ => now + period,
    }
}

/// How long a timer armed at `now` waits for `due` (µs): rounded up to the
/// whole milliseconds glib timers count in, never early.
pub(crate) fn wait_until(due: i64, now: i64) -> Duration {
    let us = (due - now).max(0) as u64;
    Duration::from_millis(us.div_ceil(1000))
}

fn lerp(a: i32, b: i32, t: f64) -> i32 {
    (a as f64 + (b - a) as f64 * t).round() as i32
}

fn lerp_geo(a: Geo, b: Geo, t: f64) -> Geo {
    Geo {
        rect: Rect {
            x: lerp(a.rect.x, b.rect.x, t),
            y: lerp(a.rect.y, b.rect.y, t),
            w: lerp(a.rect.w, b.rect.w, t),
            h: lerp(a.rect.h, b.rect.h, t),
        },
        band_y: lerp(a.band_y, b.band_y, t),
    }
}

/// Where an ease of `ease_ms` from `from` to `to` stands after `elapsed`.
/// `ease_ms == 0` snaps.
fn eased(from: Geo, to: Geo, elapsed: Duration, ease_ms: u32) -> Geo {
    if ease_ms == 0 {
        return to;
    }
    let t = elapsed.as_secs_f64() * 1000.0 / ease_ms as f64;
    if t >= 1.0 { to } else { lerp_geo(from, to, ease_out_quint(t)) }
}

struct Anim {
    from: Geo,
    to: Geo,
    start: Instant,
}

struct Inner {
    shown: Option<Geo>,
    anim: Option<Anim>,
    ticking: bool,
    ease_ms: u32,
    monitor: Option<String>,
    // drawing state
    debug: bool,
    /// Band height (`config.pad`): headroom above, the branch at the bottom.
    pad: i32,
    lanes: Vec<(i32, i32)>,
    palette: Palette,
    view: Option<PerchView>,
    focus: String,
    // animation
    scene: Scene,
    fps_active: u32,
    fps_idle: u32,
    /// The renderer's own clock: when the state or lead last changed.
    changed_at: Instant,
    /// The frame timer, while something moves.
    pace: Option<gtk::glib::SourceId>,
    /// When the next moving frame is due (µs, monotonic clock).
    next_due: Option<i64>,
    /// The wake-up timer, while the scene is still (or a frame is not yet
    /// due) and the frame timer is off.
    sleep: Option<gtk::glib::SourceId>,
    /// The scene state of the frame before a sleep. The first frame after it
    /// first advances the scene through the sleep with this, so its clocks
    /// keep time however the view has changed meanwhile.
    slept_on: Option<SceneState>,
    last_frame: Option<i64>,
    last_pose: u64,
    /// `YGG_FRAME_STATS` set: frame() calls and repaints, logged each second.
    stats: Option<FrameStats>,
}

/// Frame-rate counters for `YGG_FRAME_STATS`: how often the animation woke
/// (`frame()` calls) against how often it repainted.
struct FrameStats {
    since: Instant,
    calls: u32,
    draws: u32,
}

impl FrameStats {
    /// Count one `frame()` call; once a second, log and reset.
    fn count(&mut self, drew: bool) {
        self.calls += 1;
        self.draws += u32::from(drew);
        let secs = self.since.elapsed().as_secs_f64();
        if secs >= 1.0 {
            eprintln!("yggd: frame stats: {:.0} frame() calls/s, {:.0} draws/s", self.calls as f64 / secs, self.draws as f64 / secs);
            *self = FrameStats { since: Instant::now(), calls: 0, draws: 0 };
        }
    }
}

/// A hand-over of attention counts as a change; the same state is not.
fn same_beat(v: &PerchView, state: EventKind, lead: Option<Actor>) -> bool {
    v.state == state && v.lead == lead
}

#[derive(Clone)]
pub struct Perch {
    window: gtk::ApplicationWindow,
    area: gtk::DrawingArea,
    inner: Rc<RefCell<Inner>>,
}

fn rgb(cr: &gtk::cairo::Context, c: Rgb, a: f64) {
    cr.set_source_rgba(c.0, c.1, c.2, a);
}

pub(crate) fn empty_input_region(w: &gtk::ApplicationWindow) {
    if let Some(s) = w.surface() {
        s.set_input_region(Some(&gtk::cairo::Region::create()));
    }
}

/// The GDK monitor whose connector is `name` (Hyprland's monitor name).
pub(crate) fn gdk_monitor(name: &str) -> Option<gtk::gdk::Monitor> {
    let monitors = gtk::gdk::Display::default()?.monitors();
    (0..monitors.n_items())
        .filter_map(|n| monitors.item(n).and_downcast::<gtk::gdk::Monitor>())
        .find(|m| m.connector().as_deref() == Some(name))
}

/// Every overlay window carries this class; one stylesheet makes them all transparent.
const OVERLAY_CSS_CLASS: &str = "yggd-overlay";

thread_local! {
    /// Whether the overlay stylesheet is on the default display yet.
    static OVERLAY_CSS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Add the transparent-background stylesheet to the display, once.
fn install_overlay_css() {
    if OVERLAY_CSS.get() {
        return;
    }
    let Some(d) = gtk::gdk::Display::default() else { return };
    let provider = gtk::CssProvider::new();
    provider.load_from_string(&format!("window.{OVERLAY_CSS_CLASS} {{ background: transparent; }}"));
    gtk::style_context_add_provider_for_display(&d, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    OVERLAY_CSS.set(true);
}

/// A click-through, transparent, keyboard-less overlay layer surface that
/// reserves no space. The caller sets anchors, size and monitor.
pub(crate) fn overlay_window(
    app: &gtk::Application,
    namespace: &str,
    css_class: &str,
    layer: Layer,
) -> gtk::ApplicationWindow {
    let window = gtk::ApplicationWindow::new(app);
    window.add_css_class(css_class);
    window.add_css_class(OVERLAY_CSS_CLASS);
    install_overlay_css();
    window.set_decorated(false);
    window.set_focusable(false);
    window.init_layer_shell();
    window.set_layer(layer);
    window.set_namespace(Some(namespace));
    window.set_keyboard_mode(KeyboardMode::None);
    window.set_exclusive_zone(-1);

    // Click-through: an empty input region, set on realize and again on
    // map in case the toolkit replaces it while configuring the surface.
    window.connect_realize(empty_input_region);
    window.connect_map(empty_input_region);
    window
}

impl Perch {
    pub fn new(app: &gtk::Application, huginn_skin: Rc<dyn RavenSkin>, muninn_skin: Rc<dyn RavenSkin>, branch_skin: Rc<dyn BranchSkin>) -> Perch {
        // Top, not Overlay: notification toasts live on Overlay and must draw
        // over the branch. The perch hides for fullscreen windows anyway.
        let window = overlay_window(app, "yggdrasil-perch", "yggd-perch", Layer::Top);
        window.set_anchor(Edge::Top, true);
        window.set_anchor(Edge::Left, true);
        window.set_default_size(1, 1);

        let area = gtk::DrawingArea::new();
        area.set_hexpand(true);
        area.set_vexpand(true);
        window.set_child(Some(&area));

        let inner = Rc::new(RefCell::new(Inner {
            shown: None,
            anim: None,
            ticking: false,
            ease_ms: Config::default().ease_ms,
            monitor: None,
            debug: false,
            pad: Config::default().pad,
            lanes: Vec::new(),
            palette: Palette::fallback_cybr(),
            view: None,
            focus: String::new(),
            scene: Scene::new(huginn_skin, muninn_skin, branch_skin),
            fps_active: Config::default().fps_active,
            fps_idle: Config::default().fps_idle,
            changed_at: Instant::now(),
            pace: None,
            next_due: None,
            sleep: None,
            slept_on: None,
            last_frame: None,
            last_pose: 0,
            stats: std::env::var_os("YGG_FRAME_STATS")
                .map(|_| FrameStats { since: Instant::now(), calls: 0, draws: 0 }),
        }));
        let st = inner.clone();
        area.set_draw_func(move |_, cr, w, h| draw(&st.borrow(), cr, w, h));
        Perch { window, area, inner }
    }

    pub fn set_config(&self, cfg: &Config, debug: bool) {
        let mut i = self.inner.borrow_mut();
        i.ease_ms = cfg.ease_ms;
        i.lanes = cfg.lanes.clone();
        i.pad = cfg.pad;
        i.fps_active = cfg.fps_active;
        i.fps_idle = cfg.fps_idle;
        i.debug = debug;
        drop(i);
        self.area.queue_draw();
    }

    /// Address of the focused window, shown in the debug text.
    pub fn set_focus_label(&self, label: &str) {
        let mut i = self.inner.borrow_mut();
        if i.focus != label {
            i.focus = label.to_owned();
            drop(i);
            self.area.queue_draw();
        }
    }

    /// Put the surface on the named output. Takes effect on the next map, so a
    /// visible surface is remapped.
    pub fn set_monitor(&self, name: &str) {
        if self.inner.borrow().monitor.as_deref() == Some(name) {
            return;
        }
        let Some(m) = gdk_monitor(name) else { return };
        self.inner.borrow_mut().monitor = Some(name.to_owned());
        let visible = self.window.is_visible();
        if visible {
            self.window.set_visible(false);
        }
        self.window.set_monitor(Some(&m));
        if visible {
            self.window.set_visible(true);
        }
    }

    /// Show the surface at `rect` (monitor-relative), easing from where it is
    /// now, or hide it for `None`.
    pub fn update(&self, rect: Option<Rect>, band_y: i32) {
        let Some(rect) = rect else {
            let mut i = self.inner.borrow_mut();
            i.shown = None;
            i.anim = None;
            i.last_frame = None;
            i.slept_on = None;
            i.next_due = None;
            let pace = i.pace.take();
            let sleep = i.sleep.take();
            drop(i);
            if let Some(p) = pace {
                p.remove();
            }
            if let Some(s) = sleep {
                s.remove();
            }
            self.window.set_visible(false);
            return;
        };
        let target = Geo { rect, band_y };
        let (snap, changed) = {
            let mut i = self.inner.borrow_mut();
            match i.shown {
                None => (true, true),
                Some(cur) => {
                    let goal = i.anim.as_ref().map(|a| a.to).unwrap_or(cur);
                    if goal == target {
                        (false, false)
                    } else {
                        i.anim = Some(Anim { from: cur, to: target, start: Instant::now() });
                        (i.ease_ms == 0, true)
                    }
                }
            }
        };
        if !changed {
            self.ensure_anim();
            return;
        }
        if snap {
            let mut i = self.inner.borrow_mut();
            i.anim = None;
            i.shown = Some(target);
            drop(i);
            self.apply(target);
            self.window.set_visible(true);
        } else {
            self.start_ticking();
        }
        // The band changed size or place: the scene must see it now.
        self.wake();
    }

    /// Keep the scene animating while the perch is visible: pacing, or
    /// asleep until its next pose change.
    fn ensure_anim(&self) {
        let i = self.inner.borrow();
        if i.pace.is_some() || i.sleep.is_some() {
            return;
        }
        drop(i);
        self.start_pacing(Duration::ZERO);
    }

    /// Something changed: end any sleep and run a frame now.
    fn wake(&self) {
        let sleep = self.inner.borrow_mut().sleep.take();
        if let Some(s) = sleep {
            s.remove();
        }
        if self.inner.borrow().pace.is_none() {
            self.start_pacing(Duration::ZERO);
        }
    }

    /// Run a frame after `delay` and carry on as it says. While anything
    /// moves, each frame arms a timer for the next at the frame rate:
    /// `fps_idle` when idle, `TOOL_EXEC_FPS` for ToolExec and `fps_active`
    /// otherwise. A timer, not the frame clock: the frame clock wakes at the
    /// display rate (165 Hz here) and most of those wakes drew nothing. Once
    /// the scene is still, `sleep_for` wakes it at the next pose change.
    fn start_pacing(&self, delay: Duration) {
        let this = self.clone();
        let id = gtk::glib::timeout_add_local_once(delay, move || {
            this.inner.borrow_mut().pace = None;
            this.carry_on(this.frame(gtk::glib::monotonic_time()));
        });
        self.inner.borrow_mut().pace = Some(id);
    }

    /// After a frame: pace on to the next while moving (`None`), else sleep.
    fn carry_on(&self, next: Option<Duration>) {
        match next {
            None => {
                let due = self.inner.borrow().next_due;
                let now = gtk::glib::monotonic_time();
                self.start_pacing(wait_until(due.unwrap_or(now), now));
            }
            Some(d) => self.sleep_for(d),
        }
    }

    /// Sleep `d`, then run a frame and pace or sleep again as it says.
    fn sleep_for(&self, d: Duration) {
        let this = self.clone();
        let id = gtk::glib::timeout_add_local_once(d + WAKE_MARGIN, move || {
            this.inner.borrow_mut().sleep = None;
            this.carry_on(this.frame(gtk::glib::monotonic_time()));
        });
        self.inner.borrow_mut().sleep = Some(id);
    }

    /// The frame rate for `view` now.
    fn pace_fps(i: &Inner, view: &PerchView) -> u32 {
        let calm = view.state == EventKind::Idle && !i.scene.is_animating();
        match view.state {
            _ if calm => i.fps_idle,
            EventKind::ToolExec => i.fps_active.min(TOOL_EXEC_FPS),
            _ => i.fps_active,
        }
    }

    /// One animation frame at `now` (µs, monotonic clock): advance the scene
    /// and repaint if its pose changed. Returns how long the scene can sleep
    /// before the next pose change (or until a frame is due, if called
    /// early), or `None` while it moves: the next frame is at `next_due`.
    fn frame(&self, now: i64) -> Option<Duration> {
        let mut i = self.inner.borrow_mut();
        let (Some(g), Some(view)) = (i.shown, i.view.clone()) else {
            // Nothing to draw yet: look again at the idle rate.
            i.last_frame = None;
            i.next_due = Some(next_due(None, now, i.fps_idle));
            if let Some(st) = i.stats.as_mut() {
                st.count(false);
            }
            return None;
        };
        let elapsed = i.last_frame.map_or(0.0, |last| (now - last).max(0) as f64 / 1e6);
        let dt = match i.slept_on.take() {
            Some(before) => {
                // Advance through the sleep as the still scene it was.
                i.scene.update(elapsed, &before);
                0.0
            }
            None => {
                let fps = Self::pace_fps(&i, &view);
                if !frame_due(i.last_frame, now, fps) {
                    if let Some(st) = i.stats.as_mut() {
                        st.count(false);
                    }
                    // Woken early (a view change): wait out the rest.
                    let period = 1_000_000 / i64::from(fps.max(1));
                    let left = i.last_frame.map_or(0, |last| last + period - 2_000 - now);
                    return Some(Duration::from_micros(left.max(0) as u64));
                }
                elapsed.min(0.1)
            }
        };
        i.last_frame = Some(now);
        let state = SceneState {
            focused_on_attention: view.state == EventKind::Attention,
            t: i.changed_at.elapsed().as_secs_f64(),
            band: Rect { x: 0, y: g.band_y, w: g.rect.w, h: i.pad },
            lanes: lanes_to_surface(&i.lanes, g.rect.x),
            view,
            perch: Rc::from([]),
        };
        i.scene.update(dt, &state);
        // Repaint only when the drawn pose really changed.
        let pose = i.scene.pose_key();
        let dirty = pose != i.last_pose;
        i.last_pose = pose;
        if let Some(st) = i.stats.as_mut() {
            st.count(dirty);
        }
        // Sleep only while still and not easing to a new place.
        let next = if i.anim.is_some() { None } else { i.scene.next_change() };
        if next.is_some() {
            i.slept_on = Some(state);
        } else {
            let fps = Self::pace_fps(&i, &state.view);
            i.next_due = Some(next_due(i.next_due, now, fps));
        }
        drop(i);
        if dirty {
            self.area.queue_draw();
        }
        next.map(|s| Duration::from_secs_f64(s.min(3600.0)))
    }

    fn apply(&self, g: Geo) {
        self.window.set_margin(Edge::Left, g.rect.x);
        self.window.set_margin(Edge::Top, g.rect.y);
        self.window.set_default_size(g.rect.w.max(1), g.rect.h.max(1));
        self.inner.borrow_mut().shown = Some(g);
        self.area.queue_draw();
        empty_input_region(&self.window);
    }

    fn start_ticking(&self) {
        if std::mem::replace(&mut self.inner.borrow_mut().ticking, true) {
            return;
        }
        let this = self.clone();
        self.window.add_tick_callback(move |_, _| {
            let step = {
                let i = this.inner.borrow();
                i.anim.as_ref().map(|a| (eased(a.from, a.to, a.start.elapsed(), i.ease_ms), a.to))
            };
            match step {
                Some((g, to)) => {
                    this.apply(g);
                    if g == to {
                        let mut i = this.inner.borrow_mut();
                        i.anim = None;
                        i.ticking = false;
                        return gtk::glib::ControlFlow::Break;
                    }
                    gtk::glib::ControlFlow::Continue
                }
                None => {
                    this.inner.borrow_mut().ticking = false;
                    gtk::glib::ControlFlow::Break
                }
            }
        });
    }

    pub fn set_view(&self, view: PerchView, palette: &Palette) {
        let mut i = self.inner.borrow_mut();
        let beat_changed = !i.view.as_ref().is_some_and(|v| same_beat(v, view.state, view.lead));
        let redraw = beat_changed || i.palette != *palette;
        if beat_changed {
            i.changed_at = Instant::now();
        }
        // Always keep the newest view; only a real change repaints.
        i.view = Some(view);
        i.palette = palette.clone();
        let visible = i.shown.is_some();
        drop(i);
        if redraw {
            self.area.queue_draw();
        }
        if beat_changed && visible {
            self.wake();
        }
    }
}

fn draw(i: &Inner, cr: &gtk::cairo::Context, w: i32, h: i32) {
    let Some(g) = i.shown else { return };
    let p = &i.palette;
    let band_y = g.band_y.clamp(0, h);
    cr.save().ok();
    cr.translate(0.0, band_y as f64);
    i.scene.draw(cr, p);
    cr.restore().ok();
    if !i.debug {
        return;
    }
    let top = band_y as f64 + branch::top(i.pad as f64);
    // Flight lanes: the bar gaps above the band the ravens may fly up through.
    // None configured means no flight into the bar, so nothing is drawn.
    rgb(cr, p.huginn_active, 0.18);
    for (a, b) in lanes_to_surface(&i.lanes, g.rect.x) {
        cr.rectangle(a as f64, 0.0, (b - a).max(0) as f64, band_y as f64);
        let _ = cr.fill();
    }
    // Band outline, 1 px.
    rgb(cr, p.vein_active, 1.0);
    cr.set_line_width(1.0);
    cr.rectangle(0.5, band_y as f64 + 0.5, (w - 1) as f64, (h - band_y - 1).max(0) as f64);
    let _ = cr.stroke();
    // Branch line.
    cr.move_to(0.0, top + 0.5);
    cr.line_to(w as f64, top + 0.5);
    let _ = cr.stroke();
    // State text.
    let text = match &i.view {
        Some(v) => format!("{:?}  lead={:?}  focus={}", v.state, v.lead, i.focus),
        None => format!("(no view)  focus={}", i.focus),
    };
    cr.select_font_face("monospace", gtk::cairo::FontSlant::Normal, gtk::cairo::FontWeight::Bold);
    cr.set_font_size(13.0);
    rgb(cr, p.sweep, 1.0);
    cr.move_to(8.0, (band_y + 18) as f64);
    let _ = cr.show_text(&text);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(x: i32, w: i32, band_y: i32) -> Geo {
        Geo { rect: Rect { x, y: 0, w, h: 131 }, band_y }
    }

    #[test]
    fn ease_out_endpoints_and_monotone() {
        assert_eq!(ease_out(0.0), 0.0);
        assert_eq!(ease_out(1.0), 1.0);
        assert_eq!(ease_out(-3.0), 0.0);
        assert_eq!(ease_out(9.0), 1.0);
        let mut prev = 0.0;
        for n in 1..=20 {
            let v = ease_out(n as f64 / 20.0);
            assert!(v > prev);
            prev = v;
        }
        // ease-out is fast at the start
        assert!(ease_out(0.5) > 0.5);
    }

    #[test]
    fn perch_ease_is_quint_and_leads_the_cubic() {
        assert_eq!(ease_out_quint(0.0), 0.0);
        assert_eq!(ease_out_quint(1.0), 1.0);
        assert_eq!(ease_out_quint(-1.0), 0.0);
        assert_eq!(ease_out_quint(2.0), 1.0);
        assert!((ease_out_quint(0.5) - 0.96875).abs() < 1e-12);
        for n in 1..20 {
            let t = n as f64 / 20.0;
            assert!(ease_out_quint(t) > ease_out(t));
        }
    }

    #[test]
    fn eased_moves_toward_target() {
        let a = g(0, 900, 35);
        let b = g(1000, 800, 35);
        let ms = |n| Duration::from_millis(n);
        assert_eq!(eased(a, b, ms(0), 150), a);
        let mid = eased(a, b, ms(75), 150);
        assert!(mid.rect.x > 500 && mid.rect.x < 1000);
        assert!(mid.rect.w < 900 && mid.rect.w > 800);
        assert_eq!(eased(a, b, ms(150), 150), b);
        assert_eq!(eased(a, b, ms(900), 150), b);
    }

    /// Frames `frame_due` lets through in one second of vsyncs at `hz`.
    fn frames_in_a_second(hz: f64, fps: u32) -> u32 {
        let mut last = None;
        let mut n = 0;
        for k in 0..(hz as i64) {
            let now = (k as f64 * 1e6 / hz) as i64;
            if frame_due(last, now, fps) {
                last = Some(now);
                n += 1;
            }
        }
        n
    }

    #[test]
    fn frame_due_caps_the_rate() {
        assert!(frame_due(None, 0, 60), "the first frame is always due");
        // Never more than the cap, never far below it.
        for (hz, fps, lo) in [(165.0, 60, 50), (165.0, 30, 25), (144.0, 60, 45), (144.0, 30, 25), (120.0, 60, 60)] {
            let n = frames_in_a_second(hz, fps);
            assert!((lo..=fps).contains(&n), "{hz} Hz at {fps} fps: {n} frames");
        }
        assert_eq!(frames_in_a_second(60.0, 60), 60);
        // 60 Hz vsync with 1 ms of jitter must not drop frames.
        let mut last = None;
        let mut n = 0;
        for k in 0..60i64 {
            let now = k * 16_667 + if k % 2 == 0 { 1_000 } else { 0 };
            if frame_due(last, now, 60) {
                last = Some(now);
                n += 1;
            }
        }
        assert_eq!(n, 60);
    }

    /// Frames drawn in one second when each moving frame arms a timer for
    /// the next (`next_due`, `wait_until`) and the timer fires `late_us` late;
    /// every wake must pass `frame_due`, so none is wasted.
    fn timer_paced_frames(fps: u32, late_us: i64) -> u32 {
        let (mut now, mut due, mut last, mut n) = (0i64, None, None, 0);
        while now < 1_000_000 {
            assert!(frame_due(last, now, fps), "{fps} fps: woke at {now} before the frame was due");
            last = Some(now);
            n += 1;
            let d = next_due(due, now, fps);
            due = Some(d);
            let wait = wait_until(d, now);
            assert_eq!(wait.subsec_micros() % 1000, 0, "glib timers are whole milliseconds");
            now += wait.as_micros() as i64 + late_us;
        }
        n
    }

    #[test]
    fn timer_pacing_keeps_the_rate() {
        for fps in [30, 60, 24, 144] {
            for late in [0, 150, 900] {
                let n = timer_paced_frames(fps, late);
                assert!((fps - 1..=fps).contains(&n), "{fps} fps, {late} us late: {n} frames");
            }
        }
    }

    #[test]
    fn a_late_frame_restarts_the_timeline() {
        // Due at 16 667 but drawn at 50 000: the next is a period from now, not
        // a burst to catch up.
        assert_eq!(next_due(Some(16_667), 50_000, 60), 66_667);
        assert_eq!(next_due(None, 1_000, 60), 17_667);
        assert_eq!(next_due(Some(16_667), 17_000, 60), 33_334);
        // Waits round up to whole milliseconds; a due time already past is now.
        assert_eq!(wait_until(17_667, 1_000), Duration::from_millis(17));
        assert_eq!(wait_until(17_001, 1_000), Duration::from_millis(17));
        assert_eq!(wait_until(500, 1_000), Duration::ZERO);
    }

    #[test]
    fn zero_ease_snaps() {
        let a = g(0, 900, 35);
        let b = g(1000, 800, 40);
        assert_eq!(eased(a, b, Duration::ZERO, 0), b);
    }
}
