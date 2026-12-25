//! How a conversation begins: somebody calls another one, and its script answers.

use ke_formats::ResRef;
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::Text;

use super::speech::{self, Volume};
use super::{set_idle, talk};
use crate::combat;
use crate::event::Signal;
use crate::object::Hook;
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
        Order::Start(start) => call(ctx, id, start),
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

/// The player lets the leader of the party talk with somebody (K1 0x005254c0).
pub(crate) fn click(world: &mut World, target: ObjectId) {
    let leader = world.party.leader();
    if !world.dialogue.takes_clicks(world.clock.now()) {
        return;
    }
    task::clear(world, leader);
    if let Some(leader) = world.objects.get_mut(leader).filter(|leader| leader.commandable) {
        let start = Start { target, file: Text::default(), private: false, from_afar: false };
        leader.tasks.push(Task::Dialogue(Order::Start(start)));
    }
}

/// Calls somebody to talk (K1 0x0057a470, K2 0x005d75b0).
fn call(ctx: &mut Ctx<'_>, id: ObjectId, start: &Start) {
    let world = &mut *ctx.world;
    let answers = world.objects.get(start.target).is_some_and(|target| target.commandable);
    // Somebody of the party has to be on its feet.
    let party_stands = world.party.members().iter().any(|member| !combat::is_out(world, *member));
    if world.is_dead(id) || !answers || world.is_dead(start.target) || !party_stands {
        return set_idle(ctx.world);
    }
    world.dialogue.active = true;
    let Start { target, ref file, private, from_afar } = *start;
    let call = Call { speaker: id, pattern: -1, parts: Vec::new(), file: file.clone(), private, from_afar };
    world.events.signal(world.clock.now(), id, target, Signal::Call(call));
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
