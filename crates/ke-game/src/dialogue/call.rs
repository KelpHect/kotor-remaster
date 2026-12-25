//! How a conversation begins: somebody calls another one, and its script answers.

use ke_formats::{Game, ResRef};
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_script::Text;

use super::speech::{self, Volume};
use super::{set_idle, talk};
use crate::cinema::{self, Fade};
use crate::combat;
use crate::event::Signal;
use crate::movement::{self, Gait, Walk};
use crate::object::reach::{self, Reach};
use crate::object::{Hook, Object};
use crate::party;
use crate::script::Ctx;
use crate::task::{self, Progress, Task};
use crate::world::World;

/// Something an object does in its turn for a conversation.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "DialogueOrder")]
pub enum Order {
    /// Call somebody to talk: `ActionStartConversation`.
    Start(Start),
    /// Let the conversation go on that a script held up: `ActionResumeConversation`.
    Resume,
    /// Say something: `ActionSpeakString`.
    Say(Text, Volume),
    /// Say a text of the game in a bubble: `ActionBarkString`.
    Bark(i32),
}

impl Order {
    /// The number that scripts know it by.
    pub(crate) fn action(&self) -> Option<i32> {
        matches!(self, Self::Start(_)).then_some(7)
    }
}

/// Whom to call, and for what.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "DialogueStart")]
pub struct Start {
    /// Whom.
    pub target: ObjectId,
    /// The conversation. Without one it is that of the one who is called.
    pub file: Text,
    /// Whether nobody else takes part.
    pub private: bool,
    /// Whether it is called from wherever the caller stands.
    pub from_afar: bool,
    /// Whether the caller has walked half of the way already.
    pub has_walked: bool,
    /// The companion who led the party, when the player's character steps in for it.
    pub stand_in: ObjectId,
}

impl Start {
    /// Calls somebody.
    pub fn new(target: ObjectId, file: Text) -> Self {
        Self { target, file, private: false, from_afar: false, has_walked: false, stand_in: ObjectId::INVALID }
    }
}

/// What an object hears when somebody calls it to talk, or says something that it listens for.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "DialogueCall")]
pub struct Call {
    /// Who: `GetLastSpeaker`.
    pub speaker: ObjectId,
    /// The number of the pattern that the words fit, or -1 when it is called to talk: `GetListenPatternNumber`.
    pub pattern: i32,
    /// The pieces of the words that the parts of the pattern stand for: `GetMatchedSubstring`.
    pub parts: Vec<Text>,
    /// The conversation.
    pub file: Text,
    /// Whether nobody else takes part.
    pub private: bool,
    /// See [`Start::from_afar`].
    pub from_afar: bool,
}

/// Does what an order says.
pub(crate) fn work(ctx: &mut Ctx<'_>, id: ObjectId, order: &Order) -> Progress {
    match order {
        Order::Start(start) => return call(ctx, id, start),
        Order::Resume => talk::resume(ctx.world, id),
        Order::Say(words, volume) => speech::say(ctx, id, words, *volume),
        Order::Bark(number) => speech::bark_text(ctx, id, *number),
    }
    Progress::Over
}

/// An order is taken away before its turn. Nobody waits any more for what it would have done (K1 0x004fab00).
pub(crate) fn dropped(world: &mut World, id: ObjectId, order: &Order) {
    match order {
        Order::Start(_) => set_idle(world),
        Order::Resume => talk::resume(world, id),
        Order::Say(..) | Order::Bark(_) => {}
    }
}

/// The player lets the leader of the party talk with somebody (K1 0x0060f620, 0x005254c0, K2 0x0077cf70). A creature stops
/// what it does and turns to the leader at once, however far away that is.
pub(crate) fn click(world: &mut World, target: ObjectId) {
    let leader = world.party.leader();
    if !world.dialogue.takes_clicks(world.clock.now()) {
        return;
    }
    if world.objects.get(target).is_some_and(|object| object.creature().is_some()) {
        task::clear(world, target);
        if world.objects.get(target).is_some_and(|object| object.commandable && !object.talker.stays_turned) {
            movement::face(world, target, leader);
        }
    }
    task::clear(world, leader);
    if let Some(leader) = world.objects.get_mut(leader).filter(|leader| leader.commandable) {
        leader.tasks.push(Task::Dialogue(Order::Start(Start::new(target, Text::default()))));
    }
}

