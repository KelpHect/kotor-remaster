//! What an object does one after the other.
//!
//! Scripts call these entries actions: `ActionWait` adds one, `ClearAllActions` takes them away. Here they are tasks,
//! because `ke_script::Action` is a function that scripts call.

use std::collections::VecDeque;

use ke_formats::ResRef;
use ke_frame::{ObjectId, Sound, SoundEvent, SoundGroup};
use ke_reflect::Reflect;
use ke_script::{Action, Continuation, Text};

use crate::animation;
use crate::clock::Time;
use crate::combat;
use crate::dialogue;
use crate::item;
use crate::movement::{self, Walk};
use crate::object::handling;
use crate::power;
use crate::script::{Ctx, Table};
use crate::world::World;

/// The tasks of an object, the next one first.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Tasks {
    waiting: VecDeque<Task>,
    /// When the task at the front was first worked on.
    begun: Option<Time>,
}

/// Something an object can be busy with.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub enum Task {
    /// Run a piece of a script: `ActionDoCommand`.
    Do(Continuation),
    /// Do nothing for some milliseconds: `ActionWait`.
    Wait(u64),
    /// Let a sound be heard: `PlaySound`.
    Sound(ResRef),
    /// Do something with the body for as long as it takes: `ActionPlayAnimation`.
    Animate(animation::Task),
    /// Do something with an item.
    Item(item::Order),
    /// Go somewhere.
    Walk(Walk),
    /// Turn to an object.
    FaceObject(ObjectId),
    /// Do something for a conversation.
    Dialogue(dialogue::Order),
    /// Do something in a fight.
    Combat(combat::Order),
    /// Do something with a door or a placeable.
    Handle(handling::Task),
    /// Cast a power.
    Power(power::Order),
}

/// How far a task got in one turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Progress {
    /// It is over, done or not. The next one follows at once.
    Over,
    /// It is over, and so is the turn (K1 0x0057f4a0 after walks and jumps).
    Last,
    /// It goes on in the next turn.
    Going,
    /// It goes on after all the others.
    Later,
}

impl Tasks {
    /// Adds a task behind the others.
    pub fn push(&mut self, task: Task) {
        self.waiting.push_back(task);
    }

    /// Takes away the next tasks for as long as they are such ones.
    pub(crate) fn leave_out(&mut self, is_one: impl Fn(&Task) -> bool) {
        while self.waiting.front().is_some_and(&is_one) {
            self.waiting.pop_front();
        }
    }

    /// Puts a task in the place of the first one for which `is_old` holds, or behind the others when there is none.
    pub(crate) fn replace_or_push(&mut self, is_old: impl Fn(&Task) -> bool, task: Task) {
        match self.waiting.iter_mut().find(|task| is_old(task)) {
            Some(old) => *old = task,
            None => self.push(task),
        }
    }

    /// Adds a task in front of the others. A task that needs something else done first puts itself back with this, and then
    /// the other one before it.
    pub fn push_front(&mut self, task: Task) {
        self.waiting.push_front(task);
        self.begun = None;
    }

    /// Takes the next task away, because it is over.
    pub(crate) fn end_first(&mut self) {
        self.waiting.pop_front();
        self.begun = None;
    }

    /// Takes all tasks away. Whoever waits for them isn't told; [`clear`] does that.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Whether there is nothing to do.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// Takes away all tasks except those that `keep` says yes to.
    pub fn retain(&mut self, keep: impl FnMut(&Task) -> bool) {
        self.waiting.retain(keep);
    }

    /// The tasks, the next one first.
    pub fn waiting(&self) -> impl ExactSizeIterator<Item = &Task> {
        self.waiting.iter()
    }
}

/// Takes all tasks of an object away, and its attacks, unless it isn't commandable. What the tasks would have done for
/// others counts as done (K1 0x004ccd80).
pub fn clear(world: &mut World, id: ObjectId) {
    let Some(object) = world.objects.get_mut(id).filter(|object| object.commandable) else { return };
    for task in std::mem::take(&mut object.tasks).waiting {
        match task {
            Task::Dialogue(order) => dialogue::dropped(world, id, &order),
            Task::Do(_) | Task::Wait(_) | Task::Sound(_) | Task::Animate(_) | Task::Item(_) => {}
            Task::Walk(_) | Task::FaceObject(_) | Task::Combat(_) | Task::Handle(_) | Task::Power(_) => {}
        }
    }
    combat::forget_attacks(world, id);
}

