//! How creatures get from one place to another: floors and walls, path finding and walks.
//!
//! A [`Walk`] is a task. In the turn of the creature the planner looks for a way, and at the start of every round all who
//! are on the way go one stride. `docs/recon/73_PATHFINDING.md` says how the original does it and where the numbers come
//! from.

mod actions;
mod detour;
mod faces;
mod follow;
mod grid;
mod ground;
mod leap;
mod order;
mod plan;
mod points;
mod shape;
mod smooth;
mod steer;
mod sweep;
mod terrain;
mod walk;

use ke_formats::objects::Utc;
use ke_frame::{ObjectId, StepInput};
use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;

use crate::content::Content;
use crate::door::Leaf;
use crate::object::{Object, ObjectType};
use crate::script::Ctx;
use crate::world::World;
use detour::Turn;
use leap::Leap;
use plan::{Request, plan};
use terrain::{Terrain, Walker, Way};
use walk::Route;

pub(crate) use actions::register;
pub use follow::Trail;
pub(crate) use follow::{arrive, begin_anew, bring, facing, fetch_stragglers, forget_trail, gather, put};
pub use ground::{Floor, Ground, Surfaces};
pub(crate) use leap::{Stop, leap, push};
pub(crate) use order::obey;
pub use order::{Order, Target};
pub(crate) use shape::Shapes;
pub use steer::Control;
pub(crate) use steer::look_around;
pub(crate) use terrain::EYES;
pub use terrain::Line;
pub use walk::{Gait, Search, Walk};
pub(crate) use walk::{advance, work};

/// Moves the leader as the player steers him, and looks whether his companions have to go on. This comes before anybody has
/// a turn, as on the original's client.
pub(crate) fn before_turns(ctx: &mut Ctx<'_>, input: &StepInput) {
    follow::look_back(ctx.world, ctx.content);
    steer::steer(ctx, input);
}

/// What a creature remembers of how it moves.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MovementState")]
pub struct State {
    /// The row of `creaturespeed.2da` with its speeds.
    pub speed: i32,
    /// Whether it looks for its way as if nobody else were there. Some templates of K2 say so.
    pub is_alone: bool,
    /// The object that its last walk led to.
    pub target: ObjectId,
    /// Whom it ran into last, and where that one stood.
    bumped: Option<(ObjectId, Vec3)>,
    /// The enemy who last kept it from going on, for the script that hears of that.
    pub enemy: ObjectId,
    /// How it tries first to get around the next one.
    turn: Turn,
    /// The share of its speed that it had in its last stride.
    pace: f32,
    /// The way it is on.
    route: Option<Route>,
    /// Where it is thrown to.
    leap: Option<Leap>,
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
            is_alone: false,
            target: ObjectId::INVALID,
            bumped: None,
            enemy: ObjectId::INVALID,
            turn: Turn::default(),
            pace: 1.0,
            route: None,
            leap: None,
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
    let search = Search::AroundOrStay;
    let request = Request {
        start: from,
        goal: to,
        range: 0.0,
        is_to_goal: false,
        search,
        is_on_grid: false,
        is_unwatched: false,
    };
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

/// Whether nothing stands on the straight way from one creature to another.
pub(crate) fn is_way_free(world: &World, content: &Content, creature: ObjectId, target: ObjectId) -> bool {
    let position = |id| world.objects.get(id).map(|object| object.position().truncate());
    let ends = position(creature).zip(position(target));
    let walker = Walker::new(world, content, creature, target);
    walker.zip(ends).is_some_and(|(walker, (from, to))| Terrain::new(world, content).is_clear(&walker, from, to))
}

/// Whether one can see from one point to another. Walls, doors and placeables hide what is behind them, except for two of
/// them (K1 0x0050c330).
pub fn sees(world: &World, content: &Content, from: Vec3, to: Vec3, ignored: [ObjectId; 2]) -> bool {
    View::new(world, content).is_clear(from, to, ignored)
}

/// Where a creature can go straight ahead as the area stands now, for whoever asks more than once.
#[derive(Clone, Debug)]
pub struct Footing<'a> {
    terrain: Terrain<'a>,
    walker: Walker,
}

impl<'a> Footing<'a> {
    /// The footing of a creature that can move.
    pub fn of(world: &World, content: &'a Content, creature: ObjectId) -> Option<Self> {
        let walker = Walker::new(world, content, creature, ObjectId::INVALID)?;
        Some(Self { terrain: Terrain::new(world, content), walker })
    }

    /// Whether nothing stops the creature between two places.
    pub fn leads(&self, from: Vec3, to: Vec3) -> bool {
        self.terrain.is_clear(&self.walker, from.truncate(), to.truncate())
    }

    /// The place on the floor at a point.
    pub fn on_floor(&self, point: Vec2) -> Vec3 {
        self.terrain.on_floor(point)
    }
}

/// Everything that can hide something at the moment, for whoever looks more than once.
#[derive(Clone, Debug)]
pub(crate) struct View<'a> {
    terrain: Terrain<'a>,
    /// The doors that are shut.
    shut: Vec<ObjectId>,
}

impl<'a> View<'a> {
    pub fn new(world: &World, content: &'a Content) -> Self {
        let is_shut = |object: &&Object| object.door().is_some_and(|door| door.leaf() == Leaf::Closed);
        let shut = world.objects.of_type(ObjectType::Door).filter(is_shut).map(Object::id).collect();
        Self { terrain: Terrain::new(world, content), shut }
    }

    /// The same as [`sees`].
    pub fn is_clear(&self, from: Vec3, to: Vec3, ignored: [ObjectId; 2]) -> bool {
        self.terrain.sees(from, to, ignored)
    }

    /// Whether the player sees an object from one point at another. Only walls and other doors that are shut hide it
    /// (K1 0x00617ad0). The original looks through the picture of the area for this. Here its walkmeshes have to do.
    pub fn shows(&self, from: Vec3, to: Vec3, object: ObjectId) -> bool {
        self.terrain.sees_past(from, to, |id| id == object || !self.shut.contains(&id))
    }
}

/// Turns a creature to an object.
pub(crate) fn face(world: &mut World, creature: ObjectId, object: ObjectId) {
    if let Some(place) = world.objects.get(object).map(Object::position) {
        face_place(world, creature, place);
    }
}

/// Turns a creature to a place. When it stands right there, nothing happens (K1 0x0050fb60, 0x0050fc90).
fn face_place(world: &mut World, creature: ObjectId, place: Vec3) {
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