/// Calls somebody to talk (K1 0x0057a470, K2 0x005d75b0).
fn call(ctx: &mut Ctx<'_>, id: ObjectId, start: &Start) -> Progress {
    let world = &mut *ctx.world;
    let answers = world.objects.get(start.target).is_some_and(|target| target.commandable);
    // Somebody of the party has to be on its feet.
    let party_stands = world.party.members().iter().any(|member| !combat::is_out(world, *member));
    if world.is_dead(id) || !answers || world.is_dead(start.target) || !party_stands {
        set_idle(ctx.world);
        return Progress::Over;
    }
    world.dialogue.active = true;
    if start.stand_in.is_valid() {
        if cinema::is_changing(ctx.world) {
            return Progress::Going;
        }
        take_over(ctx, id, start);
    } else {
        if !start.from_afar && !is_near(ctx, id, start) && walk_up(ctx, id, start) {
            return Progress::Last;
        }
        if hand_over(ctx, id, start) {
            return Progress::Over;
        }
    }
    let is_k2 = ctx.content.game() == Game::K2;
    let in_party = ctx.world.party.contains(start.target);
    if let Some(target) = ctx.world.objects.get_mut(start.target).filter(|_| is_k2 && in_party) {
        target.talker.stood = Some((target.position(), target.orientation));
    }
    let Start { target, ref file, private, from_afar, .. } = *start;
    let call = Call { speaker: id, pattern: -1, parts: Vec::new(), file: file.clone(), private, from_afar };
    ctx.world.events.signal(ctx.world.clock.now(), id, target, Signal::Call(call));
    Progress::Over
}

/// Whether somebody whom the player lets talk is near enough: a metre farther away than for anything else that he does with
/// the other one, and after a walk no more than ten metres.
fn is_near(ctx: &Ctx<'_>, id: ObjectId, start: &Start) -> bool {
    const AFTER_A_WALK: f32 = 10.0;
    let place = |id: ObjectId| ctx.world.objects.get(id).map(Object::position);
    if !start.has_walked {
        return reach::is_there(ctx.world, ctx.content, id, start.target, 1.0);
    }
    place(id).zip(place(start.target)).is_none_or(|(own, other)| own.distance(other) <= AFTER_A_WALK)
}

/// Runs up to the other one first. The place in the middle only counts when both are close together: the walk follows its
/// object. Gives back whether there is a way to go.
fn walk_up(ctx: &mut Ctx<'_>, id: ObjectId, start: &Start) -> bool {
    let Some(Reach { place, range }) = Reach::of(ctx.world, ctx.content, id, start.target) else { return false };
    let Some(object) = ctx.world.objects.get_mut(id) else { return false };
    let half = (place + object.position()) * 0.5;
    object.tasks.push_front(Task::Dialogue(Order::Start(Start { has_walked: true, ..start.clone() })));
    let walk = Walk::to(half).toward(start.target).at(Gait::Run).within(range + 1.0);
    object.tasks.push_front(Task::Walk(walk));
    true
}

/// Most people talk only with the player's character. When a companion leads, that one steps in: the picture turns dark, and
/// both change places. Gives back whether that happens.
fn hand_over(ctx: &mut Ctx<'_>, id: ObjectId, start: &Start) -> bool {
    let player = ctx.world.party.player;
    let world = &*ctx.world;
    let Some(target) = world.objects.get(start.target) else { return false };
    if !world.party.contains(id) || id == player || !world.party.contains(player) {
        return false;
    }
    if start.target == player {
        party::lead_own(ctx);
        return false;
    }
    if target.talker.with_anybody || target.talker.conversation.is_empty() {
        return false;
    }
    let fights = |object: &Object| object.creature().is_some_and(|creature| creature.manner.is_ready());
    if world.objects.get(player).is_some_and(fights) {
        set_idle(ctx.world);
        return true;
    }
    let leader = world.party.leader();
    for member in world.party.members().to_vec() {
        task::clear(ctx.world, member);
    }
    movement::gather(ctx.world, ctx.content, 30.0);
    // The orders were taken away with the other tasks.
    (ctx.world.dialogue.active, ctx.world.dialogue.steps_in) = (true, true);
    cinema::fade(ctx.world, Fade::to(Vec3::ZERO, 0.0, 0.75));
    cinema::owe_picture(ctx.world);
    if combat::is_out(ctx.world, player) {
        combat::resurrect(ctx.world, player, 0);
    }
    if let Some(object) = ctx.world.objects.get_mut(player) {
        object.tasks.push_front(Task::Dialogue(Order::Start(Start { stand_in: leader, ..start.clone() })));
    }
    true
}

