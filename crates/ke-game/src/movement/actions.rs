//! The script actions about movement.

use std::sync::Arc;

use ke_frame::ObjectId;
use ke_math::{Vec2, Vec3};
use ke_script::{Action, Location};

use super::order::{random_place, walk_away};
use super::{Gait, Line, Order, State, Target, Walk};
use crate::animation::Animation;
use crate::object::Object;
use crate::object::reach::Reach;
use crate::script::{Ctx, Table};
use crate::task::Task;

pub(crate) fn register(table: &mut Table) {
    table.add(Action::ActionMoveToLocation, |ctx: &mut Ctx<'_>, to: Arc<Location>, run: bool| {
        go(ctx, Walk::to(to.position).at(gait(run)));
    });
    table.add(Action::ActionForceMoveToLocation, |ctx: &mut Ctx<'_>, to: Arc<Location>, run: bool, seconds: f32| {
        go(ctx, Walk::to(to.position).at(gait(run)).for_at_most(millis(seconds)));
    });
    table.add(Action::ActionMoveToObject, |ctx: &mut Ctx<'_>, to: ObjectId, run: bool, range: f32| {
        go_to(ctx, to, gait(run), range, None);
    });
    table.add(
        Action::ActionForceMoveToObject,
        |ctx: &mut Ctx<'_>, to: ObjectId, run: bool, range: f32, seconds: f32| {
            go_to(ctx, to, gait(run), range, Some(millis(seconds)));
        },
    );
    table.add(Action::ActionMoveAwayFromObject, |ctx: &mut Ctx<'_>, from: ObjectId, run: bool, range: f32| {
        if ctx.world.objects.contains(from) {
            add(ctx, Order::Flee { from: Target::Object(from), gait: gait(run), range, tries: TRIES });
        }
    });
    table.add(Action::ActionMoveAwayFromLocation, move_away_from_location);
    table.add(Action::ActionRandomWalk, |ctx: &mut Ctx<'_>| {
        if let Some(around) = ctx.world.objects.get(ctx.caller()).map(Object::position) {
            add(ctx, Order::Wander { around });
        }
    });

    table.add(Action::ActionJumpToObject, |ctx: &mut Ctx<'_>, to: ObjectId, straight: bool| {
        add(ctx, Order::Jump { to: Target::Object(to), line: line(straight) });
    });
    table.add(Action::ActionJumpToLocation, |ctx: &mut Ctx<'_>, to: Arc<Location>| add(ctx, jump(&to)));
    table.add(Action::JumpToObject, |ctx: &mut Ctx<'_>, to: ObjectId, straight: bool| {
        do_first(ctx, Order::Jump { to: Target::Object(to), line: line(straight) });
    });
    table.add(Action::JumpToLocation, |ctx: &mut Ctx<'_>, to: Arc<Location>| do_first(ctx, jump(&to)));

    table.add(Action::ActionForceFollowObject, |ctx: &mut Ctx<'_>, object: ObjectId, range: f32| {
        add(ctx, Order::Follow { object, range });
    });
    // Only for puppets (K2 0x0069b660).
    table.k2(Action::ActionFollowOwner, |ctx: &mut Ctx<'_>, range: f32| {
        let creature = ctx.world.objects.get(ctx.caller()).and_then(Object::creature);
        if creature.is_some_and(|creature| creature.membership.is_puppet) {
            add(ctx, Order::FollowOwner { range });
        }
    });
    // Only for somebody of the party (K1 0x0052cbe0).
    table.add(Action::ActionFollowLeader, |ctx: &mut Ctx<'_>| {
        if ctx.world.party.contains(ctx.caller()) {
            add(ctx, Order::FollowLeader);
        }
    });

    table.add(Action::FaceObjectAwayFromObject, face_away);
    table.add(Action::SetFormation, set_formation);
    table.add(Action::GetAttemptedMovementTarget, |ctx: &mut Ctx<'_>| {
        of(ctx, ctx.caller()).map_or(ObjectId::INVALID, |movement| movement.target)
    });
    table.add(Action::GetBlockingDoor, |ctx: &mut Ctx<'_>| {
        ctx.world.objects.get(ctx.caller()).map_or(ObjectId::INVALID, |object| object.last.blocked_by)
    });
    table.add(Action::GetBlockingCreature, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        of(ctx, creature).map_or(ObjectId::INVALID, State::bumped_into)
    });
    table.add(Action::GetFoundEnemyCreature, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        of(ctx, creature).map_or(ObjectId::INVALID, |movement| movement.enemy)
    });
    // Both give the row of its speeds. They differ for objects that aren't creatures (K1 0x0053c010, 0x0053efa0).
    table.add(Action::GetMovementRate, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        of(ctx, creature).map_or(0, |movement| movement.speed)
    });
    table.add(Action::GetCreatureMovmentType, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        of(ctx, creature).map_or(1, |movement| movement.speed)
    });
    table.add(Action::GetCurrentAction, |ctx: &mut Ctx<'_>, object: ObjectId| {
        ctx.world.objects.get(object).map_or(65535, |object| object.tasks.action())
    });

    // It asks for an order of the player that has two targets at once, one to attack and one for a power. No order ever has,
    // so the answer is no (K1 0x00518b30, K2 0x005d53a0).
    table.add(Action::GetUserActionsPending, |_: &mut Ctx<'_>| false);

    table.k2(Action::GetRandomDestination, |ctx: &mut Ctx<'_>, creature: ObjectId, range: i32| {
        random_place(ctx.world, ctx.content, creature, range)
    });
    // K2 0x0069b060.
    table.k2(Action::IsRunning, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        let animation = ctx.world.objects.get(creature).map(|object| object.animation.wanted());
        matches!(animation, Some(Animation::RUN | Animation::RUN_INJURED))
    });
}

