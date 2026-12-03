//! Procedural actors: the branch and the two ravens.

pub mod branch;
pub mod raven;
pub mod shapes;

use gtk4::cairo::Context;
use ygg_core::geometry::Rect;
use ygg_core::palette::Palette;
use ygg_core::protocol::Actor;
use ygg_core::session::PerchView;

use branch::Branch;
use raven::Raven;

/// What an actor sees each frame. `band` is in surface coordinates; actors
/// draw in band coordinates (origin at the band's top-left).
pub struct SceneState {
    pub view: PerchView,
    pub band: Rect,
    pub lanes: Vec<(i32, i32)>,
    /// Seconds since the renderer last saw the state or lead change.
    pub t: f64,
    pub focused_on_attention: bool,
}

/// One drawable, animated thing. Final art can replace the procedural actors
/// by implementing this.
pub trait SceneActor {
    fn update(&mut self, dt: f64, scene: &SceneState);
    fn draw(&self, cr: &Context, pal: &Palette);
    fn is_animating(&self) -> bool;
}

pub struct Scene {
    branch: Branch,
    ravens: [Raven; 2],
}

impl Scene {
    pub fn new() -> Scene {
        Scene { branch: Branch::new(), ravens: [Raven::new(Actor::Huginn), Raven::new(Actor::Muninn)] }
    }

    pub fn update(&mut self, dt: f64, s: &SceneState) {
        self.branch.update(dt, s);
        for r in &mut self.ravens {
            r.update(dt, s);
        }
    }

    /// Draw into band coordinates: the caller has translated to the band origin.
    pub fn draw(&self, cr: &Context, pal: &Palette) {
        self.branch.draw(cr, pal);
        for r in &self.ravens {
            r.draw(cr, pal);
        }
    }

    pub fn is_animating(&self) -> bool {
        self.branch.is_animating() || self.ravens.iter().any(|r| r.is_animating())
    }
}
