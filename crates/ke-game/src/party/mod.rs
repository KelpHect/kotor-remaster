//! The player's character and its companions: who can come along, who does, who leads, and what becomes of them when they
//! aren't there.

mod alignment;
pub(crate) mod choice;
pub(crate) mod galaxy;
mod lead;
mod orders;
pub(crate) mod people;
pub(crate) mod puppets;
mod roster;
mod sheet;
pub mod stealth;
pub(crate) mod style;
pub mod summary;
mod switch;
mod travel;

use ke_formats::Game;
use ke_frame::{Lesson, ObjectId, PlayingView};
use ke_reflect::Reflect;
use ke_rules::Alignment;
use ke_script::Action;

pub use choice::Choice;
pub use galaxy::Galaxy;
pub use people::figure_of_player;
pub use puppets::Puppet;
pub(crate) use puppets::attach;
pub use roster::{Companion, Stored};
pub(crate) use roster::{bring_all, meet, send_back};
pub use summary::Summary;

pub(crate) use alignment::{follow_player, note_alignment};
pub use lead::{lead, lead_next, lead_next_living, lead_own, set_solo};
pub(crate) use lead::{order_solo, release};
pub(crate) use orders::obey;
pub(crate) use travel::{arrive, enter_module, gather, leave_module};

use crate::content::Content;
use crate::module::Stage;
use crate::script::{Ctx, Table};
use crate::world::World;

/// How many companions can travel along, and how many puppets.
const MOST: usize = 2;

/// The player's character, who travels with it, and everybody else who could.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Party {
    /// The creature that is the player's character: the one that the player made, or the companion who is played in its
    /// place.
    pub player: ObjectId,
    /// The creatures of the party, the one that the player controls first.
    members: Vec<ObjectId>,
    /// Whether the others stay where they are instead of following.
    pub solo: bool,
    /// Everybody who can ever come along, by the number that scripts use, which is the row in `npc.2da`. K1 has nine of them.
    pub companions: [Companion; 12],
    /// The numbers of those who travel along, in the order in which they joined.
    joined: Vec<u8>,
    /// K2: the creatures that go along with one of them.
    pub puppets: [Puppet; 3],
    /// The choice of companions that a script has asked for and the player hasn't made yet.
    pub choice: Option<Choice>,
    /// The companion who is played instead of the character that the player made.
    pub played: Option<u8>,
    /// That character, while a companion is played in its place.
    pub own: Option<Stored>,
    /// How everybody in the party fights without orders: the number that `SetPartyAIStyle` gave.
    pub style: i32,
    /// All experience that the party has got.
    pub experience: u32,
    /// Whether companions take their levels by themselves. The player sets this in the options.
    pub auto_level_up: bool,
    /// The galaxy map.
    pub galaxy: Galaxy,
    /// The way home that the map of the area offers.
    pub way_home: WayHome,
    /// What the game has explained. It doesn't come again.
    pub lessons: Vec<Lesson>,
    /// K2: whether the map of the area shows nothing but noise: `DisableMap`.
    pub is_map_jammed: bool,
    /// What the player has to hear of next.
    pub summary: Summary,
    /// Which of the companions `GetNextPC` of K2 gives next.
    cursor: u8,
}

/// The way home that the map offers. Scripts say what it is like: `SetReturnStrref`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct WayHome {
    /// Whether the player can take it.
    pub is_open: bool,
    /// What the button says, as the number of a text.
    pub label: i32,
    /// What the player is asked before he goes.
    pub question: i32,
}

/// What a creature has to do with the party.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Membership {
    /// How it fights without orders: a number from its template or from `SetNPCAIStyle`. The scripts know what it means.
    pub style: u16,
    /// How much of its experience it hasn't gained with the party. That doesn't count when it catches up on what it missed.
    pub brought_experience: u32,
    /// Whether it is the character that the player made. In K2 this stays true while a companion is played in its place.
    pub made_by_player: bool,
    /// K2: its alignment without the player, who draws it to the one side or the other.
    pub own_alignment: Alignment,
    /// K2: the number of the puppet that goes along with it.
    pub puppet: Option<u8>,
    /// K2: whether it goes along with somebody itself.
    pub is_puppet: bool,
}

impl Party {
    /// The members in the area, the one the player controls first.
    pub fn members(&self) -> &[ObjectId] {
        &self.members
    }

    /// The member that the player controls.
    pub fn leader(&self) -> ObjectId {
        self.members.first().copied().unwrap_or_default()
    }

    /// Whether a creature belongs to it.
    pub fn contains(&self, id: ObjectId) -> bool {
        self.members.contains(&id)
    }

    /// Adds a creature behind the others.
    pub fn join(&mut self, id: ObjectId) {
        if !self.contains(id) {
            self.members.push(id);
        }
    }

    /// Takes a creature out.
    pub fn leave(&mut self, id: ObjectId) {
        self.members.retain(|member| *member != id);
    }

    /// The numbers of the companions who travel along, in the order in which they joined.
    pub fn joined(&self) -> &[u8] {
        &self.joined
    }

    /// Says who travels along, for a party that comes out of a save of the original.
    pub(crate) fn set_joined(&mut self, joined: Vec<u8>) {
        self.joined = joined;
    }

    /// Which companion a creature is.
    pub fn companion_of(&self, id: ObjectId) -> Option<u8> {
        let number = self.companions.iter().position(|companion| id.is_valid() && companion.object == id)?;
        u8::try_from(number).ok()
    }
}

