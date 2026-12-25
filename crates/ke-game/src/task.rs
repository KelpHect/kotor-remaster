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
use crate::effect;
use crate::item;
use crate::movement::{self, Walk};
use crate::object::handling;
use crate::power;
use crate::script::{Ctx, Table};
use crate::trap;
use crate::world::World;

/// The tasks of an object, the next one first.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Tasks {
    waiting: VecDeque<Entry>,
    /// When the task at the front was first worked on.
    begun: Option<Time>,
    /// The number of the last group.
    last_group: u32,
    /// The group of the task that is at work and out of the queue.
    at_work: Option<u32>,
}

/// A task and its group. What one action of a script asks for can take several tasks, and those that a task puts before
/// itself belong to it, too.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "TaskEntry")]
struct Entry {
    task: Task,
    group: u32,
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
    /// Get somewhere in another way, or away from somewhere.
    Move(movement::Order),
    /// Do something for a conversation.
    Dialogue(dialogue::Order),
    /// Do something in a fight.
    Combat(combat::Order),
    /// Do something with a door or a placeable.
    Handle(handling::Task),
    /// Do something with a mine.
    Mine(trap::Order),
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
        self.last_group += 1;
        self.push_along(task);
    }

    /// Adds a task behind the others that belongs to the one that was added last.
    pub(crate) fn push_along(&mut self, task: Task) {
        self.waiting.push_back(Entry { task, group: self.last_group });
    }

    /// Takes away the next tasks for as long as they are such ones.
    pub(crate) fn leave_out(&mut self, is_one: impl Fn(&Task) -> bool) {
        while self.waiting.front().is_some_and(|entry| is_one(&entry.task)) {
            self.waiting.pop_front();
        }
    }

    /// Puts a task in the place of the first one for which `is_old` holds, or behind the others when there is none.
    pub(crate) fn replace_or_push(&mut self, is_old: impl Fn(&Task) -> bool, task: Task) {
        match self.waiting.iter_mut().find(|entry| is_old(&entry.task)) {
            Some(old) => old.task = task,
            None => self.push(task),
        }
    }

    /// Keeps only the tasks for which `keep` holds.
    pub fn retain(&mut self, mut keep: impl FnMut(&Task) -> bool) {
        self.waiting.retain(|entry| keep(&entry.task));
    }

    /// Adds a task in front of the others. A task that needs something else done first puts itself back with this, and then
    /// the other one before it. The new task belongs to the one that is at work.
    pub fn push_front(&mut self, task: Task) {
        let Some(group) = self.at_work else { return self.interrupt_with(task) };
        self.waiting.push_front(Entry { task, group });
        self.begun = None;
    }

    /// Adds a task in front of the others that has nothing to do with them.
    pub(crate) fn interrupt_with(&mut self, task: Task) {
        self.last_group += 1;
        self.waiting.push_front(Entry { task, group: self.last_group });
        self.begun = None;
    }

    /// Adds a task in front of the others that belongs to the next one.
    pub(crate) fn help_first(&mut self, task: Task) {
        let group = self.waiting.front().map_or(self.last_group, |first| first.group);
        self.waiting.push_front(Entry { task, group });
        self.begun = None;
    }

    /// Takes the next task away, because it is over.
    pub(crate) fn end_first(&mut self) {
        self.waiting.pop_front();
        self.begun = None;
    }

    /// Takes all tasks away. Whoever waits for them isn't told; [`clear`] does that.
    pub fn clear(&mut self) {
        self.waiting.clear();
        self.begun = None;
    }

    /// Whether there is nothing to do.
    pub fn is_empty(&self) -> bool {
        self.waiting.is_empty()
    }

    /// The tasks, the next one first.
    pub fn waiting(&self) -> impl ExactSizeIterator<Item = &Task> {
        self.waiting.iter().map(|entry| &entry.task)
    }

    /// The tasks with the numbers of their groups.
    pub(crate) fn with_groups(&self) -> impl Iterator<Item = (&Task, u32)> {
        self.waiting.iter().map(|entry| (&entry.task, entry.group))
    }

    /// What scripts take the object to be busy with: the last task of the first group that has a number for them
    /// (K1 0x00549040).
    pub(crate) fn action(&self) -> i32 {
        const NOTHING_TO_DO: i32 = 65534;
        const UNKNOWN: i32 = 65535;
        let Some(first) = self.waiting.front() else { return NOTHING_TO_DO };
        let group = self.waiting.iter().take_while(|entry| entry.group == first.group);
        group.filter_map(|entry| entry.task.action()).last().unwrap_or(UNKNOWN)
    }
}

