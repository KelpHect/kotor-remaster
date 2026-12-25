use std::ops::BitOr;

use ke_math::Vec3;
use ke_reflect::Reflect;

use crate::ResRef;

/// A light. Its colour, radius and strength are among the node's [rest values](super::Model::rest_tracks).
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Light {
    /// When there are too many lights, those with a low number are kept.
    pub priority: u32,
    /// Whether it brightens everything in reach evenly, whatever way a surface faces.
    pub ambient_only: bool,
    /// Whether it lights things that move: 0 not, 1 those and the room, 2 only those.
    pub dynamic: u32,
    /// Whether things that move are lit by it.
    pub affect_dynamic: bool,
    /// Whether things in it cast shadows.
    pub shadow: bool,
    /// Whether it fades in and out instead of switching.
    pub fading: bool,
    /// How far away its lens flares can be seen.
    pub flare_radius: f32,
    /// The lens flares.
    pub flares: Vec<Flare>,
}

/// One picture of a lens flare.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Flare {
    /// The texture.
    pub texture: Option<ResRef>,
    /// The size.
    pub size: f32,
    /// The place on the line from the light through the middle of the screen.
    pub position: f32,
    /// What is added to the light's colour.
    pub color_shift: Vec3,
}

/// A source of particles. Its numbers are among the node's [rest values](super::Model::rest_tracks).
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Emitter {
    /// When particles appear.
    pub update: EmitterUpdate,
    /// How a particle is drawn.
    pub shape: ParticleShape,
    /// How particles mix with what is behind them.
    pub blend: Blend,
    /// The texture.
    pub texture: Option<ResRef>,
    /// The model that is thrown instead of a picture.
    pub chunk: Option<ResRef>,
    /// The texture that hides particles behind a surface.
    pub depth_texture: Option<ResRef>,
    /// How many pictures the texture has across and down.
    pub grid: [u32; 2],
    /// Switches.
    pub flags: EmitterFlags,
    /// Whether particles appear along the way of a moving emitter instead of over time.
    pub spawn_along_path: bool,
    /// Whether both sides of a particle are drawn.
    pub two_sided: bool,
    /// Whether a single particle appears again when it dies.
    pub looping: bool,
    /// Whether one picture of the texture blends into the next.
    pub frame_blending: bool,
    /// Emitters with a higher number are drawn later.
    pub render_order: u16,
    /// The angle in radians that the upper edge of a new particle keeps from standing across the view (K1 0x0048de60).
    pub dead_space: f32,
    /// How far an explosion pushes at grass and cloth.
    pub blast_radius: f32,
    /// How long it pushes.
    pub blast_length: f32,
    /// How many branches a lightning bolt has.
    pub branch_count: u32,
    /// How smooth a linked chain is.
    pub control_point_smoothing: u32,
}

/// When an emitter makes particles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub enum EmitterUpdate {
    /// All the time.
    Fountain,
    /// One, which stays.
    Single,
    /// Many at once, when a clip says so.
    Explosion,
    /// A bolt to the reference node below the emitter.
    Lightning,
}

/// How a particle is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub enum ParticleShape {
    /// It faces the camera.
    Normal,
    /// The particles form a band.
    Linked,
    /// It stands on the emitter's Z axis.
    BillboardToLocalZ,
    /// It lies on the ground.
    BillboardToWorldZ,
    /// It stands upright and turns to the camera.
    AlignedToWorldZ,
    /// It points where it flies.
    AlignedToParticleDirection,
    /// It is stretched along its way.
    MotionBlur,
}

/// How a picture mixes with what is behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
pub enum Blend {
    /// It covers, as much as its alpha says.
    Normal,
    /// It covers fully or not at all.
    PunchThrough,
    /// It adds its light.
    Lighten,
}

/// The switches of an [`Emitter`] (K1 0x0048d780 to 0x0048d850).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
pub struct EmitterFlags(pub u32);

impl EmitterFlags {
    /// Particles fly to the reference node below the emitter.
    pub const POINT_TO_POINT: Self = Self(0x1);
    /// They follow a curve there instead of being pulled (K1 0x00494d40).
    pub const POINT_TO_POINT_CURVE: Self = Self(0x2);
    /// Wind moves them.
    pub const AFFECTED_BY_WIND: Self = Self(0x4);
    /// The light around them was meant to colour them, but neither game looks at this switch.
    pub const TINTED: Self = Self(0x8);
    /// They bounce off the ground.
    pub const BOUNCE: Self = Self(0x10);
    /// Each starts with a random picture of the texture.
    pub const RANDOM: Self = Self(0x20);
    /// They move with the emitter.
    pub const INHERIT: Self = Self(0x40);
    /// They start with the emitter's speed.
    pub const INHERIT_VELOCITY: Self = Self(0x80);
    /// They move with the emitter, and turn with it.
    pub const INHERIT_LOCAL: Self = Self(0x100);
    /// They leave a mark on the ground.
    pub const SPLAT: Self = Self(0x200);
    /// They move with the part of the model the emitter hangs on.
    pub const INHERIT_PART: Self = Self(0x400);
    /// They were meant to use the depth texture, but neither game looks at this switch.
    pub const DEPTH_TEXTURE: Self = Self(0x800);
    /// The pictures of the texture follow in random order.
    pub const RANDOM_ORDER: Self = Self(0x1000);

    /// Whether all switches of `other` are on.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for EmitterFlags {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}
