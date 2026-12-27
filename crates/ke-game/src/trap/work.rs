use ke_formats::gff::LocString;
use ke_formats::{ResId, ResType};
use ke_frame::{ObjectId, PlayerAction};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::{Skill, TrapTry, TrapWork};

use super::{Farewell, Trap, kind_of, region, trap_mut};
use crate::animation::{self, Animation};
use crate::area::{self, Arrival};
use crate::combat::{self, Call};
use crate::content::Content;
use crate::event::Signal;
use crate::growth;
use crate::item;
use crate::messages::{Outcome, Test, tell_test};
use crate::movement::{Gait, Walk};
use crate::object::reach::{self, Reach};
use crate::object::{Hook, Kind, Object, by_rules, template};
use crate::script::Ctx;
use crate::task::{self, Task};
use crate::trigger::Trigger;
use crate::world::World;

/// What somebody is to do with a mine.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "MineOrder")]
pub struct Order {
    pub(crate) work: TrapWork,
    pub(crate) mine: ObjectId,
    /// Whether it has knelt down long enough.
    is_ready: bool,
}

impl Order {
    /// The order to do something with a mine.
    pub fn new(work: TrapWork, mine: ObjectId) -> Self {
        Self { work, mine, is_ready: false }
    }

    /// The number that scripts know it by (K1 0x0057a2b0).
    pub(crate) fn action(self) -> i32 {
        match self.work {
            TrapWork::Disable => 8,
            TrapWork::Recover => 9,
            TrapWork::Flag => 10,
        }
    }
}

/// How long somebody works on a mine, in seconds.
const TIME: f32 = 4.5;

/// How much farther away it may be than for other things, in metres.
const FARTHER: f32 = 0.25;

/// Whether a creature knows enough about mines to try to make one harmless (K1 0x00691f00, 0x004f9da0).
pub fn can_disable(world: &World, content: &Content, creature: ObjectId, mine: ObjectId) -> bool {
    knows_mines(world, content, creature) && super::of(world, mine).is_some_and(|trap| trap.is_disarmable)
}

/// Whether a creature knows enough about mines to try to take one along. The original offers that for every mine, but nobody
/// does it with one that can't be made harmless.
pub fn can_recover(world: &World, content: &Content, creature: ObjectId, mine: ObjectId) -> bool {
    knows_mines(world, content, creature) && super::of(world, mine).is_some()
}

fn knows_mines(world: &World, content: &Content, creature: ObjectId) -> bool {
    by_rules(world, content, creature, |creature| creature.can_use_skill(Skill::Demolitions)).unwrap_or(false)
}

/// The player tells the leader to do something with a mine.
pub(crate) fn command(ctx: &mut Ctx<'_>, action: PlayerAction, mine: ObjectId) {
    let leader = ctx.world.party.leader();
    match action {
        PlayerAction::DisableMine => order(ctx, leader, TrapWork::Disable, mine),
        PlayerAction::RecoverMine => order(ctx, leader, TrapWork::Recover, mine),
        _ => {}
    }
}

/// A creature uses its skill on a mine, in the way that a script names (K1 0x004fbe40).
pub(crate) fn use_skill(ctx: &mut Ctx<'_>, creature: ObjectId, way: i32, mine: ObjectId) {
    match way {
        0 => order(ctx, creature, TrapWork::Disable, mine),
        100 => order(ctx, creature, TrapWork::Flag, mine),
        101 => order(ctx, creature, TrapWork::Recover, mine),
        _ => {}
    }
}

/// Adds the task to do something with a mine, if the creature takes tasks and knows mines. The one that the player controls
/// drops everything else for it (K1 0x004f9da0).
fn order(ctx: &mut Ctx<'_>, id: ObjectId, work: TrapWork, mine: ObjectId) {
    let Some(trap) = super::of(ctx.world, mine) else { return };
    let is_commandable = ctx.world.objects.get(id).is_some_and(|object| object.commandable);
    if !is_commandable || work != TrapWork::Flag && !trap.is_disarmable {
        return;
    }
    if ctx.world.party.leader() == id {
        task::clear(ctx.world, id);
    }
    if knows_mines(ctx.world, ctx.content, id)
        && let Some(object) = ctx.world.objects.get_mut(id)
    {
        object.tasks.push(Task::Mine(Order::new(work, mine)));
    }
}