impl Task {
    /// The number that scripts know it by. Few have one (K1 0x0057a240, 0x0057a2b0).
    fn action(&self) -> Option<i32> {
        match self {
            Self::Walk(_) => Some(0),
            Self::Wait(_) => Some(36),
            Self::Item(order) => order.action(),
            Self::Move(order) => order.action(),
            Self::Combat(order) => order.action(),
            Self::Dialogue(order) => order.action(),
            Self::Power(order) => order.action(),
            Self::Handle(task) => Some(task.action()),
            Self::Mine(order) => Some(order.action()),
            Self::Do(_) | Self::Sound(_) | Self::Animate(_) | Self::FaceObject(_) => None,
        }
    }
}

/// Takes all tasks of an object away, and its attacks, unless it isn't commandable. What the tasks would have done for
/// others counts as done (K1 0x004ccd80).
pub fn clear(world: &mut World, id: ObjectId) {
    if world.objects.get(id).is_some_and(|object| object.commandable) {
        drop_all(world, id);
        combat::forget_attacks(world, id);
        movement::begin_anew(world, id);
    }
}

fn drop_all(world: &mut World, id: ObjectId) {
    let Some(object) = world.objects.get_mut(id) else { return };
    object.tasks.begun = None;
    for entry in std::mem::take(&mut object.tasks.waiting) {
        match entry.task {
            Task::Dialogue(order) => dialogue::dropped(world, id, &order),
            Task::Do(_) | Task::Wait(_) | Task::Sound(_) | Task::Animate(_) | Task::Item(_) => {}
            Task::Walk(_) | Task::Move(_) | Task::FaceObject(_) => {}
            Task::Combat(_) | Task::Handle(_) | Task::Power(_) | Task::Mine(_) => {}
        }
    }
}

/// How many tasks can wait. The original takes them all away when there are more.
const MOST: usize = 500;

/// Works on the tasks of an object until one of them takes longer than this turn, and sees to it that neither they nor its
/// effects become too many (K1 0x0057f4a0).
pub(crate) fn work(ctx: &mut Ctx<'_>, id: ObjectId) {
    go_on(ctx, id);
    if ctx.world.objects.get(id).is_some_and(|object| object.tasks.waiting.len() > MOST) {
        drop_all(ctx.world, id);
    }
    effect::thin_out(ctx, id);
}

/// Works on one task after the other.
///
/// The original also stops when it has spent a millisecond on one object. For some pieces of scripts that is the only end:
/// they ask for themselves again without waiting, like one of `k_ptar_alien_ud` in K1 while nobody talks, or after a task
/// that ends at once because it can't be done. Here such a piece runs once in a turn.
fn go_on(ctx: &mut Ctx<'_>, id: ObjectId) {
    let now = ctx.world.clock.now();
    if let Some(object) = ctx.world.objects.get_mut(id).filter(|object| object.tasks.is_empty()) {
        movement::rest(object);
        combat::forget_targets(ctx.world, id);
        return;
    }
    let mut pieces: Vec<Continuation> = Vec::new();
    loop {
        let Some(object) = ctx.world.objects.get_mut(id) else { return };
        if let Some(Entry { task: Task::Do(piece), .. }) = object.tasks.waiting.front() {
            if pieces.contains(piece) {
                return;
            }
            pieces.push(piece.clone());
        }
        // The task is out of the queue while it runs. What its script adds or clears doesn't touch it.
        let Some(Entry { mut task, group }) = object.tasks.waiting.pop_front() else { return };
        object.tasks.at_work = Some(group);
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
            Task::Item(order) => item::work(ctx, id, order, begun),
            Task::Walk(walk) => movement::work(ctx, id, walk, begun),
            Task::FaceObject(object) => {
                movement::face(ctx.world, id, *object);
                Progress::Over
            }
            Task::Move(order) => movement::obey(ctx, id, order),
            Task::Dialogue(order) => dialogue::work(ctx, id, order),
            Task::Combat(order) => combat::work(ctx, id, order),
            Task::Handle(task) => {
                handling::work(ctx, id, *task);
                Progress::Over
            }
            Task::Mine(order) => {
                trap::work(ctx, id, *order);
                Progress::Over
            }
            Task::Power(order) => power::work(ctx, id, order, begun),
        };
        let Some(object) = ctx.world.objects.get_mut(id) else { return };
        object.tasks.at_work = None;
        match progress {
            Progress::Over => object.tasks.begun = None,
            Progress::Last => {
                object.tasks.begun = None;
                return;
            }
            Progress::Later => object.tasks.waiting.push_back(Entry { task, group }),
            Progress::Going => {
                object.tasks.waiting.push_front(Entry { task, group });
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
