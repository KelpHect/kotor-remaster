//! What creatures do with doors and placeables: they walk up to them, turn, and open, close, lock, unlock or use them.

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_rules::Skill;
use ke_script::Action;

use super::reach::{self, Reach};
use super::touch::{Touch, say_locked};
use super::{Lock, Noise, Object, ObjectType, by_rules};
use crate::animation::{self, Animation};
use crate::combat::{self, Assault, Call};
use crate::content::Content;
use crate::door::{self, Door, Leaf};
use crate::event::{Event, Signal, What};
use crate::growth;
use crate::item;
use crate::messages::{Outcome, Test, tell, tell_test};
use crate::movement::{self, Gait, Walk};
use crate::party::stealth;
use crate::placeable::Pose;
use crate::script::{Ctx, Table};
use crate::task;
use crate::trap;
use crate::world::World;

/// Something that a creature does with a door or a placeable. Other objects can open and close doors, too, from where they
/// are.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "ThingTask")]
pub struct Task {
    pub(crate) deed: Deed,
    pub(crate) thing: ObjectId,
    stage: Stage,
}

/// What is done with a thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum Deed {
    /// Open a door: `ActionOpenDoor`.
    Open,
    /// Close a door or a box: `ActionCloseDoor`.
    Close,
    /// Lock it: `ActionLockObject`.
    Lock,
    /// Unlock it: `ActionUnlockObject`.
    Unlock {
        /// An item that helps and is used up, and the number of the property that does it.
        tool: Option<(ObjectId, u32)>,
    },
    /// K2: cut a locked door open with a lightsaber.
    CutOpen,
    /// Look into a placeable, or let its script do what it is there for: `ActionInteractObject`.
    Use,
}

/// How far a creature has got with a thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "ThingStage")]
enum Stage {
    /// It has just come up with it.
    New,
    /// It stands before it and has said what it is about to do.
    Ready,
    /// It has worked on the lock, or the lid is open.
    Done,
}

/// The numbers of the texts that tell the player what is the matter with a lock (K1 0x005fcd10, K2 0x0078f160).
const NOT_LOCKED: u32 = 1430;
const NO_SKILL: u32 = 1435;
const KEY_NEEDED: u32 = 1431;
const KEY_USED: u32 = 1432;
/// The name of the skill, as messages about it have it.
const SECURITY: u32 = 329;

/// From this difficulty on the original calls a lock impossible to open.
const IMPOSSIBLE: i32 = 60;

/// How long a creature waits after it has opened, closed or reached something, in milliseconds.
const PAUSE: u64 = 500;

impl Task {
    /// The task to do something with a thing.
    pub fn new(deed: Deed, thing: ObjectId) -> Self {
        Self { deed, thing, stage: Stage::New }
    }

    fn at(self, stage: Stage) -> task::Task {
        task::Task::Handle(Self { stage, ..self })
    }
}

/// Adds the task to do something with a thing, if the object takes tasks. One needs to know about locks to work on one
/// (K1 0x004cfac0, 0x004cfb20, 0x004cfb80, 0x004cfc20, 0x0057c810).
pub(crate) fn order(ctx: &mut Ctx<'_>, id: ObjectId, deed: Deed, thing: ObjectId) {
    let needs_skill = matches!(deed, Deed::Lock | Deed::Unlock { .. });
    let is_creature = ctx.world.objects.get(id).is_some_and(|object| object.creature().is_some());
    if needs_skill && is_creature && !can_pick_locks(ctx, id) {
        if deed != Deed::Lock {
            tell(ctx.world, ctx.content, id, NO_SKILL, &[]);
        }
        return;
    }
    if let Some(object) = ctx.world.objects.get_mut(id).filter(|object| object.commandable) {
        object.tasks.push(task::Task::Handle(Task::new(deed, thing)));
    }
}

fn can_pick_locks(ctx: &Ctx<'_>, id: ObjectId) -> bool {
    by_rules(ctx.world, ctx.content, id, |creature| creature.can_use_skill(Skill::Security)).unwrap_or(false)
}