/// Works on such a task. It is over at once; what has to come first is put before it, and then it comes again
/// (K1 0x00519570, 0x00518c40, 0x0050e400, K2 0x005b43c0, 0x005b3380, 0x005b2c10).
pub(crate) fn work(ctx: &mut Ctx<'_>, id: ObjectId, order: Order) {
    let Order { work, mine, is_ready } = order;
    if super::of(ctx.world, mine).is_none() || combat::is_out(ctx.world, id) {
        return;
    }
    if !reach::is_there(ctx.world, ctx.content, id, mine, FARTHER) {
        let Some(Reach { place, range }) = Reach::of(ctx.world, ctx.content, id, mine) else { return };
        let walk = Walk::to(place).within(range + FARTHER).at(Gait::Run);
        return before(ctx.world, id, order, [Task::Walk(walk), Task::FaceObject(mine)]);
    }
    if !is_ready {
        let animation = match work {
            TrapWork::Disable => Animation::DISABLE_MINE,
            TrapWork::Recover => Animation::RECOVER_MINE,
            TrapWork::Flag => Animation::GET_LOW,
        };
        let kneel = animation::Task { seconds: TIME, ..animation::Task::new(animation) };
        return before(
            ctx.world,
            id,
            Order { is_ready: true, ..order },
            [Task::FaceObject(mine), Task::Animate(kneel)],
        );
    }
    finish(ctx, id, work, mine);
}

/// Lets a creature do something else first and then go on with a mine.
fn before(world: &mut World, id: ObjectId, order: Order, first: [Task; 2]) {
    if let Some(object) = world.objects.get_mut(id) {
        object.tasks.push_front(Task::Mine(order));
        first.into_iter().rev().for_each(|task| object.tasks.push_front(task));
    }
}

/// The work is over, and the roll says how it ended. Whoever doesn't fight takes the time to get the best one.
fn finish(ctx: &mut Ctx<'_>, id: ObjectId, work: TrapWork, mine: ObjectId) {
    let (Some(rules), Some(trap)) = (ctx.content.rules(), super::of(ctx.world, mine)) else { return };
    let (is_own, kind) = (is_own(ctx.world, id, trap), trap.kind);
    let difficulty = trap.disarm_dc(ctx.world, ctx.content);
    let rank = by_rules(ctx.world, ctx.content, id, |creature| creature.skill(Skill::Demolitions, None)).unwrap_or(0);
    let is_fighting = combat::state(&ctx.world.objects, id).is_some_and(|state| state.is_alert());
    let roll = if is_fighting { ctx.world.random.combat.dice(1, 20) } else { 20 };
    let TrapTry { needed, is_done, sets_off } = rules.traps().attempt(work, difficulty, roll + rank);
    if is_own || is_done {
        succeed(ctx, id, work, mine);
        if work == TrapWork::Recover {
            give(ctx, id, kind);
        }
        // For one's own mines the original looks at a number that nobody has set. It is mostly small.
        reward(ctx, id, work, if is_own { 0 } else { needed }, is_own);
    } else {
        if work == TrapWork::Disable {
            combat::call(ctx, id, Call::FailsToUnlock);
        }
        if sets_off {
            ctx.world.events.signal(ctx.world.clock.now(), id, mine, Signal::Enter(id));
        }
    }
    let outcome = if is_own {
        Outcome::Certain
    } else if is_done {
        Outcome::Success
    } else if !is_fighting {
        Outcome::TooHard
    } else if roll + rank < needed - 10 {
        Outcome::Disaster
    } else {
        Outcome::Failure
    };
    let deed = match work {
        TrapWork::Disable => DISABLING,
        TrapWork::Recover => RECOVERING,
        TrapWork::Flag => DEMOLITIONS,
    };
    let test = Test { deed, skill: DEMOLITIONS, roll, rank, difficulty: needed, outcome };
    tell_test(ctx.world, ctx.content, id, mine, test);
}

/// The numbers of the names of the skill and of what one does with it.
const DEMOLITIONS: u32 = 324;
const DISABLING: u32 = 1529;
const RECOVERING: u32 = 1531;

/// Whether a mine belongs to the party, and so does whoever works on it. Then nothing can go wrong.
fn is_own(world: &World, id: ObjectId, trap: &Trap) -> bool {
    let is_ours = |id: ObjectId| world.party.contains(id) || world.party.player == id;
    is_ours(id) && is_ours(trap.creator)
}

fn succeed(ctx: &mut Ctx<'_>, id: ObjectId, work: TrapWork, mine: ObjectId) {
    let Some(trap) = trap_mut(ctx.world, mine) else { return };
    if work == TrapWork::Flag {
        trap.is_flagged = true;
        return;
    }
    trap.farewell = Farewell::Removal;
    if work == TrapWork::Disable {
        ctx.world.events.signal(ctx.world.clock.now(), id, mine, Signal::Disarmed);
    }
    area::destroy_later(ctx.world, mine, 0);
}

