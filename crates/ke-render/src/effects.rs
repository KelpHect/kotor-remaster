//! The moving effects: particles, bolts, trails, cloth, grass and textures that change.
//!
//! Every effect is worked out in two parts. A *step* decides: what is born, where it moves, what dies. It takes the places
//! and numbers of one step of the game and gives the same result for the same steps and seeds, whatever the camera sees
//! and however many threads take part. *Drawing* turns the result into corners of triangles for one view, at any moment
//! between two steps. Nothing here writes to the game.
//!
//! The original works its effects out once for every picture, by the time since the last one, and much of what it shows
//! depends on that time: an emitter for 50 particles a second makes 30 at 60 pictures a second and 48 at 144. The steps
//! here are those of the game, so every display shows what the original shows at 60 pictures a second.

mod bent;
mod blade;
mod bolt;
mod carrier;
mod emitter;
mod flares;
mod flights;
mod grass;
mod list;
#[cfg(test)]
mod made_up;
mod moving;
mod obstacle;
mod place;
mod quad;
mod quads;
mod random;
mod sights;
mod source;
mod surfaces;
mod view;
mod weather;
mod wind;
mod world;

pub use blade::Blade;
pub use emitter::{
    Emitter, EmitterInput, EmitterShow, EmitterValues, Lightning, Particle, ParticleState, Phases, Piece,
};
pub use flares::Flares;
pub use list::{Mixing, QuadList, QuadRun, QuadStyle};
pub use place::Placement;
pub use quad::{Corner, Quad};
pub use source::{Source, SourceInput, SourceShow, draw_sources};
pub use surfaces::{Hit, Surfaces};
pub use view::View;
pub use wind::{Gust, Wind};

pub(crate) use bent::Bent;
pub(crate) use grass::{Grass, GrassPass, GrassShow};
pub(crate) use moving::MovingPicture;
pub(crate) use obstacle::Obstacle;
pub(crate) use quads::Quads;
pub(crate) use world::Effects;

use ke_frame::Camera;
use ke_graph::{Contents, Pass, TextureId};
use ke_math::{Vec3, Vec4};

/// How many steps go by in a second.
pub const STEPS_PER_SECOND: u16 = ke_anim::STEPS_PER_SECOND;

/// The length of a step in seconds.
pub(crate) const STEP: f32 = 1.0 / STEPS_PER_SECOND as f32;

/// The most steps that go by in a frame. After a longer pause the original goes on as if only a tenth of a second had
/// passed (K1 0x004509b0).
pub(crate) const MOST_STEPS: u64 = 6;

/// What is around the effects during a step.
#[derive(Clone, Copy, Debug)]
pub struct Surroundings<'a> {
    /// Where the camera is.
    pub eye: Vec3,
    /// The sides of the space that the camera sees, each with a normal of length 1 that points inside. Without any it sees
    /// everything.
    pub sight: &'a [Vec4],
    /// The wind.
    pub wind: &'a Wind,
    /// What particles bounce off and what hides a light.
    pub surfaces: &'a Surfaces,
}

impl Surroundings<'_> {
    /// Whether the camera sees something of a sphere.
    pub(crate) fn sees(&self, middle: Vec3, radius: f32) -> bool {
        self.sight.iter().all(|side| side.dot(middle.extend(1.0)) >= -radius)
    }
}

/// What a look lets effects be drawn onto, and how their shaders see it.
#[derive(Clone, Copy)]
pub(crate) struct Onto<'a, 'f> {
    /// Its colour targets, the picture first.
    pub(crate) targets: &'a [TextureId<'f>],
    pub(crate) depth: TextureId<'f>,
    pub(crate) camera: Camera,
    /// Gives a pass what its shaders find in `b2`: who looks, and what else the look needs there.
    pub(crate) see: &'a dyn Fn(&mut Pass<'_, 'f>),
}

impl<'f> Onto<'_, 'f> {
    /// Lets a pass draw over what is there.
    fn begin(&self, pass: &mut Pass<'_, 'f>) {
        (self.see)(pass);
        self.targets.iter().for_each(|target| pass.color(*target, Contents::Keep));
    }
}