pub(crate) fn register(table: &mut Table) {
    // The first two only for objects in the area (K1 0x00540260, 0x0052f4f0).
    table.add(Action::ActionOpenDoor, |ctx: &mut Ctx<'_>, door: ObjectId| order_here(ctx, Deed::Open, door));
    table.add(Action::ActionCloseDoor, |ctx: &mut Ctx<'_>, door: ObjectId| order_here(ctx, Deed::Close, door));
    // K1 0x0052cff0.
    table.add(Action::ActionUnlockObject, |ctx: &mut Ctx<'_>, thing: ObjectId| {
        order(ctx, ctx.caller(), Deed::Unlock { tool: None }, thing);
    });
    table.add(Action::ActionLockObject, |ctx: &mut Ctx<'_>, thing: ObjectId| {
        order(ctx, ctx.caller(), Deed::Lock, thing);
    });
    table.add(Action::ActionInteractObject, action_interact_object);
    table.add(Action::ActionUseSkill, action_use_skill);
    table.add(Action::GetIsDoorActionPossible, |ctx: &mut Ctx<'_>, door: ObjectId, action: i32| {
        is_possible(ctx, ObjectType::Door, door, action)
    });
    table.add(Action::GetIsPlaceableObjectActionPossible, |ctx: &mut Ctx<'_>, placeable: ObjectId, action: i32| {
        is_possible(ctx, ObjectType::Placeable, placeable, action)
    });
    table.add(Action::DoDoorAction, |ctx: &mut Ctx<'_>, door: ObjectId, action: i32| {
        act(ctx, Deed::Open, door, action);
    });
    table.add(Action::DoPlaceableObjectAction, |ctx: &mut Ctx<'_>, placeable: ObjectId, action: i32| {
        act(ctx, Deed::Use, placeable, action);
    });
}

fn order_here(ctx: &mut Ctx<'_>, deed: Deed, thing: ObjectId) {
    let caller = ctx.caller();
    if ctx.world.objects.placed().contains(&caller) {
        order(ctx, caller, deed, thing);
    }
}

/// K1 0x0052cc70.
fn action_interact_object(ctx: &mut Ctx<'_>, placeable: ObjectId) {
    let caller = ctx.caller();
    let is_placeable = ctx.world.objects.get(placeable).is_some_and(|object| object.placeable().is_some());
    if is_placeable && is_creature(ctx.world, caller) {
        order(ctx, caller, Deed::Use, placeable);
    }
}

/// Lets a creature use its skill on something (K1 0x0052d9b0, 0x004fbe40).
fn action_use_skill(ctx: &mut Ctx<'_>, skill: i32, target: ObjectId, way: i32, tool: ObjectId) {
    let caller = ctx.caller();
    if !is_creature(ctx.world, caller) {
        return;
    }
    match Skill::from_number(skill) {
        Some(Skill::Security) => {
            order(ctx, caller, Deed::Unlock { tool: tool.is_valid().then_some((tool, 0)) }, target);
        }
        Some(Skill::Stealth) => stealth::toggle(ctx, caller),
        Some(Skill::Demolitions) => trap::use_skill(ctx, caller, way, target),
        skill => ke_log::debug!("nobody uses {skill:?} yet"),
    }
}

/// The deeds that scripts have numbers for. The original knows a fifth one, a power that opens locks, which no class can
/// learn.
mod by_number {
    pub const OPEN: i32 = 0;
    pub const UNLOCK: i32 = 1;
    pub const BASH: i32 = 2;
    pub const IGNORE: i32 = 3;
}

/// Whether the creature that runs the script could do this with a door or a placeable (K1 0x00539940, K2 0x0067fa20).
fn is_possible(ctx: &mut Ctx<'_>, kind: ObjectType, thing: ObjectId, action: i32) -> bool {
    let (caller, thing) = (ctx.caller(), ctx.world.objects.get(thing).filter(|thing| thing.object_type() == kind));
    let Some((thing, lock)) = thing.and_then(|thing| Some((thing, thing.lock()?))) else { return false };
    if !is_creature(ctx.world, caller) || thing.door().is_some_and(|door| door.fixed) {
        return false;
    }
    match action {
        by_number::OPEN => {
            // A box that was never opened isn't shut either.
            let is_shut = thing.door().is_some_and(|door| door.goal() == Leaf::Closed)
                || thing.placeable().is_some_and(|placeable| placeable.pose == Pose::Closed);
            is_shut && !lock.locked
        }
        by_number::UNLOCK => {
            let rank = by_rules(ctx.world, ctx.content, caller, |creature| creature.skill(Skill::Security, None));
            let can_open = |rank: i32| rank > 0 && rank + 20 >= lock.difficulty(ctx.world, ctx.content).into();
            lock.locked && !lock.key_required && rank.is_some_and(can_open)
        }
        by_number::BASH => !thing.plot,
        by_number::IGNORE => true,
        _ => false,
    }
}