/// Whoever takes a mine along gets the item that lays it.
fn give(ctx: &mut Ctx<'_>, id: ObjectId, kind: Option<u8>) {
    let Some(name) = kind.and_then(|kind| kind_of(ctx.content, kind)?.item) else { return };
    let Some(from) = ctx.content.get(ResId::new(name, ResType::UTI)) else { return };
    let mut item = template::item(from, ctx.content);
    item.template = name;
    let item = ctx.world.add(item);
    item::hand_over(ctx.world, ctx.content, item, ObjectId::INVALID, id, true);
}

/// K2: the party gets experience for the mines that somebody of it takes away, even for its own if he makes them harmless.
fn reward(ctx: &mut Ctx<'_>, id: ObjectId, work: TrapWork, needed: i32, is_own: bool) {
    let is_paid = work == TrapWork::Disable || work == TrapWork::Recover && !is_own;
    let player = ctx.world.objects.get(ctx.world.party.leader()).and_then(Object::creature);
    if let (Some(rules), Some(player)) = (ctx.content.rules(), player)
        && is_paid
        && ctx.world.party.contains(id)
    {
        let amount = rules.traps().experience(needed, player.sheet.level());
        growth::distribute(ctx.world, ctx.content, amount);
    }
}

/// A mine that somebody puts somewhere.
pub(super) struct New {
    /// The row of `traps.2da`.
    pub kind: u8,
    /// Whoever lays it. It needn't be a creature.
    pub creator: ObjectId,
    /// Where.
    pub place: Vec3,
    /// How hard it is to notice and to make harmless, before the table adds something.
    pub difficulties: [i32; 2],
    /// Whose side it is on.
    pub faction: i32,
}

/// Whether another mine fits into the area. It takes no more than fifteen of the party (K1 0x005089d0).
pub(crate) fn has_room(world: &World) -> bool {
    const MOST: usize = 15;
    let mines = world.area.regions.iter().filter_map(|region| super::of(world, region.object));
    mines.filter(|trap| trap.is_of_party).count() < MOST
}

/// Lays a mine where a creature stands. `total` is what its roll and its rank make together: the better it does this, the
/// harder the mine is to find and to take away (K1 0x00519e30).
pub fn lay(ctx: &mut Ctx<'_>, kind: u8, by: ObjectId, place: Vec3, total: i32) -> Option<ObjectId> {
    if !has_room(ctx.world) {
        return None;
    }
    let faction = ctx.world.objects.get(by)?.faction;
    Some(put(ctx.world, ctx.content, New { kind, creator: by, place, difficulties: [total; 2], faction }))
}

/// Puts a mine into the area (K1 0x0058d210, K2 0x00694470).
pub(super) fn put(world: &mut World, content: &Content, new: New) -> ObjectId {
    const CORNERS: [(f32, f32); 4] = [(-2.0, 2.0), (-2.0, -2.0), (2.0, -2.0), (2.0, 2.0)];
    let place = new.place;
    let mut mine = make(world, content, &new);
    if let Some(script) = kind_of(content, new.kind).and_then(|kind| kind.script) {
        mine.hooks.set(Hook::MineTriggered, script);
    }
    let id = world.add(mine);
    let corner = |(x, y): (f32, f32)| {
        let corner = place + Vec3::new(x, y, 0.0);
        let height = content.ground().and_then(|ground| ground.height(corner.truncate()));
        Vec3 { z: height.unwrap_or(place.z), ..corner }
    };
    if let Some(mine) = world.objects.get(id) {
        let region = region(mine, content, CORNERS.map(corner).to_vec());
        world.area.regions.push(region);
    }
    area::enter(world, id, Arrival::Quiet);
    id
}

/// A mine that isn't in the area yet.
pub(super) fn make(world: &World, content: &Content, new: &New) -> Object {
    let New { kind: row, creator, place, difficulties: [detect, disarm], faction } = *new;
    let kind = kind_of(content, row);
    let trap = Trap {
        kind: Some(row),
        is_detectable: true,
        is_disarmable: true,
        is_one_shot: true,
        detect_dc: detect + kind.map_or(0, |kind| kind.detect_modifier),
        disarm_dc: disarm + kind.map_or(0, |kind| kind.disarm_modifier),
        creator,
        is_of_party: world.party.contains(creator) || world.party.player == creator && creator.is_valid(),
        creator_skill: by_rules(world, content, creator, |it| it.skill(Skill::Demolitions, None)).unwrap_or(0),
        ..Trap::default()
    };
    let part = Trigger { trap: Some(Box::new(trap)), ..Trigger::default() };
    let mut mine = Object::new(Kind::Trigger(Box::new(part)), "").at(place);
    mine.name = LocString { strref: kind.and_then(|kind| kind.name), texts: Vec::new() };
    mine.faction = faction;
    mine
}
