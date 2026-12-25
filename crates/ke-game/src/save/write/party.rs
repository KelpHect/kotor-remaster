//! What belongs to the whole party, in the form of the original's saves.

use ke_formats::gff::{Struct, Value};
use ke_formats::{Game, ResRef};
use ke_frame::{Lesson, NoticeView, PazaakCard, TalkView};
use ke_math::Vec3;

use super::draft::{Base, Draft, list_of};
use super::layout;
use super::modules::ROOT;
use crate::content::Content;
use crate::faction::Factions;
use crate::globals::Global;
use crate::journal::Quest;
use crate::minigame::pazaak::card::SIDE_CARDS;
use crate::party::Companion;
use crate::party::galaxy::Planet;
use crate::save::Header;
use crate::save::header::file_time;
use crate::save::party::QUEST_ORDERS;
use crate::world::World;

/// PARTYTABLE (K1 0x005648c0, K2 0x005fb1a0).
pub(super) fn party_table(world: &World, content: &Content, known: Base<'_>) -> Struct {
    let game = content.game();
    let mut draft = Draft::new(game, &[layout::PARTY], known);
    let supplies = &world.supplies;
    draft.int("PT_GOLD", supplies.purse.credits);
    draft.int("PT_ITEM_COMPONENT", supplies.purse.components);
    draft.int("PT_ITEM_CHEMICAL", supplies.purse.chemicals);
    for (label, row) in ["PT_SWOOP1", "PT_SWOOP2", "PT_SWOOP3"].into_iter().zip(world.minigame.swoop) {
        draft.int(label, row);
    }
    draft.int("PT_PLAYEDSECONDS", world.campaign.played());
    draft.int("PT_CHEAT_USED", world.campaign.has_cheated);

    let kinds = if game == Game::K1 { 18 } else { supplies.cards.len() };
    let mut cards = list_of(0, "PT_PAZAAKCOUNT", &supplies.cards[..kinds], |count| Value::I32(*count));
    // The writer of the original goes one too far and finds the byte that says whether a cheat was used.
    cards.extend(list_of(0, "PT_PAZAAKCOUNT", [world.campaign.has_cheated], |cheated| Value::U8(cheated.into())));
    draft.list("PT_PAZAAKCARDS", cards);

    let rows = content.table("baseitems").map_or(0, |table| table.rows());
    let factor = |row: usize| {
        let factors = &supplies.price_factors;
        factors.iter().find(|(base, _)| usize::from(base.0) == row).map_or(1.0, |(_, factor)| *factor)
    };
    let factors = list_of(0, "PT_COST_MULT_VALUE", 0..rows, |row| Value::F32(factor(row)));
    list_with_more(&mut draft, "PT_COST_MULT_LIST", factors);

    let side_deck = world.minigame.pazaak.side_deck;
    let number = |card| SIDE_CARDS.iter().position(|other| *other == card);
    let place = |card: Option<PazaakCard>| Value::I32(card.and_then(number).map_or(-1, |number| number as i32));
    list_with_more(&mut draft, "PT_PAZSIDELIST", list_of(0, "PT_PAZSIDECARD", side_deck, place));

    let party = &world.party;
    draft.int("PT_XP_POOL", party.experience);
    draft.int("PT_CONTROLLED_NPC", party.played.map_or(-1, i32::from));
    draft.int("PT_SOLOMODE", party.solo);
    draft.int("PT_AISTATE", party.style);
    draft.int("PT_NUM_MEMBERS", party.joined().len() as i32);
    let member = |number: &u8| {
        let leads = party.companion_of(party.leader()) == Some(*number);
        entry([("PT_MEMBER_ID", Value::I32((*number).into())), ("PT_IS_LEADER", Value::U8(leads.into()))])
    };
    draft.list("PT_MEMBERS", party.joined().iter().map(member).collect());
    let companions = &party.companions[..if game == Game::K1 { 9 } else { 12 }];
    let companion = |companion: &Companion| {
        let available = Value::U8(companion.available.into());
        entry([("PT_NPC_AVAIL", available), ("PT_NPC_SELECT", Value::U8(companion.selectable))])
    };
    draft.list("PT_AVAIL_NPCS", companions.iter().map(companion).collect());
    let influence = |companion: &Companion| Value::I32(companion.influence);
    draft.list("PT_INFLUENCE", list_of(0, "PT_NPC_INFLUENCE", companions, influence));
    if game == Game::K2 && draft.get("PT_AVAIL_PUPS").is_none() {
        // Without a save of the original behind it, the campaign has nothing in this yet.
        let puppet = entry([("PT_PUP_AVAIL", Value::U8(0)), ("PT_PUP_SELECT", Value::U8(1))]);
        draft.list("PT_AVAIL_PUPS", vec![puppet; 3]);
    }

    let bits = |is_it: fn(&Planet) -> bool| {
        let planets = party.galaxy.planets.iter().enumerate();
        planets.filter(|(_, planet)| is_it(planet)).fold(0, |bits, (number, _)| bits | 1 << number)
    };
    let planets: u32 = bits(|planet| planet.is_known) | bits(|planet| planet.is_open) << 16;
    let map = [
        ("GlxyMapNumPnts", Value::U32(party.galaxy.planets.len() as u32)),
        ("GlxyMapPlntMsk", Value::U32(planets)),
        ("GlxyMapSelPnt", Value::I32(party.galaxy.chosen.map_or(-1, i32::from))),
    ];
    draft.structure("GlxyMap", entry(map));

    // The kind is the same for everything that K1 and K2 tell this way (K1 0x0062b5c0).
    let notice = |[words, kind, color]: [&'static str; 3], notice: NoticeView| {
        let text = content.code_page().encode(&notice.text).unwrap_or_default();
        let is_warning = Value::U8(notice.is_warning.into());
        entry([(words, Value::String(text)), (kind, Value::U32(0x80)), (color, is_warning)])
    };
    let notices = world.messages.view().into_iter();
    let labels = ["PT_FB_MSG_MSG", "PT_FB_MSG_TYPE", "PT_FB_MSG_COLOR"];
    draft.list("PT_FB_MSG_LIST", notices.map(|line| notice(labels, line)).collect());
    if content.game() == Game::K2 {
        // The original really writes this last one so (K2 0x005fbf60).
        let labels = ["PT_COM_MSG_MSG", "PT_COM_MSG_TYPE", "PT_COM_MSG_COOR"];
        draft.list("PT_COM_MSG_LIST", world.messages.fights().into_iter().map(|line| notice(labels, line)).collect());
    }
    let talk = |TalkView { speaker, line }: TalkView| {
        let encode = |text: &str| Value::String(content.code_page().encode(text).unwrap_or_default());
        entry([("PT_DLG_MSG_SPKR", encode(&speaker)), ("PT_DLG_MSG_MSG", encode(&line))])
    };
    draft.list("PT_DLG_MSG_LIST", world.dialogue.said(content).into_iter().map(talk).collect());
    let mut quests: Vec<_> = world.journal.quests().collect();
    quests.sort_by_key(|quest| quest.number);
    let quest = |quest: &Quest| {
        let [day, time] = world.clock.day_and_time(quest.since);
        entry([
            ("JNL_PlotID", Value::String(quest.tag.as_bytes().to_vec())),
            ("JNL_State", Value::I32(quest.state)),
            ("JNL_Date", Value::U32(day)),
            ("JNL_Time", Value::U32(time)),
        ])
    };
    if !quests.is_empty() || draft.get("JNL_Entries").is_some() {
        let order = QUEST_ORDERS.iter().position(|order| *order == world.journal.open.order);
        draft.int("JNL_SortOrder", order.unwrap_or_default() as i32);
        draft.list("JNL_Entries", quests.into_iter().map(quest).collect());
    }

    // A bit for each lesson, eight in a byte.
    let mut lessons = vec![0; if game == Game::K1 { 6 } else { 33 }];
    for Lesson(lesson) in &party.lessons {
        if let Some(byte) = lessons.get_mut(usize::from(lesson / 8)) {
            *byte |= 1 << (lesson % 8);
        }
    }
    draft.bytes("PT_TUT_WND_SHOWN", lessons);
    draft.finish(ROOT)
}