/// Lets a creature do something with a door or a placeable before everything else it has to do (K1 0x00530360).
fn act(ctx: &mut Ctx<'_>, usual: Deed, thing: ObjectId, action: i32) {
    let caller = ctx.caller();
    if !is_creature(ctx.world, caller) || !ctx.world.objects.contains(thing) {
        return;
    }
    match action {
        by_number::OPEN => put_first(ctx.world, caller, Task::new(usual, thing).at(Stage::New)),
        by_number::UNLOCK => {
            put_first(ctx.world, caller, Task::new(usual, thing).at(Stage::New));
            put_first(ctx.world, caller, Task::new(Deed::Unlock { tool: None }, thing).at(Stage::New));
        }
        by_number::BASH => combat::order_attack(ctx, caller, Assault::on(thing)),
        _ => {}
    }
}

impl Task {
    /// The number of the action that scripts take it for (K1 0x0057a2b0).
    pub(crate) fn action(self) -> i32 {
        match self.deed {
            Deed::Open => 5,
            Deed::Close => 6,
            Deed::Unlock { .. } => 13,
            Deed::Lock => 14,
            Deed::Use => 15,
            // K2 0x005d7220.
            Deed::CutOpen => 40,
        }
    }
}

/// Works on such a task. It is over at once; what has to come first is put before it, and then it comes again.
pub(crate) fn work(ctx: &mut Ctx<'_>, id: ObjectId, task: Task) {
    if combat::is_out(ctx.world, id) || !ctx.world.objects.contains(task.thing) {
        return;
    }
    match task.deed {
        Deed::Open => open(ctx, id, task),
        Deed::Close => close(ctx, id, task),
        Deed::Lock => lock(ctx, id, task),
        Deed::Unlock { tool } => unlock(ctx, id, task, tool),
        Deed::CutOpen => cut_open(ctx, id, task),
        Deed::Use => interact(ctx, id, task),
    }
}

/// K1 0x0057d490, K2 0x005db0a0.
fn open(ctx: &mut Ctx<'_>, id: ObjectId, task: Task) {
    let thing = task.thing;
    if is_creature(ctx.world, id) {
        let Some(door) = door(ctx.world, thing) else { return };
        if door.goal() != Leaf::Closed {
            return;
        }
        if !reach::is_there(ctx.world, ctx.content, id, thing, 0.0) {
            // Before some locked doors it stops for a moment.
            let stops = door.lock.locked && reach::flag(ctx.content, "genericdoors", door.appearance, "preciseuse");
            let first = [task::Task::FaceObject(thing), task::Task::Wait(PAUSE)];
            let first = if stops { first.as_slice() } else { &[] };
            return approach(ctx, id, task, |walk| walk.at(Gait::Run), first);
        }
        if !turn_key(ctx, id, thing, false) {
            return touch(ctx.world, id, thing, Touch::FailedToOpen);
        }
        movement::face(ctx.world, id, thing);
    }
    move_door(ctx.world, id, thing, What::Open);
}

/// K1 0x0057bbf0.
fn close(ctx: &mut Ctx<'_>, id: ObjectId, task: Task) {
    if is_creature(ctx.world, id) {
        if lock_of(ctx.world, task.thing).is_none() {
            return;
        }
        if !reach::is_there(ctx.world, ctx.content, id, task.thing, 0.0) {
            return approach(ctx, id, task, |walk| walk, &[]);
        }
        movement::face(ctx.world, id, task.thing);
    }
    move_door(ctx.world, id, task.thing, What::Close);
}

fn move_door(world: &mut World, id: ObjectId, thing: ObjectId, what: What) {
    world.events.post(Event { due: world.clock.now(), caller: id, target: thing, what });
    put_first(world, id, task::Task::Wait(PAUSE));
}

