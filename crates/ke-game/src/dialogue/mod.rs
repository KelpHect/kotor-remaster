//! Conversations: who talks with whom, which line follows which, and when.
//!
//! The file of a conversation is a graph of entries, which others say, and replies, which the player gives. [`Talk`] says
//! how far one has come in it. Somebody begins one in three steps: a script or a click puts an [`Order`] among the tasks
//! of an object; when its turn comes, the other one hears a [`Call`]; and its script for that says yes with
//! `BeginConversation`.

mod call;
mod camera;
mod handlers;
mod line;
mod speech;
mod stage;
mod talk;
mod words;

use std::collections::{BTreeMap, VecDeque};

use ke_formats::dlg::Dlg;
use ke_formats::{ResId, ResRef, ResType};
use ke_frame::{ObjectId, TalkView};
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_script::Text;

pub use call::{Call, Order, Start};
pub use speech::{Bark, Volume};
pub use talk::Talk;

pub(crate) use call::{click, dropped, hear, work};
pub(crate) use camera::camera;
pub(crate) use handlers::register;
pub(crate) use speech::view as bark_view;
pub(crate) use talk::{answer, skip, update, view};

use crate::cinema;
use crate::clock::Time;
use crate::content::Content;
use crate::object::Object;
use crate::party;
use crate::script::Ctx;
use crate::world::World;

/// Conversations, and what scripts arranged for them.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Dialogue {
    /// The conversation that runs.
    talk: Option<Talk>,
    /// See [`Self::is_active`].
    active: bool,
    /// An object was just called. Its script may begin a conversation although one is `active` (K1 0x004af010).
    called: bool,
    /// Whether that was from wherever the caller stood. A line that nobody can answer is then read from everywhere, too.
    from_afar: bool,
    /// The file that the last call named: `GetLastConversation`.
    last: Text,
    /// What `<CUSTOM10>` and the like stand for in texts.
    pub(crate) tokens: BTreeMap<i32, Text>,
    /// The tags of those that a line doesn't wait for when they are missing.
    dispensable: Vec<Text>,
    /// Whoever leads the party speaks for it, and not the player's character.
    leader_speaks: bool,
    /// The picture turns dark, and the player's character is about to change places with the companion who leads.
    steps_in: bool,
    /// The companion who leads the party again afterwards.
    stand_in: Option<ObjectId>,
    /// Those whom scripts forbid to turn to others, and those who may not follow them with their heads.
    still: Vec<ObjectId>,
    stiff: Vec<ObjectId>,
    /// A script of K2 lets those who hide go on with it while they talk.
    keeps_hiding: bool,
    /// What was said last, for the menu.
    said: VecDeque<Said>,
    /// The line in a bubble.
    bark: Option<Bark>,
    /// Where on the screen a script of K2 wants the next bubbles.
    bubble: Option<[i32; 2]>,
    /// No line is spoken before.
    opens: Time,
    /// The player's clicks don't count before: `NoClicksFor`.
    clicks_from: Time,
}

/// A line of a conversation, as the menu shows it.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "DialogueSaid")]
struct Said {
    speaker: Text,
    line: Text,
}

/// What an object brings into conversations.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Talker {
    /// The conversation it has when nobody names another.
    pub conversation: ResRef,
    /// Whether it talks with every member of the party. With others the player's character steps in.
    pub with_anybody: bool,
    /// What it heard last.
    pub heard: Call,
    /// A script of K2 doesn't let it turn to the player who clicks it: `SetOrientOnClick`.
    stays_turned: bool,
    /// Where it stood and which way it looked before it was called. Companions in K2 look that way again afterwards.
    stood: Option<(Vec3, Vec3)>,
}

impl Dialogue {
    /// Whether a conversation runs or somebody is on the way to one: `GetIsConversationActive`. The player can't click
    /// meanwhile, and `ActionStartConversation` does nothing (K1 0x0062ec60).
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Whether the player can't steer the leader.
    pub(crate) fn holds_leader(&self) -> bool {
        self.steps_in || self.talk.as_ref().is_some_and(Talk::is_shown)
    }

    /// The conversation that runs.
    pub fn talk(&self) -> Option<&Talk> {
        self.talk.as_ref()
    }

    /// Whether an object takes part in a conversation (K1 0x0053eec0).
    pub fn has_part(&self, id: ObjectId) -> bool {
        self.talk.as_ref().is_some_and(|talk| talk.has_part(id))
    }

    /// Whether somebody has put its weapons away for the conversation (K1 0x005a0ba0).
    pub fn hides_weapons(&self, id: ObjectId) -> bool {
        self.talk.as_ref().is_some_and(|talk| talk.stage.is_unarmed(id))
    }

    /// Whether somebody has taken off what it wears on its head (K1 0x005a0d10).
    pub fn hides_headgear(&self, id: ObjectId) -> bool {
        self.talk.as_ref().is_some_and(|talk| talk.stage.is_bareheaded(id))
    }

