//! Laying the mines that somebody carries.

use ke_formats::Game;
use ke_frame::{ActionView, Notice, ObjectId, Words};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_rules::Skill;

use super::inventory::item;
use super::signal::{self, Signal};
use super::task::Order;
use super::{Item, use_up, view};
use crate::animation::{self, Animation};
use crate::combat::{self, Call};
use crate::content::Content;
use crate::messages::{Outcome, Test, tell_test};
use crate::movement::{self, Gait, Walk};
use crate::object::reach::{self, Reach};
use crate::object::{Object, by_rules};
use crate::script::Ctx;
use crate::task::{self, Task};
use crate::trap;
use crate::world::World;

/// `itempropdef.2da`: a mine that can be laid.
pub(super) const TRAP: u16 = 46;

/// Laying a mine, as a task.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "MineLaying")]
pub struct Laying {
    /// The item with the mine.
    pub item: ObjectId,
    /// Whom he has chosen for it, if anybody. When the player has him do it, that is himself, or in K2 a locked door or box,
    /// which the mine then breaks open.
    pub target: ObjectId,
    /// Where he lays it when he has chosen nobody.
    pub place: Vec3,
    /// Whether he has knelt down long enough.
    is_ready: bool,
}

impl Laying {
    /// Lays the mine of an item where the target is, or at a place.
    pub fn new(item: ObjectId, target: ObjectId, place: Vec3) -> Self {
        Self { item, target, place, is_ready: false }
    }
}

/// The row of `traps.2da` that an item lays.
fn row(item: &Item) -> Option<u8> {
    let property = item.properties.iter().find(|property| property.what.name == TRAP)?;
    u8::try_from(property.what.subtype).ok()
}

/// The mines of the party that could open a locked door or box. Only K2 offers them (K2 0x0087c590, 0x00843500).
pub(crate) fn charges(world: &World, content: &Content, leader: ObjectId, thing: &Object) -> Vec<ActionView> {
    let is_safe = thing.lock().is_none_or(|lock| !lock.locked || lock.is_blast_proof);
    let knows = || by_rules(world, content, leader, |it| it.can_use_skill(Skill::Demolitions)) == Some(true);
    if content.game() == Game::K1 || is_safe || world.area.restricted || !knows() {
        return Vec::new();
    }
    let breaks = |id: &ObjectId| item(world, *id).and_then(row).and_then(trap::strength).is_some();
    let mines = world.supplies.items.items().iter().copied().filter(breaks);
    mines.filter_map(|id| view::action(world, content, id)).collect()
}

/// Whether the area takes another mine. If not, K2 says so in a box when the player wants to lay one (K2 0x00842bd0).
pub(super) fn check_room(ctx: &mut Ctx<'_>) -> bool {
    const TOO_MANY: u32 = 47_861;
    let has_room = trap::has_room(ctx.world);
    if !has_room && ctx.content.game() == Game::K2 {
        ctx.output.notices.push(Notice::Message { text: Words::Number(TOO_MANY), icon: None });
    }
    has_room
}

/// Lets somebody lay a mine when he has done his other tasks. The leader drops those, unless he fights (K1 0x004fc210,
/// 0x004f9da0, K2 0x005680d0). Whether he will.
pub(super) fn order(ctx: &mut Ctx<'_>, who: ObjectId, laying: Laying) -> bool {
    if !trap::has_room(ctx.world) {
        return false;
    }
    let is_calm = combat::state(&ctx.world.objects, who).is_some_and(|state| !state.is_alert());
    if is_calm && ctx.world.party.leader() == who {
        task::clear(ctx.world, who);
    }
    let knows = by_rules(ctx.world, ctx.content, who, |it| it.can_use_skill(Skill::Demolitions)) == Some(true);
    if knows && let Some(object) = ctx.world.objects.get_mut(who) {
        object.tasks.push(Task::Item(Order::Lay(laying)));
    }
    knows
}