/// K1 0x0057bec0.
fn lock(ctx: &mut Ctx<'_>, id: ObjectId, task: Task) {
    let thing = task.thing;
    let is_creature = is_creature(ctx.world, id);
    if is_creature {
        if !reach::is_there(ctx.world, ctx.content, id, thing, 0.0) {
            return approach(ctx, id, task, |walk| walk.at(Gait::Run).toward(thing), &[task::Task::FaceObject(thing)]);
        }
        if task.stage != Stage::Done {
            return work_on_lock(ctx.world, id, task);
        }
        if turn_key(ctx, id, thing, true) {
            return;
        }
    }
    let Some(lock) = lock_of(ctx.world, thing).filter(|lock| !lock.locked) else { return };
    if lock.key_required {
        touch(ctx.world, id, thing, Touch::FailedToOpen);
        return tell(ctx.world, ctx.content, id, KEY_NEEDED, &[]);
    }
    let difficulty = lock.close_dc.into();
    let test = is_creature.then(|| security(ctx, id, difficulty, 0, None));
    // Other objects than creatures can only lock themselves.
    if test.map_or(thing == id, |test| test.outcome == Outcome::Success) {
        if let Some(lock) = lock_mut(ctx.world, thing) {
            lock.locked = true;
        }
        touch(ctx.world, id, thing, Touch::Locked);
    }
    if let Some(test) = test {
        tell_test(ctx.world, ctx.content, id, thing, test);
    }
}

/// K1 0x0057d9d0, K2 0x005db8f0.
fn unlock(ctx: &mut Ctx<'_>, id: ObjectId, task: Task, tool: Option<(ObjectId, u32)>) {
    let thing = task.thing;
    let is_creature = is_creature(ctx.world, id);
    if is_creature {
        if !reach::is_there(ctx.world, ctx.content, id, thing, 0.0) {
            return approach(ctx, id, task, |walk| walk.at(Gait::Run).toward(thing), &[task::Task::FaceObject(thing)]);
        }
        match task.stage {
            Stage::New => {
                put_first(ctx.world, id, task.at(Stage::Ready));
                put_first(ctx.world, id, task::Task::FaceObject(thing));
                return call_out(ctx, id, Call::Unlocks);
            }
            Stage::Ready => {
                movement::face(ctx.world, id, thing);
                return work_on_lock(ctx.world, id, task);
            }
            Stage::Done => {}
        }
        if turn_key(ctx, id, thing, false) {
            if door(ctx.world, thing).is_some() {
                door::open(ctx, thing, id);
            } else {
                put_first(ctx.world, id, Task::new(Deed::Use, thing).at(Stage::New));
            }
            return;
        }
    }
    let Some(lock) = lock_of(ctx.world, thing).filter(|lock| lock.locked) else { return };
    if lock.key_required {
        touch(ctx.world, id, thing, Touch::FailedToOpen);
        tell(ctx.world, ctx.content, id, KEY_NEEDED, &[]);
        if is_creature {
            let test =
                Test { deed: SECURITY, skill: SECURITY, roll: 0, rank: 0, difficulty: 0, outcome: Outcome::Impossible };
            tell_test(ctx.world, ctx.content, id, thing, test);
            combat::call(ctx, id, Call::FailsToUnlock);
        }
        return;
    }
    let difficulty = lock.difficulty(ctx.world, ctx.content).into();
    let test = is_creature.then(|| {
        let bonus = tool.map_or(0, |tool| bonus(ctx.world, tool));
        security(ctx, id, difficulty, bonus, Some(IMPOSSIBLE))
    });
    let is_k2 = ctx.content.game() == Game::K2;
    // Other objects than creatures can only unlock themselves.
    if test.map_or(thing == id, |test| test.outcome == Outcome::Success) {
        if let Some(lock) = lock_mut(ctx.world, thing) {
            lock.locked = false;
        }
        if door(ctx.world, thing).is_some() {
            door::open(ctx, thing, id);
        } else if ctx.world.party.leader() == id || ctx.world.party.player == id {
            put_first(ctx.world, id, Task::new(Deed::Use, thing).at(Stage::New));
        }
        if is_k2 {
            touch(ctx.world, id, thing, Touch::Unlocked);
            learn_from_lock(ctx.world, ctx.content, id, difficulty);
        }
        call_out(ctx, id, Call::HasUnlocked);
    } else {
        combat::call(ctx, id, Call::FailsToUnlock);
        if is_k2 {
            touch(ctx.world, id, thing, Touch::FailedToUnlock);
        }
    }
    if let Some(test) = test {
        tell_test(ctx.world, ctx.content, id, thing, test);
    }
    if let Some((tool, _)) = tool.filter(|(tool, _)| item::belongings(ctx.world, id).any(|own| own == *tool)) {
        item::use_up(ctx.world, tool);
    }
}

