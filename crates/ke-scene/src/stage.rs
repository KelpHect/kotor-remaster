use ke_formats::ResRef;
use ke_math::{Affine3, Quat, Vec3};
use ke_reflect::hash_bytes;

use crate::{AreaScene, Beam, Covered, PlacedLamp, PlacedThing};

/// What stands and shines in an area at an hour of the day.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stage {
    /// Single things, in the order of their names.
    pub things: Vec<StageThing>,
    /// Lamps, also those that are off now.
    pub lamps: Vec<Lamp>,
    /// What isn't seen of the original.
    pub covers: Vec<StageCover>,
}

/// A thing of ours in the world.
#[derive(Clone, Debug, PartialEq)]
pub struct StageThing {
    /// Its entry.
    pub name: Box<str>,
    /// The model, by its name in `content/models`.
    pub model: Box<str>,
    /// Takes it from the space of the model to the area.
    pub place: Affine3,
    /// Another number gives it slightly other colours.
    pub seed: u32,
    /// How much its glowing parts shine: that of its lamp, or 1 when it has none.
    pub glow: f32,
}

/// Light of ours from one place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lamp {
    /// Names it as long as its entry has the same name.
    pub id: u64,
    /// Where it is.
    pub position: Vec3,
    /// What a white matte wall gives back that faces it from near by, as linear light: 0 while it is off.
    pub light: Vec3,
    /// Its light ends here, in metres.
    pub reach: f32,
    /// How large the part is that shines, in metres.
    pub radius: f32,
    /// Whether things throw shadows in its light.
    pub throws_shadows: bool,
    /// Set when it shines only one way.
    pub beam: Option<LampBeam>,
}

/// The way in which a lamp shines.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LampBeam {
    /// Where to, of length 1.
    pub direction: Vec3,
    /// How far from its middle it is as bright as there, in radians.
    pub inner: f32,
    /// How far from its middle it ends, in radians.
    pub outer: f32,
}

/// Something of the original that isn't seen.
#[derive(Clone, Debug, PartialEq)]
pub struct StageCover {
    /// Its entry.
    pub name: Box<str>,
    /// What isn't seen.
    pub hidden: Covered,
    /// The model of ours at its origin.
    pub model: Option<Box<str>>,
}

impl Stage {
    /// What a file wants at an hour of the day, from 0 to 24.
    pub fn of(scene: &AreaScene, hour: f32) -> Self {
        let things = scene.things.iter().map(|(name, thing)| StageThing {
            name: name.as_str().into(),
            model: thing.model.as_str().into(),
            place: thing.place(),
            seed: thing.seed,
            glow: scene.glow_of(name, hour),
        });
        let lamps = scene.lamps.iter().map(|(name, lamp)| {
            let place = lamp.fixture.as_ref().and_then(|fixture| scene.things.get(fixture)).map(PlacedThing::place);
            lamp.stand(name, place.unwrap_or(Affine3::IDENTITY), hour)
        });
        let covers = scene.covers.iter().flat_map(|(name, cover)| {
            cover.hidden.iter().map(|hidden| StageCover {
                name: name.as_str().into(),
                hidden: hidden.clone(),
                model: cover.model.as_deref().map(Into::into),
            })
        });
        Self { things: things.collect(), lamps: lamps.collect(), covers: covers.collect() }
    }

    /// Whether a room isn't seen at all.
    pub fn hides_room(&self, room: ResRef) -> bool {
        self.covers.iter().any(|cover| cover.hidden == Covered::Room(room))
    }
}

impl AreaScene {
    /// How much the glowing parts of a thing shine: as much as the brightest of its lamps.
    fn glow_of(&self, thing: &str, hour: f32) -> f32 {
        let own = self.lamps.values().filter(|lamp| lamp.fixture.as_deref() == Some(thing));
        own.map(|lamp| lamp.share(hour)).reduce(f32::max).unwrap_or(1.0)
    }
}

impl PlacedThing {
    /// Takes it from the space of the model to the area.
    pub fn place(&self) -> Affine3 {
        let turn = turn(self.heading, self.pitch, self.roll);
        Affine3::from_scale_rotation_translation(Vec3::splat(self.size), turn, self.position)
    }
}

/// A model looks to Y. It leans first, then its front is lifted, then it turns.
fn turn(heading: f32, pitch: f32, roll: f32) -> Quat {
    let about = |axis, degrees: f32| Quat::from_axis_angle(axis, degrees.to_radians());
    about(Vec3::Z, heading) * about(Vec3::X, pitch) * about(Vec3::Y, roll)
}

impl PlacedLamp {
    /// How much of its light it gives at an hour.
    fn share(&self, hour: f32) -> f32 {
        self.hours.map_or(1.0, |hours| hours.share(hour))
    }

    fn stand(&self, name: &str, fixture: Affine3, hour: f32) -> Lamp {
        let beam = |beam: Beam| LampBeam {
            direction: (fixture.matrix3 * (turn(beam.heading, beam.pitch, 0.0) * Vec3::Y)).normalize(),
            inner: beam.inner.to_radians(),
            outer: beam.outer.to_radians(),
        };
        Lamp {
            id: hash_bytes(name.as_bytes()),
            position: fixture.transform_point3(self.position),
            light: self.color * (self.strength * self.share(hour)),
            reach: self.reach,
            radius: self.radius,
            throws_shadows: self.shadows,
            beam: self.beam.map(beam),
        }
    }
}