/// Fills in a list whose last struct has more in K2: the writer forgot that it was still in there (K2 0x005fb1a0).
fn list_with_more(draft: &mut Draft<'_>, label: &str, mut list: Vec<Struct>) {
    if let (Some(Value::List(known)), Some(last)) = (draft.get(label), list.last_mut()) {
        last.fields.extend(known.last().into_iter().flat_map(|known| known.fields.iter().skip(1)).cloned());
    }
    draft.list(label, list);
}

/// An entry of one of the lists.
fn entry<const N: usize>(fields: [(&str, Value); N]) -> Struct {
    let mut entry = Struct::new(0);
    fields.into_iter().for_each(|(label, value)| entry.set(label, value));
    entry
}

/// GLOBALVARS (K1 0x005299b0, K2 0x00655010). The original finds the variables by their names, so the order doesn't matter;
/// those of the save before keep theirs.
pub(super) fn globals(world: &World, content: &Content, known: Option<&Struct>) -> Struct {
    let mut draft = Draft::new(content.game(), &[layout::GLOBALS], Base::Nothing);
    let names = |label: &str, is_it: fn(&Global) -> bool| {
        let mut names: Vec<Vec<u8>> = Vec::new();
        for entry in known.map(|known| known.list(label)).unwrap_or_default() {
            names.push(entry.string("Name").unwrap_or_default().to_vec());
        }
        for (name, _) in world.globals.iter().filter(|(_, value)| is_it(value)) {
            if !names.iter().any(|known| known.eq_ignore_ascii_case(name.as_bytes())) {
                names.push(name.to_ascii_uppercase().into_bytes());
            }
        }
        names
    };
    let value = |name: &[u8]| world.globals.get(&String::from_utf8_lossy(name));
    let list = |names: &[Vec<u8>]| list_of(0, "Name", names, |name| Value::String(name.clone()));

    let booleans = names("CatBoolean", |value| matches!(value, Global::Boolean(_)));
    let mut bits = vec![0_u8; booleans.len() / 8 + 1];
    for (place, name) in booleans.iter().enumerate() {
        if matches!(value(name), Some(Global::Boolean(true))) {
            bits[place / 8] |= 0x80 >> (place % 8);
        }
    }
    let numbers = names("CatNumber", |value| matches!(value, Global::Number(_)));
    let number = |name: &Vec<u8>| if let Some(Global::Number(number)) = value(name) { *number as u8 } else { 0 };
    let bytes = numbers.iter().map(number).collect();
    let locations = names("CatLocation", |value| matches!(value, Global::Location(_)));
    let mut places = Vec::new();
    for name in &locations {
        let [position, orientation] = match value(name) {
            Some(Global::Location(place)) => [place.position, place.orientation],
            _ => [Vec3::ZERO; 2],
        };
        places.extend([position, orientation].iter().flat_map(|vector| vector.to_array()).flat_map(f32::to_le_bytes));
    }
    // There is always room for a hundred of them.
    places.resize(2400.max(places.len()), 0);
    let strings = names("CatString", |value| matches!(value, Global::String(_)));
    let texts = list_of(0, "String", &strings, |name| {
        let text = if let Some(Global::String(text)) = value(name) { text.as_bytes() } else { &[] };
        Value::String(text.to_vec())
    });

    draft.list("CatBoolean", list(&booleans));
    draft.list("CatNumber", list(&numbers));
    draft.list("CatLocation", list(&locations));
    draft.list("CatString", list(&strings));
    draft.bytes("ValBoolean", bits);
    draft.bytes("ValNumber", bytes);
    draft.bytes("ValLocation", places);
    draft.list("ValString", texts);
    draft.finish(ROOT)
}