/// How many tasks an object may end in one turn. The original gives each object a millisecond instead, and some scripts need
/// that: they add a task again each time it ends, which it does at once when it can't be done, or do nothing but add
/// themselves again while somebody talks. No list that ends by itself is as long as this in the games.
const LIMIT: usize = 32;

/// Works on the tasks of an object until one of them takes longer than this turn (K1 0x0057f4a0).
pub(crate) fn work(ctx: &mut Ctx<'_>, id: ObjectId) {
    let now = ctx.world.clock.now();
    if let Some(object) = ctx.world.objects.get_mut(id).filter(|object| object.tasks.is_empty()) {
        movement::rest(object);
        combat::forget_targets(ctx.world, id);
        return;
    }
    for _ in 0..LIMIT {
        // The task is out of the queue while it runs. What its script adds or clears doesn't touch it.
        let Some(object) = ctx.world.objects.get_mut(id) else { return };
        let Some(mut task) = object.tasks.waiting.pop_front() else { return };
        let (begun, place) = (*object.tasks.begun.get_or_insert(now), object.position());
        let progress = match &mut task {
            _ if ctx.world.is_dead(id) => Progress::Over,
            Task::Do(piece) => {
                ctx.resume(piece.clone(), id);
                Progress::Over
            }
            Task::Wait(millis) => {
                if now.since(begun) < *millis {
                    Progress::Going
                } else {
                    Progress::Over
                }
            }
            Task::Sound(name) => {
                ctx.output.sounds.push(SoundEvent::Play(Sound {
                    name: *name,
                    group: SoundGroup::Scripted,
                    place: Some(place),
                    volume: 127,
                    reach: None,
                    variance: None,
                }));
                Progress::Over
            }
            Task::Animate(own) => animation::work(ctx, id, own, begun),
            Task::Item(order) => item::work(ctx, id, order),
            Task::Walk(walk) => movement::work(ctx, id, walk, begun),
            Task::FaceObject(object) => {
                movement::face(ctx.world, id, *object);
                Progress::Over
            }
            Task::Dialogue(order) => dialogue::work(ctx, id, order),
            Task::Combat(order) => combat::work(ctx, id, order),
            Task::Handle(task) => {
                handling::work(ctx, id, *task);
                Progress::Over
            }
            Task::Power(order) => power::work(ctx, id, order, begun),
        };
        let Some(object) = ctx.world.objects.get_mut(id) else { return };
        match progress {
            Progress::Over => object.tasks.begun = None,
            Progress::Last => {
                object.tasks.begun = None;
                return;
            }
            Progress::Later => object.tasks.waiting.push_back(task),
            Progress::Going => {
                object.tasks.waiting.push_front(task);
                return;
            }
        }
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::ActionDoCommand, action_do_command);
    table.add(Action::ActionWait, action_wait);
    table.add(Action::PlaySound, play_sound);
    table.add(Action::ClearAllActions, |ctx: &mut Ctx<'_>| clear(ctx.world, ctx.caller()));
    table.add(Action::SetCommandable, set_commandable);
    table.add(Action::GetCommandable, get_commandable);
}

/// The object that runs the script, when it takes tasks. Few actions ask, so a script can still add some to an object
/// that isn't commandable.
fn action_do_command(ctx: &mut Ctx<'_>, piece: Continuation) {
    let caller = ctx.caller();
    if let Some(object) = ctx.world.objects.get_mut(caller) {
        object.tasks.push(Task::Do(piece));
    }
}

/// K1 0x00545800.
fn action_wait(ctx: &mut Ctx<'_>, seconds: f32) {
    let caller = ctx.caller();
    if let Some(object) = ctx.world.objects.get_mut(caller).filter(|object| object.commandable) {
        object.tasks.push(Task::Wait(u64::from((seconds * 1000.0) as u32)));
    }
}

/// Although its name doesn't say so, the sound waits for the tasks before it (K1 0x00541170).
fn play_sound(ctx: &mut Ctx<'_>, name: Text) {
    let caller = ctx.caller();
    let object = ctx.world.objects.get_mut(caller).filter(|object| object.commandable);
    if let (Some(object), Some(name)) = (object, ResRef::from_bytes(name.as_bytes())) {
        object.tasks.push(Task::Sound(name));
    }
}

fn set_commandable(ctx: &mut Ctx<'_>, commandable: bool, target: ObjectId) {
    if let Some(object) = ctx.world.objects.get_mut(target) {
        object.commandable = commandable;
    }
}

fn get_commandable(ctx: &mut Ctx<'_>, target: ObjectId) -> bool {
    ctx.world.objects.get(target).is_some_and(|object| object.commandable)
}