/// What the display says about the party while the player walks around.
pub(crate) fn playing(world: &World, content: &Content) -> PlayingView {
    let party = &world.party;
    let lessons = party.lessons.iter().filter_map(|lesson| 1_u128.checked_shl(lesson.0.into()));
    PlayingView {
        is_solo: (!party.joined.is_empty()).then_some(party.solo),
        is_hiding: stealth::leader(world, content),
        lessons: lessons.fold(0, |all, one| all | one),
        is_free_look: world.control.is_free_look(),
        ..PlayingView::default()
    }
}

/// How many companions there are to meet.
fn count(game: Game) -> usize {
    match game {
        Game::K1 => 9,
        Game::K2 => 12,
    }
}

/// The number of a companion as a script gives it, if the game has so many.
fn known(ctx: &Ctx<'_>, number: i32) -> Option<u8> {
    let count = count(ctx.content.game());
    u8::try_from(number).ok().filter(|number| usize::from(*number) < count)
}

pub(crate) fn register(table: &mut Table) {
    // K1 asks for the member that the player controls (0x0053f1c0, 0x004b2a50), K2 for the player's character
    // (0x0068bc60).
    table.k1(Action::GetIsPC, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        creature.is_valid() && creature == ctx.world.party.leader()
    });
    table.k2(Action::GetIsPC, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        creature == ctx.world.party.player && ctx.world.objects.contains(creature)
    });
    table.add(Action::GetFirstPC, get_first_pc);
    table.k1(Action::GetNextPC, |_: &mut Ctx<'_>| ObjectId::INVALID);
    table.k2(Action::GetNextPC, get_next_pc);
    table.add(Action::GetPartyMemberCount, |ctx: &mut Ctx<'_>| present(ctx.world).len() as i32);
    table.add(Action::GetPartyMemberByIndex, get_party_member_by_index);
    table.add(Action::IsObjectPartyMember, |ctx: &mut Ctx<'_>, creature: ObjectId| ctx.world.party.contains(creature));
    table.add(Action::GetPartyAIStyle, |ctx: &mut Ctx<'_>| ctx.world.party.style);
    table.add(Action::SetPartyAIStyle, |ctx: &mut Ctx<'_>, style: i32| ctx.world.party.style = style);
    table.add(Action::GetNPCAIStyle, |ctx: &mut Ctx<'_>, creature: ObjectId| {
        let creature = ctx.world.objects.get(creature).and_then(|object| object.creature());
        creature.map_or(0, |creature| i32::from(creature.membership.style))
    });
    // It keeps the lower half of the number (K1 0x00545ca0).
    table.add(Action::SetNPCAIStyle, |ctx: &mut Ctx<'_>, creature: ObjectId, style: i32| {
        if let Some(creature) = ctx.world.objects.get_mut(creature).and_then(|object| object.creature_mut()) {
            creature.membership.style = style as u16;
        }
    });
    // K1 0x00563ab0.
    table.add(Action::SetReturnStrref, |ctx: &mut Ctx<'_>, is_open: bool, label: i32, question: i32| {
        ctx.world.party.way_home = WayHome { is_open, label, question };
    });
    table.k2(Action::SetDisableTransit, |ctx: &mut Ctx<'_>, is_off: bool| ctx.world.area.is_transit_off = is_off);
    // Parties of several players, and their characters in files (K1 0x0052df40, 0x00541ba0, 0x00535c70). With one player none
    // of it does anything.
    table.add(Action::AddToParty, |_: &mut Ctx<'_>, _: ObjectId, _: ObjectId| ());
    table.add(Action::RemoveFromParty, |_: &mut Ctx<'_>, _: ObjectId| ());
    table.add(Action::ExportAllCharacters, |_: &mut Ctx<'_>| ());
    // Content that was downloaded, by its number from 1 to 6. In K1 the first belongs to the game now (K1 0x00547ab0).
    table.k1(Action::GetIsLiveContentAvailable, |_: &mut Ctx<'_>, number: i32| number == 1);
    table.k2(Action::GetIsLiveContentAvailable, |_: &mut Ctx<'_>, _: i32| false);
    alignment::register(table);
    choice::register(table);
    galaxy::register(table);
    lead::register(table);
    puppets::register(table);
    roster::register(table);
    sheet::register(table);
    summary::register(table);
    switch::register(table);
}

fn get_first_pc(ctx: &mut Ctx<'_>) -> ObjectId {
    ctx.world.party.cursor = 0;
    ctx.world.party.player
}

/// Goes on after `GetFirstPC` with the companions, in the order in which they joined (K2 0x005ff3b0).
fn get_next_pc(ctx: &mut Ctx<'_>) -> ObjectId {
    let party = &mut ctx.world.party;
    let Some(companion) = party.joined.get(usize::from(party.cursor)) else { return ObjectId::INVALID };
    party.cursor += 1;
    party.companions[usize::from(*companion)].object
}

/// Counts from 0. The first is the one that the player controls (K1 0x0053c870).
/// The members of the party that the player's side of the game knows. It knows none before they are in the module, and these
/// two actions ask it (K1 0x0053c870, 0x0053c8f0, K2 0x006874f0, 0x00687590). `IsObjectPartyMember` asks the creature
/// itself (K1 0x0053f160).
fn present(world: &World) -> &[ObjectId] {
    if world.module.stage == Stage::Opening { &[] } else { &world.party.members }
}

fn get_party_member_by_index(ctx: &mut Ctx<'_>, index: i32) -> ObjectId {
    let member = usize::try_from(index).ok().and_then(|index| present(ctx.world).get(index));
    member.copied().unwrap_or_default()
}