/// Works on that. What has to come first is put before it, and then it comes again (K1 0x00519e30, K2 0x005b5ad0).
pub(super) fn work(ctx: &mut Ctx<'_>, who: ObjectId, laying: Laying) {
    /// How far from the place he can be, in metres.
    const REACH: f32 = 1.5;
    /// How much farther away a door or a box may be than for other work, in metres.
    const FARTHER: f32 = 0.25;
    /// How long he works on it, in seconds.
    const TIME: f32 = 2.0;
    let Laying { item, target, place, is_ready } = laying;
    let has_lock = |object: &Object| object.lock().is_some();
    let is_for_thing = ctx.world.objects.get(target).is_some_and(has_lock);
    let place = ctx.world.objects.get(target).map_or(place, Object::position);
    if !ctx.world.objects.contains(item) || !trap::has_room(ctx.world) {
        return;
    }
    let reach = Reach::of(ctx.world, ctx.content, who, target).filter(|_| is_for_thing);
    let is_there = match reach {
        Some(_) => reach::is_there(ctx.world, ctx.content, who, target, FARTHER),
        None => ctx.world.objects.get(who).is_some_and(|who| who.position().distance_squared(place) < REACH * REACH),
    };
    let Some(object) = ctx.world.objects.get_mut(who) else { return };
    if let (false, Some(Reach { place, range })) = (is_there, reach) {
        object.tasks.push_front(Task::Item(Order::Lay(laying)));
        object.tasks.push_front(Task::FaceObject(target));
        object.tasks.push_front(Task::Walk(Walk::to(place).within(range + FARTHER).at(Gait::Run)));
    } else if !is_there {
        object.tasks.push_front(Task::Item(Order::Lay(laying)));
        object.tasks.push_front(Task::Move(movement::Order::FacePlace(place)));
        object.tasks.push_front(Task::Walk(Walk::to(place).within(1.0).at(Gait::Run)));
    } else if !is_ready {
        let kneel = animation::Task { seconds: TIME, ..animation::Task::new(Animation::SET_MINE) };
        object.tasks.push_front(Task::Item(Order::Lay(Laying { is_ready: true, ..laying })));
        object.tasks.push_front(Task::Animate(kneel));
    } else {
        finish(ctx, who, laying);
    }
}

/// The roll says whether the mine lies. Whoever doesn't fight takes the time to get the best one. In a fight a roll that is
/// very bad does it, too. The mine goes off at once then in K2; K1 means that as well, but only traps on things do it. In K2
/// it matters only for mines that scripts have laid at a place: whoever has a target for it takes his time even in a fight.
fn finish(ctx: &mut Ctx<'_>, who: ObjectId, laying: Laying) {
    /// The numbers of the names of the skill and of what he does with it.
    const DEMOLITIONS: u32 = 324;
    const LAYING: u32 = 1530;
    /// From this rank on, without anything that adds to it, somebody is better at it in K1.
    const SKILLED: i8 = 5;
    let id = laying.item;
    let is_k2 = ctx.content.game() == Game::K2;
    let Some(rules) = ctx.content.rules() else { return };
    let Some(row) = item(ctx.world, id).and_then(row) else { return };
    let difficulty = rules.traps().kind(row).map_or(0, |kind| kind.set_dc);
    let difficulty = rules.traps().difficulty(difficulty, ctx.world.combat.difficulty).max(1);
    let rank = by_rules(ctx.world, ctx.content, who, |it| it.skill(Skill::Demolitions, None)).unwrap_or(0);
    let Some(object) = ctx.world.objects.get(who) else { return };
    let (place, creature) = (object.position(), object.creature());
    let is_skilled =
        !is_k2 && creature.is_some_and(|creature| creature.sheet.skills.get(Skill::Demolitions) >= SKILLED);
    let rank = rank + if is_skilled { 2 } else { 0 };
    let is_fighting = combat::state(&ctx.world.objects, who).is_some_and(|state| state.is_alert())
        && !(is_k2 && ctx.world.objects.contains(laying.target));
    let roll = if is_fighting { ctx.world.random.combat.dice(1, 20) } else { 20 };
    let total = roll + rank;
    let outcome = match () {
        () if total >= difficulty => Outcome::Success,
        () if !is_fighting => Outcome::TooHard,
        () if total < difficulty - 10 => Outcome::Disaster,
        () => Outcome::Failure,
    };
    if matches!(outcome, Outcome::Success | Outcome::Disaster) {
        let is_for_thing = ctx.world.objects.get(laying.target).is_some_and(|target| target.lock().is_some());
        let mine = if is_for_thing {
            trap::put_on(ctx, laying.target, row, who, total);
            None
        } else {
            trap::lay(ctx, row, who, place, total)
        };
        use_up(ctx.world, id);
        if is_k2 {
            // The module hears of it even when some of them are left.
            let module = ctx.world.module.object;
            signal::send(ctx.world, who, module, Signal::Lost { item: id });
            if let Some(mine) = mine.filter(|_| outcome == Outcome::Disaster) {
                trap::go_off(ctx, mine, who);
            }
        }
    }
    let test = Test { deed: LAYING, skill: DEMOLITIONS, roll, rank, difficulty, outcome };
    tell_test(ctx.world, ctx.content, who, who, test);
    combat::call(ctx, who, if outcome == Outcome::Success { Call::LaysMine } else { Call::FailsToUnlock });
}