/// Who picks a lock for the party of K2 teaches all of it something, by the level of the player's character and more with a hard
/// lock (0x005db8f0).
fn learn_from_lock(world: &mut World, content: &Content, id: ObjectId, difficulty: i32) {
    let player = world.objects.get(world.party.player).and_then(Object::creature);
    let Some(level) = player.map(|player| i32::from(player.sheet.level())).filter(|_| world.party.contains(id)) else {
        return;
    };
    growth::distribute(world, content, level * if difficulty < level + 20 { 5 } else { 10 });
}

/// K2 0x005dec20. It takes no skill, and any lock gives way.
fn cut_open(ctx: &mut Ctx<'_>, id: ObjectId, task: Task) {
    let thing = task.thing;
    if !is_creature(ctx.world, id) || door(ctx.world, thing).is_none() {
        return;
    }
    animation::set_ready(ctx.world, ctx.content, id, true);
    if !reach::is_there(ctx.world, ctx.content, id, thing, 0.0) {
        return approach(ctx, id, task, |walk| walk.at(Gait::Run).toward(thing), &[task::Task::FaceObject(thing)]);
    }
    match task.stage {
        Stage::New => {
            put_first(ctx.world, id, task.at(Stage::Ready));
            return put_first(ctx.world, id, task::Task::FaceObject(thing));
        }
        Stage::Ready => {
            movement::face(ctx.world, id, thing);
            put_first(ctx.world, id, task.at(Stage::Done));
            let cut = animation::Task { seconds: 2.0, ..animation::Task::new(Animation::CUT_DOOR) };
            return put_first(ctx.world, id, task::Task::Animate(cut));
        }
        Stage::Done => {}
    }
    let Some(lock) = lock_mut(ctx.world, thing).filter(|lock| lock.locked) else {
        return tell(ctx.world, ctx.content, id, NOT_LOCKED, &[]);
    };
    lock.locked = false;
    door::open(ctx, thing, id);
    touch(ctx.world, id, thing, Touch::Unlocked);
    call_out(ctx, id, Call::HasUnlocked);
}

/// K1 0x0057e8c0.
fn interact(ctx: &mut Ctx<'_>, id: ObjectId, task: Task) {
    let thing = task.thing;
    if ctx.world.dialogue.is_active() && ctx.world.party.contains(id) {
        return;
    }
    if is_creature(ctx.world, id) && !reach::is_there(ctx.world, ctx.content, id, thing, 0.0) {
        let first = [task::Task::FaceObject(thing), task::Task::Wait(PAUSE)];
        return approach(ctx, id, task, |walk| walk.at(Gait::Run).toward(thing), &first);
    }
    movement::face(ctx.world, id, thing);
    let Some(object) = ctx.world.objects.get(thing) else { return };
    let Some(placeable) = object.placeable().filter(|placeable| placeable.usable) else { return };
    let (place, appearance) = (object.position(), placeable.appearance);
    if placeable.contents.is_container {
        if placeable.lock.locked && !turn_key(ctx, id, thing, false) {
            say_locked(ctx, id, thing);
        } else if ctx.world.party.leader() != id {
            Noise::Opened.play(ctx.content, "placeables", appearance, place, ctx.output);
        } else if task.stage != Stage::Done {
            return lift_lid(ctx, id, task);
        } else {
            item::open(ctx, thing, id);
        }
    }
    touch(ctx.world, id, thing, Touch::Used);
}

/// The lid of a box opens before the player looks into it, for as long as that takes.
fn lift_lid(ctx: &mut Ctx<'_>, id: ObjectId, task: Task) {
    let Some(object) = ctx.world.objects.get_mut(task.thing) else { return };
    let millis = animation::millis(ctx.content, object, Animation::LID_OPENS);
    let place = object.position();
    let Some(placeable) = object.placeable_mut().filter(|placeable| !placeable.contents.is_open) else { return };
    placeable.pose = Pose::Open;
    Noise::Opened.play(ctx.content, "placeables", placeable.appearance, place, ctx.output);
    put_first(ctx.world, id, task.at(Stage::Done));
    put_first(ctx.world, id, task::Task::Wait(millis.into()));
}