/// How often a creature looks for a way to get farther from something.
const TRIES: u32 = 10;

fn of<'a>(ctx: &'a Ctx<'_>, creature: ObjectId) -> Option<&'a State> {
    ctx.world.objects.get(creature).and_then(Object::creature).map(|creature| &creature.movement)
}

fn gait(run: bool) -> Gait {
    if run { Gait::Run } else { Gait::Walk }
}

fn line(straight: bool) -> Line {
    if straight { Line::Free } else { Line::Any }
}

fn jump(to: &Location) -> Order {
    Order::Jump { to: Target::Place(to.position, to.orientation), line: Line::Free }
}

/// The original cuts the time to whole milliseconds.
fn millis(seconds: f32) -> u64 {
    (seconds * 1000.0) as u64
}

/// The object that runs the script, when it is a creature.
fn walker<'a>(ctx: &'a mut Ctx<'_>) -> Option<&'a mut Object> {
    let caller = ctx.caller();
    ctx.world.objects.get_mut(caller).filter(|object| object.creature().is_some())
}

/// Adds a walk to the tasks of the creature that runs the script. It needn't take orders (K1 0x0053fe00).
fn go(ctx: &mut Ctx<'_>, walk: Walk) {
    if let Some(object) = walker(ctx) {
        object.tasks.push(Task::Walk(walk));
    }
}

/// Adds an order to the tasks of the creature that runs the script, when it takes any.
fn add(ctx: &mut Ctx<'_>, order: Order) {
    if let Some(object) = walker(ctx).filter(|object| object.commandable) {
        object.tasks.push(Task::Move(order));
    }
}

/// The same, before all its other tasks.
fn do_first(ctx: &mut Ctx<'_>, order: Order) {
    if let Some(object) = walker(ctx).filter(|object| object.commandable) {
        object.tasks.interrupt_with(Task::Move(order));
    }
}

/// Lets the creature that runs the script walk up to an object, at least near enough to use it. Behind the walk it looks
/// whether that has worked, and goes on until it has (K1 0x0053fb00).
fn go_to(ctx: &mut Ctx<'_>, object: ObjectId, gait: Gait, range: f32, limit: Option<u64>) {
    let caller = ctx.caller();
    if !ctx.world.objects.placed().contains(&object) {
        return;
    }
    let Some(reach) = Reach::of(ctx.world, ctx.content, caller, object) else { return };
    let Some(place) = ctx.world.objects.get(object).map(Object::position) else { return };
    let range = range.max(reach.range);
    let Some(own) = walker(ctx).filter(|own| own.commandable) else { return };
    let walk = Walk::to(place).toward(object).at(gait).within(range);
    own.tasks.push(Task::Walk(limit.map_or(walk, |limit| walk.for_at_most(limit))));
    own.tasks.push_along(Task::Move(Order::Approach { object, gait, range }));
}

/// The first walk is made at once, from where the creature is now (K1 0x0052d090).
fn move_away_from_location(ctx: &mut Ctx<'_>, from: Arc<Location>, run: bool, range: f32) {
    let caller = ctx.caller();
    let Some(place) = walker(ctx).filter(|own| own.commandable).map(|own| own.position()) else { return };
    if place.distance_squared(from.position) > range * range {
        return;
    }
    let Some(walk) = walk_away(ctx.world, ctx.content, caller, from.position, range) else { return };
    let gait = gait(run);
    let order = Order::Flee { from: Target::Place(from.position, Vec3::ZERO), gait, range, tries: TRIES };
    if let Some(own) = walker(ctx) {
        own.tasks.push(Task::Walk(walk.at(gait)));
        own.tasks.push_along(Task::Move(order));
    }
}

/// Turns an object at once, away from another (K1 0x00547760).
fn face_away(ctx: &mut Ctx<'_>, object: ObjectId, from: ObjectId) {
    let Some(threat) = ctx.world.objects.get(from).map(Object::position) else { return };
    let Some(object) = ctx.world.objects.get_mut(object) else { return };
    let away = object.position() - threat;
    if away.length_squared() > 0.0001 {
        object.orientation = away.normalize();
    }
}

/// Lets a creature run to its place in a formation around another one, and look where that one looks (K1 0x00514700). A row
/// of `formations.2da` has an angle and a distance for each place.
fn set_formation(ctx: &mut Ctx<'_>, anchor: ObjectId, creature: ObjectId, formation: i32, place: i32) {
    let table = ctx.content.table("formations");
    let number = |name: &str| {
        let column = table?.column(&format!("{name}_{place}"));
        table?.int(usize::try_from(formation).ok()?, column)
    };
    let (Some(angle), Some(distance)) = (number("angle"), number("distance")) else { return };
    let Some(anchor) = ctx.world.objects.get(anchor) else { return };
    let direction = anchor.orientation;
    let bearing = direction.truncate().to_angle() + (angle as f32).to_radians();
    let goal = anchor.position() + (Vec2::from_angle(bearing) * distance as f32).extend(0.0);
    if let Some(object) = ctx.world.objects.get_mut(creature).filter(|object| object.creature().is_some()) {
        object.tasks.push(Task::Walk(Walk::to(goal).at(Gait::Run)));
        object.tasks.push_along(Task::Move(Order::FacePlace(goal + direction)));
    }
}