    /// Who speaks, the name of the recording that is heard at a moment, which is also that of the file for the mouth, and the
    /// step in which it started.
    pub fn speech(&self, now: Time) -> Option<(ObjectId, ResRef, u64)> {
        self.talk.as_ref()?.speech(now)
    }

    /// Takes over what was said last in a saved campaign, the newest at the end.
    pub(crate) fn recall(&mut self, lines: impl IntoIterator<Item = TalkView>, content: &Content) {
        let said = |TalkView { speaker, line }: TalkView| Said {
            speaker: content.encode(&speaker),
            line: content.encode(&line),
        };
        self.said = lines.into_iter().map(said).collect();
    }

    /// What was said last, the newest at the end.
    pub(crate) fn said(&self, content: &Content) -> Vec<TalkView> {
        let line = |said: &Said| TalkView { speaker: content.decode(&said.speaker), line: content.decode(&said.line) };
        self.said.iter().map(line).collect()
    }

    /// Whether the player may click at a moment (K1 0x0062f9a0).
    pub fn takes_clicks(&self, now: Time) -> bool {
        !self.active && now >= self.clicks_from
    }
}

/// The companion who led the party before the player's character stepped in leads it again (K1 0x006332b0).
fn give_back_lead(ctx: &mut Ctx<'_>) {
    let Some(leader) = ctx.world.dialogue.stand_in.take() else { return };
    for _ in 0..ctx.world.party.members().len() {
        if ctx.world.party.leader() == leader {
            return;
        }
        party::lead_next(ctx);
    }
}

/// Nobody talks any more or is about to (K1 0x0062ec60).
fn set_idle(world: &mut World) {
    let dialogue = &mut world.dialogue;
    (dialogue.active, dialogue.from_afar, dialogue.steps_in) = (false, false, false);
    cinema::give_back_picture(world);
}

/// Notes what somebody says for the menu, which shows the last 64 lines (K1 0x00630560, 0x0062b680).
fn note(world: &mut World, content: &Content, speaker: ObjectId, line: &Text) {
    const MOST: usize = 64;
    let Some(object) = world.objects.get(speaker).filter(|_| !line.is_empty()) else { return };
    let said = Said { speaker: object.full_name(content, words::gender(world)), line: line.clone() };
    if world.dialogue.said.len() == MOST {
        world.dialogue.said.pop_front();
    }
    world.dialogue.said.push_back(said);
}

/// The world has jumped ahead without the voice that is heard.
pub(crate) fn prolong_voice(world: &mut World, millis: u32) {
    if let Some(talk) = &mut world.dialogue.talk {
        talk.prolong_voice(millis);
    }
}

/// The party arrives in a module. In the first second nobody says a line (K1 0x005f3070).
pub(crate) fn arrive(world: &mut World) {
    world.dialogue.opens = world.clock.now() + 1001;
}

/// The party leaves a module. What was set there is forgotten (K1 0x004b9240).
pub(crate) fn forget(world: &mut World) {
    let Dialogue { said, keeps_hiding, .. } = std::mem::take(&mut world.dialogue);
    world.dialogue = Dialogue { said, keeps_hiding, ..Dialogue::default() };
}

/// The file of a conversation.
fn file(content: &Content, name: ResRef) -> Option<&Dlg> {
    content.get(ResId::new(name, ResType::DLG))
}

/// The object with this tag that the original finds from another one: the nearest, in its own way (K1 0x004cb5c0).
///
/// The search goes through the area from west to east. It keeps the distance of the best one but compares it with the
/// squared distance of the next, so further than a metre away the first one found nearly always wins.
fn named(world: &World, from: &Object, tag: &Text, range: Option<f32>) -> Option<ObjectId> {
    let mut limit = range.map(|range| range * range);
    let mut found = None;
    if tag.is_empty() {
        return None;
    }
    for object in world.objects.placed().iter().filter_map(|id| world.objects.get(*id)) {
        if !object.tag().as_bytes().eq_ignore_ascii_case(tag.as_bytes()) {
            continue;
        }
        let squared = object.position().distance_squared(from.position());
        if limit.is_none_or(|limit| squared <= limit) {
            (limit, found) = (Some(squared.sqrt()), Some(object.id()));
        }
    }
    found
}

/// A creature begins to fight or casts a power, which ends its part in a conversation. Only one that has held up its own
/// stays in it (K1 0x004f87d0).
pub fn drop_out(ctx: &mut Ctx<'_>, id: ObjectId) {
    let has_part = |talk: &Talk| talk.has_part(id) && !(talk.is_paused() && talk.owner() == id);
    if ctx.world.dialogue.talk.as_ref().is_some_and(has_part) {
        talk::leave(ctx, id);
    }
}

/// An object is taken out of the world. The conversation that belongs to it is over without any script (K1 0x004d0220).
pub(crate) fn vanish(ctx: &mut Ctx<'_>, id: ObjectId) {
    if ctx.world.dialogue.talk.as_ref().is_some_and(|talk| talk.owner() == id) {
        talk::dismiss(ctx);
    }
}
