//! What belongs to the whole campaign, out of a save of the original: who can come along, what the party has together, how
//! far the quests are, and the variables. `write/party.rs` writes it again.

use ke_formats::gff::Struct;
use ke_formats::objects::Utc;
use ke_formats::save::{GlobalVars, Inventory, PartyTable};
use ke_frame::{Lesson, NoticeView, ObjectId, QuestOrder, TalkView};
use ke_rules::BaseItemId;
use ke_script::{Location, Machine, Text};

use super::modules::give_state;
use super::numbers::Numbers;
use super::vector;
use crate::content::Content;
use crate::globals::Global;
use crate::item::{self, Furnish, Purse};
use crate::journal::Journal;
use crate::messages::Messages;
use crate::minigame::pazaak::card::SIDE_CARDS;
use crate::object::template;
use crate::output::Output;
use crate::party::{self, Stored};
use crate::script::Ctx;
use crate::world::World;

/// The orders of the journal by their numbers (K1 0x00676530).
pub(super) const QUEST_ORDERS: [QuestOrder; 4] =
    [QuestOrder::Received, QuestOrder::Name, QuestOrder::Priority, QuestOrder::Planet];

/// Reads what the party has together (K1 0x00565d20, K2 0x005fbf60).
pub(super) fn read_supplies(world: &mut World, party: &PartyTable, inventory: Option<&Struct>, content: &Content) {
    let supplies = &mut world.supplies;
    supplies.purse = Purse {
        credits: party.gold as i32,
        components: party.k2.components as i32,
        chemicals: party.k2.chemicals as i32,
    };
    supplies.cards.iter_mut().zip(&party.pazaak_cards).for_each(|(cards, count)| *cards = *count);
    let side_deck = &mut world.minigame.pazaak.side_deck;
    for (place, number) in side_deck.iter_mut().zip(&party.pazaak_side_deck) {
        *place = usize::try_from(*number).ok().and_then(|number| SIDE_CARDS.get(number).copied());
    }
    world.minigame.swoop = party.k2.swoop_upgrades.map(|row| row as i32);
    let factors = (0..).map(BaseItemId).zip(&party.cost_multipliers);
    supplies.price_factors =
        factors.filter(|(_, factor)| **factor != 1.0).map(|(base, factor)| (base, *factor)).collect();
    if let Some(inventory) = inventory {
        item::supply(world, content, &Inventory::read(inventory, content.code_page()).items);
    }
}

/// Reads who can come along and who does, and what the party has reached together. `companions` are the files of those who
/// have one, by their numbers, and `own` is that of the player's character while somebody else is played.
pub(super) fn read_party(
    world: &mut World,
    party: &PartyTable,
    table: &Struct,
    companions: &[(usize, Struct)],
    own: Option<&Struct>,
    content: &Content,
) {
    let entries = table.list("PT_AVAIL_NPCS").iter().zip(&mut world.party.companions);
    for (entry, companion) in entries {
        companion.available = entry.u8("PT_NPC_AVAIL").is_some_and(|flag| flag != 0);
        companion.selectable = entry.u8("PT_NPC_SELECT").unwrap_or_default();
    }
    let influences = party.k2.influence.iter().zip(&mut world.party.companions);
    influences.for_each(|(influence, companion)| companion.influence = *influence);
    for (number, file) in companions {
        world.party.companions[*number].stored = read_companion(world, content, file);
    }
    let joined = party.members.iter().filter_map(|member| u8::try_from(member.id).ok());
    let known = world.party.companions.len();
    world.party.set_joined(joined.filter(|number| usize::from(*number) < known).collect());
    world.party.played = u8::try_from(party.controlled).ok().filter(|number| usize::from(*number) < known);
    if world.party.played.is_some() {
        world.party.own = own.and_then(|file| read_companion(world, content, file));
    }
    (world.party.solo, world.party.style) = (party.solo_mode, party.ai_state);
    world.party.experience = party.experience_pool as u32;
    let lessons = &party.tutorials_shown;
    let is_over = |lesson: &u8| lessons.get(usize::from(lesson / 8)).is_some_and(|bits| bits >> (lesson % 8) & 1 == 1);
    world.party.lessons = (0..=u8::MAX).filter(is_over).map(Lesson).collect();
    if let Some(map) = &party.galaxy_map {
        let galaxy = &mut world.party.galaxy;
        for (number, planet) in galaxy.planets.iter_mut().enumerate() {
            planet.is_known = map.planets >> number & 1 != 0;
            planet.is_open = map.planets >> (16 + number) & 1 != 0;
        }
        galaxy.chosen = u8::try_from(map.selected).ok();
    }
}

