//! How creatures get from one place to another: floors and walls, path finding and walks.
//!
//! A [`Walk`] is a task. In the turn of the creature the planner looks for a way, and at the start of every round all who
//! are on the way go one stride. `docs/recon/73_PATHFINDING.md` says how the original does it and where the numbers come
//! from.

mod actions;
mod detour;
mod faces;
mod grid;
mod ground;
mod plan;
mod points;
mod shape;
mod smooth;
mod steer;
mod sweep;
mod terrain;
mod walk;

use ke_formats::objects::Utc;
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::SpeedFactor;

use crate::content::Content;
use crate::object::Object;
use crate::world::World;
use detour::Turn;
use plan::{Request, plan};
use terrain::{Terrain, Walker, Way};
use walk::Route;

pub(crate) use actions::register;
pub use ground::{Floor, Ground, Surfaces};
pub(crate) use shape::Shapes;
pub use steer::Control;
pub(crate) use steer::steer;
pub use terrain::Line;
pub use walk::{Gait, Search, Walk};
pub(crate) use walk::{advance, work};

/// What a creature remembers of how it moves.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MovementState")]
pub struct State {
    /// The row of `creaturespeed.2da` with its speeds.
    pub speed: i32,
    /// How much faster or slower effects make it.
    pub factor: SpeedFactor,
    /// Whether it looks for its way as if nobody else were there. Some templates of K2 say so.
    pub is_alone: bool,
    /// The object that its last walk led to.
    pub target: ObjectId,
    /// Whom it ran into last, and where that one stood.
    bumped: Option<(ObjectId, Vec3)>,
    /// How it tries first to get around the next one.
    turn: Turn,
    /// The share of its speed that it had in its last stride.
    pace: f32,
    /// The way it is on.
    route: Option<Route>,
}

impl State {
    /// What a template says.
    pub(crate) fn read(from: &Utc, content: &Content) -> Self {
        let speed = content.bodies().speed_row(from.walk_rate, from.appearance.into());
        Self { speed, is_alone: from.k2.ignores_creatures, ..Self::default() }
    }
}

/// Why there is no way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Obstacle {
    /// This door, thing or creature stands in it.
    Object(ObjectId),
    /// None leads there.
    NoWay,
}

impl Default for State {
    fn default() -> Self {
        Self {
            speed: 0,
            factor: SpeedFactor::default(),
            is_alone: false,
            target: ObjectId::INVALID,
            bumped: None,
            turn: Turn::default(),
            pace: 1.0,
            route: None,
        }
    }
}

impl State {
    /// Whom it ran into last.
    pub fn bumped_into(&self) -> ObjectId {
        self.bumped.map_or(ObjectId::INVALID, |(creature, _)| creature)
    }
}

/// The way that a creature takes from one place to another: its points, the goal last. Closed doors on the way are
/// obstacles here, although a walk only notices them when it comes to them.
///
/// # Errors
///
/// Fails when there is no way for the creature, with what stands in it as far as that is known.
pub fn way(world: &World, content: &Content, creature: ObjectId, from: Vec3, to: Vec3) -> Result<Vec<Vec3>, Obstacle> {
    let walker = Walker::new(world, content, creature, ObjectId::INVALID).ok_or(Obstacle::NoWay)?;
    let terrain = Terrain::new(world, content);
    let radius = walker.body.radius;
    let request = Request { start: from, goal: to, range: 0.0, is_to_goal: false, search: Search::AroundOrStay };
    let Some(plan) = plan(&terrain, content.paths(), &walker, &request) else {
        return Err(match terrain.way(&walker, from.truncate(), to.truncate(), radius) {
            Way::Thing(id) | Way::Creature(id) => Obstacle::Object(id),
            _ => Obstacle::NoWay,
        });
    };
    for leg in plan.points.windows(2) {
        if let Way::Thing(id) = terrain.way(&walker, leg[0], leg[1], radius) {
            return Err(Obstacle::Object(id));
        }
    }
    Ok(plan.points.into_iter().skip(1).map(|point| terrain.on_floor(point)).collect())
}

/// A place near another where a creature can stand: that place itself, or the first good one in squares around it that grow
/// up to `reach` metres (K1 0x004be860).
pub fn safe_place(
    world: &World,
    content: &Content,
    creature: ObjectId,
    near: Vec3,
    reach: f32,
    line: Line,
) -> Option<Vec3> {
    let walker = Walker::of(world, content, creature)?;
    Terrain::new(world, content).safe_place(&walker, near, reach, line)
}

/// Whether a creature can stand at a place (K1 0x004be5e0).
pub fn can_stand(world: &World, content: &Content, creature: ObjectId, place: Vec3) -> bool {
    Walker::of(world, content, creature).is_some_and(|walker| Terrain::new(world, content).can_stand(&walker, place))
}

/// Whether one can see from one point to another. Walls, doors and placeables hide what is behind them, except for two of
/// them (K1 0x0050c330).
pub fn sees(world: &World, content: &Content, from: Vec3, to: Vec3, ignored: [ObjectId; 2]) -> bool {
    Terrain::new(world, content).sees(from, to, ignored)
}

/// Turns a creature to an object. When it stands in the middle of it, nothing happens (K1 0x0050fc90).
pub(crate) fn face(world: &mut World, creature: ObjectId, object: ObjectId) {
    let Some(place) = world.objects.get(object).map(Object::position) else { return };
    let Some(creature) = world.objects.get_mut(creature) else { return };
    let way = (place - creature.position()).truncate();
    if way.length_squared() >= 0.000_01 {
        creature.orientation = way.normalize_or_zero().extend(0.0);
    }
}

/// Lets a creature that has nothing more to do forget where it wanted to go and who was in the way (K1 0x0057f4a0).
pub(crate) fn rest(object: &mut Object) {
    if let Some(creature) = object.creature_mut() {
        (creature.movement.target, creature.movement.bumped) = (ObjectId::INVALID, None);
    }
}