/// REPUTE: what the factions think of each other (K1 0x0052b780). Opinions of 100 are left out.
pub(super) fn factions(factions: &Factions, content: &Content, known: Option<&Struct>) -> Struct {
    let mut file = Struct::new(ROOT);
    let list = match known.map(|known| known.list("FactionList")) {
        Some(known) if !known.is_empty() => known.to_vec(),
        _ => {
            let names = content.table("repute");
            let name = |row: usize| names.and_then(|table| table.text(row, table.column("label"))).unwrap_or_default();
            let faction = |place: u32| {
                let mut faction = Struct::new(place);
                faction.set("FactionName", Value::String(name(place as usize).into()));
                faction.set("FactionParentID", Value::U32(u32::MAX));
                faction.set("FactionGlobal", Value::U16(1));
                faction
            };
            (0..=factions.others()).map(faction).collect()
        }
    };
    let mut opinions = Vec::new();
    for of in 0..=factions.others() {
        for by in 0..=factions.others() {
            let standing = factions.standing(of as i32, by as i32);
            if standing != 100 {
                let mut opinion = Struct::new(opinions.len() as u32);
                opinion.set("FactionID1", Value::U32(of));
                opinion.set("FactionID2", Value::U32(by));
                opinion.set("FactionRep", Value::U32(standing as u32));
                opinions.push(opinion);
            }
        }
    }
    file.set("FactionList", Value::List(list));
    file.set("RepList", Value::List(opinions));
    file
}

/// What the list of saves shows (K1 0x004b3110, K2 0x00534600).
pub(super) fn information(world: &World, content: &Content, header: &Header) -> Struct {
    let page = content.code_page();
    let encode = |text: &str| page.encode(text).unwrap_or_default();
    let mut draft = Draft::new(content.game(), &[layout::INFORMATION], Base::Nothing);
    draft.text("AREANAME", &encode(&header.area));
    draft.text("LASTMODULE", world.module.name.as_str().as_bytes());
    draft.int("TIMEPLAYED", header.played);
    draft.int("CHEATUSED", header.has_cheated);
    draft.text("SAVEGAMENAME", &encode(&header.name));
    draft.text("PCNAME", &encode(&header.hero));
    draft.int("TIMESTAMP", file_time(header.saved) as i64);
    for (place, portrait) in header.portraits.iter().take(3).enumerate() {
        draft.name(&format!("PORTRAIT{place}"), ResRef::new(portrait.as_str()).unwrap_or_default());
    }
    draft.finish(ROOT)
}

#[cfg(test)]
mod tests {
    use ke_formats::save::PartyTable;

    use super::*;
    use crate::save::party::read_supplies;

    #[test]
    fn a_save_of_k2_keeps_the_parts_of_the_swoop() {
        let content = Content::new(Game::K2);
        let (mut world, mut other) = (World::new(1), World::new(2));
        world.minigame.swoop = [3, 0, 9];
        let table = party_table(&world, &content, Base::Nothing);
        read_supplies(&mut other, &PartyTable::read(&table, content.code_page()), None, &content);
        assert_eq!(other.minigame.swoop, [3, 0, 9]);
    }
}