/// Somebody in a file of its own, with everything that it has (K1 0x005026d0).
fn read_companion(world: &mut World, content: &Content, from: &Struct) -> Option<Stored> {
    let form = Utc::read(from, content.code_page());
    let mut creature = template::creature(&form, content, &mut world.random.turns)?;
    creature.orientation = vector(from, ["XOrientation", "YOrientation", "ZOrientation"]);
    let id = world.add(creature);
    world.objects.set_position(id, vector(from, ["XPosition", "YPosition", "ZPosition"]));
    let first_item = world.objects.next_number();
    form.furnish(world, content, id);
    // It knows nobody from the module that it was in.
    let mut numbers = Numbers::new(ObjectId::INVALID, 0, None);
    numbers.note_items(first_item, &form.numbers());
    give_state(world, id, from, content, &numbers);
    Stored::take(world, id)
}

/// Lets companions who have come into the module lie there when they had fallen, and lets the one lead who led
/// (K1 0x00564700, 0x006364c0).
pub(super) fn settle(world: &mut World, table: &PartyTable, content: &Content) {
    for number in world.party.joined().to_vec() {
        let companion = &world.party.companions[usize::from(number)];
        let hit_points = companion.stored.as_ref().map_or(1, |stored| stored.creature.hit_points);
        if hit_points < 1
            && let Some(object) = world.objects.get_mut(companion.object)
        {
            (object.hit_points, object.remains.is_lying) = (hit_points, true);
        }
    }
    let leader = table.members.iter().find(|member| member.is_leader);
    let leader = leader.and_then(|leader| world.party.companions.get(usize::try_from(leader.id).ok()?));
    if let Some(leader) = leader.map(|companion| companion.object) {
        let (mut output, mut machine) = (Output::default(), Machine::new(content.game()));
        party::lead(&mut Ctx::new(world, content, &mut output, &mut machine), leader);
    }
}

/// Reads how far the quests are, what the player was told and what was said. The clock has to be right by then: it says how long a day is.
pub(super) fn read_history(world: &mut World, party: &PartyTable, content: &Content) {
    let order = party.journal_order.and_then(|order| QUEST_ORDERS.get(usize::try_from(order).ok()?));
    let quests: Vec<(Text, i32, _)> = party
        .quests
        .iter()
        .map(|quest| (content.encode(&quest.quest), quest.state, world.clock.moment([quest.date, quest.time])))
        .collect();
    let quests = quests.iter().map(|(tag, state, since)| (tag, *state, *since));
    world.journal = Journal::from_save(content, order.copied().unwrap_or_default(), quests);
    let notice = |text: &String, color: u8| NoticeView { text: text.clone(), is_warning: color != 0 };
    let notices = party.feedback.iter().map(|line| notice(&line.message, line.color));
    let fights = party.k2.combat_messages.iter().map(|line| notice(&line.message, line.color));
    world.messages = Messages::from_save(notices, fights);
    let talks = party.dialogue.iter();
    let talks = talks.map(|said| TalkView { speaker: said.speaker.clone(), line: said.message.clone() });
    world.dialogue.recall(talks, content);
}

/// Reads the variables of the campaign. Names that the game doesn't declare are taken in as well (K1 0x0052a280).
pub(super) fn read_globals(world: &mut World, globals: &Struct, content: &Content) {
    let globals = GlobalVars::read(globals, content.code_page());
    for (name, value) in &globals.booleans {
        world.globals.declare(name, Global::Boolean(*value));
    }
    for (name, value) in &globals.numbers {
        world.globals.declare(name, Global::Number(*value as i8));
    }
    for (name, value) in &globals.strings {
        world.globals.declare(name, Global::String(content.encode(value)));
    }
    for (name, [position, orientation]) in &globals.locations {
        world.globals.declare(name, Global::Location(Location { position: *position, orientation: *orientation }));
    }
}