/// The player's character changes places with the companion who led, looks at the other one and leads the party until the talk
/// is over.
fn take_over(ctx: &mut Ctx<'_>, id: ObjectId, start: &Start) {
    let place = |world: &World, id: ObjectId| world.objects.get(id).map(Object::position);
    let world = &mut *ctx.world;
    world.dialogue.steps_in = false;
    let Some((own, theirs)) = place(world, id).zip(place(world, start.stand_in)) else { return };
    let way = place(world, start.target).map(|target| (target - theirs).truncate().extend(0.0));
    world.objects.set_position(id, theirs);
    world.objects.set_position(start.stand_in, own);
    if let Some((object, way)) = world.objects.get_mut(id).zip(way.and_then(Vec3::try_normalize)) {
        object.orientation = way;
    }
    party::lead_own(ctx);
    ctx.world.dialogue.stand_in = Some(start.stand_in);
}

/// An object hears that somebody calls it. Its script decides what happens (K1 0x004fece0, 0x00587ba0, 0x0058b850).
pub(crate) fn hear(ctx: &mut Ctx<'_>, target: ObjectId, call: Call) {
    let Some(object) = ctx.world.objects.get_mut(target) else { return };
    let dialogue = &mut ctx.world.dialogue;
    (dialogue.called, dialogue.from_afar) = (true, call.from_afar);
    dialogue.last = call.file.clone();
    object.talker.heard = call;
    // Without a script of its own it takes that of the companions.
    let own = object.hooks.get(Hook::Dialogue).filter(|script| script.as_str() != "default");
    let script = own.or_else(|| ResRef::new("k_hen_dialogue01")).unwrap_or_default();
    object.hooks.set(Hook::Dialogue, script);
    ctx.run(script, target);
}

/// Lets the object that runs the script talk with somebody, or with whoever called it: `BeginConversation`
/// (K1 0x0052e9f0). Gives back whether a conversation runs then.
pub(super) fn answer(ctx: &mut Ctx<'_>, file: Text, other: ObjectId) -> bool {
    let id = ctx.caller();
    let was_called = std::mem::take(&mut ctx.world.dialogue.called);
    let begins = (was_called || !ctx.world.dialogue.active) && begin(ctx, id, file, other);
    if !begins {
        set_idle(ctx.world);
    }
    begins
}

fn begin(ctx: &mut Ctx<'_>, id: ObjectId, file: Text, other: ObjectId) -> bool {
    let Some(object) = ctx.world.objects.get(id) else { return false };
    let heard = &object.talker.heard;
    let other = if other.is_valid() { other } else { heard.speaker };
    let file = if file.is_empty() { heard.file.clone() } else { file };
    if !ctx.world.objects.contains(other) {
        return false;
    }
    let player = ctx.world.party.player;
    let before = [other, id].map(|id| {
        let creature = ctx.world.objects.get(id).filter(|object| object.creature().is_some())?;
        let orientation = creature.orientation;
        if id != player {
            task::clear(ctx.world, id);
        }
        Some((id, orientation))
    });
    // The conversation belongs to the one that isn't the player's. Whoever the party calls has it, also when a companion
    // called.
    let speaks_for_player = id == player || ctx.world.party.contains(id);
    let (owner, partner) = if other != player && speaks_for_player { (other, id) } else { (id, other) };
    if talk::begin(ctx, owner, partner, &file) {
        return true;
    }
    // Both stand as before.
    for (id, orientation) in before.into_iter().flatten() {
        if let Some(object) = ctx.world.objects.get_mut(id) {
            object.orientation = orientation;
        }
    }
    false
}