/// Lets a creature go to a thing first, do something else there, and then go on with its task.
fn approach(ctx: &mut Ctx<'_>, id: ObjectId, task: Task, how: impl FnOnce(Walk) -> Walk, then: &[task::Task]) {
    let Some(Reach { place, range }) = Reach::of(ctx.world, ctx.content, id, task.thing) else { return };
    put_first(ctx.world, id, task.at(task.stage));
    for task in then.iter().rev() {
        put_first(ctx.world, id, task.clone());
    }
    put_first(ctx.world, id, task::Task::Walk(how(Walk::to(place).within(range))));
}

/// A creature works on a lock for a second and a half.
fn work_on_lock(world: &mut World, id: ObjectId, task: Task) {
    let is_door = door(world, task.thing).is_some();
    let animation = if is_door { Animation::UNLOCK_DOOR } else { Animation::UNLOCK_CONTAINER };
    put_first(world, id, task.at(Stage::Done));
    let work = animation::Task { seconds: 1.5, ..animation::Task::new(animation) };
    put_first(world, id, task::Task::Animate(work));
}

/// Whether a lock is as it should be, or becomes so because a creature has the key (K1 0x004f0b20, K2 0x0056ceb0).
fn turn_key(ctx: &mut Ctx<'_>, id: ObjectId, thing: ObjectId, locked: bool) -> bool {
    let Some(lock) = lock_of(ctx.world, thing) else { return false };
    if lock.locked == locked {
        return true;
    }
    let uses_up_key = lock.uses_up_key;
    let key = Some(lock.key.as_bytes()).filter(|key| !key.is_empty()).and_then(|key| item::find(ctx.world, id, key));
    let Some(key) = key else { return false };
    if uses_up_key {
        item::use_up(ctx.world, key);
    }
    if let Some(lock) = lock_mut(ctx.world, thing) {
        lock.locked = locked;
    }
    tell(ctx.world, ctx.content, id, KEY_USED, &[]);
    true
}

/// A creature says what it is doing. In K2 it mostly doesn't.
fn call_out(ctx: &mut Ctx<'_>, id: ObjectId, what: Call) {
    if ctx.content.game() == Game::K1 || ctx.world.random.combat.below(100) < 20 {
        combat::call(ctx, id, what);
    }
}

/// Tests a creature's skill with a lock. When it doesn't fight, it takes its time and gets the best roll. If that isn't
/// enough either, a lock from the difficulty `impossible` on is called so.
fn security(ctx: &mut Ctx<'_>, id: ObjectId, difficulty: i32, bonus: i32, impossible: Option<i32>) -> Test {
    let rank =
        by_rules(ctx.world, ctx.content, id, |creature| creature.skill(Skill::Security, None)).unwrap_or(0) + bonus;
    let is_fighting = combat::state(&ctx.world.objects, id).is_some_and(|state| state.is_alert());
    let roll = if is_fighting { ctx.world.random.combat.dice(1, 20) } else { 20 };
    let difficulty = difficulty.max(1);
    let outcome = if roll + rank >= difficulty {
        Outcome::Success
    } else if is_fighting {
        Outcome::Failure
    } else if impossible.is_some_and(|impossible| difficulty >= impossible) {
        Outcome::Impossible
    } else {
        Outcome::TooHard
    };
    Test { deed: SECURITY, skill: SECURITY, roll, rank, difficulty, outcome }
}

/// What a tool adds to the skill.
fn bonus(world: &World, (tool, property): (ObjectId, u32)) -> i32 {
    let tool = world.objects.get(tool).and_then(Object::item);
    let property = tool.and_then(|tool| tool.active().nth(property as usize));
    property.map_or(0, |property| property.what.cost_value.into())
}

fn is_creature(world: &World, id: ObjectId) -> bool {
    world.objects.get(id).is_some_and(|object| object.creature().is_some())
}

fn door(world: &World, id: ObjectId) -> Option<&Door> {
    world.objects.get(id)?.door()
}

fn lock_of(world: &World, id: ObjectId) -> Option<&Lock> {
    world.objects.get(id)?.lock()
}

fn lock_mut(world: &mut World, id: ObjectId) -> Option<&mut Lock> {
    world.objects.get_mut(id)?.lock_mut()
}

fn touch(world: &mut World, by: ObjectId, thing: ObjectId, touch: Touch) {
    world.events.signal(world.clock.now(), by, thing, Signal::Touched(touch));
}

fn put_first(world: &mut World, id: ObjectId, task: task::Task) {
    if let Some(object) = world.objects.get_mut(id) {
        object.tasks.push_front(task);
    }
}
