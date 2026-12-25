//! What belongs to the whole party, in the form of the original's saves.

use ke_formats::gff::{Struct, Value};
use ke_formats::{Game, ResRef};
use ke_math::Vec3;

use super::draft::{Base, Draft, list_of};
use super::layout;
use super::modules::ROOT;
use crate::content::Content;
use crate::faction::Factions;
use crate::globals::Global;
use crate::save::Header;
use crate::world::World;

/// PARTYTABLE (K1 0x005648c0, K2 0x005fb1a0).
pub(super) fn party_table(world: &World, content: &Content, known: Base<'_>) -> Struct {
    let game = content.game();
    let mut draft = Draft::new(game, &[layout::PARTY], known);
    let supplies = &world.supplies;
    draft.int("PT_GOLD", supplies.purse.credits);
    draft.int("PT_ITEM_COMPONENT", supplies.purse.components);
    draft.int("PT_ITEM_CHEMICAL", supplies.purse.chemicals);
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
    let mut factors = list_of(0, "PT_COST_MULT_VALUE", 0..rows, |row| Value::F32(factor(row)));
    // The last struct of K2 has more in it.
    if let (Some(Value::List(known)), Some(last)) = (draft.get("PT_COST_MULT_LIST"), factors.last_mut()) {
        let more = known.last().into_iter().flat_map(|known| known.fields.iter().skip(1));
        last.fields.extend(more.cloned());
    }
    draft.list("PT_COST_MULT_LIST", factors);

    // Without a save of the original behind it, the campaign has nothing in these yet.
    let companions = if game == Game::K1 { 9 } else { 12 };
    fill(&mut draft, "PT_AVAIL_NPCS", companions, &[("PT_NPC_AVAIL", Value::U8(0)), ("PT_NPC_SELECT", Value::U8(1))]);
    fill(&mut draft, "PT_PAZSIDELIST", 10, &[("PT_PAZSIDECARD", Value::I32(-1))]);
    if game == Game::K2 {
        fill(&mut draft, "PT_AVAIL_PUPS", 3, &[("PT_PUP_AVAIL", Value::U8(0)), ("PT_PUP_SELECT", Value::U8(1))]);
        fill(&mut draft, "PT_INFLUENCE", companions, &[("PT_NPC_INFLUENCE", Value::I32(-1))]);
    }
    if !matches!(draft.get("PT_TUT_WND_SHOWN"), Some(Value::Binary(_))) {
        draft.bytes("PT_TUT_WND_SHOWN", vec![0; if game == Game::K1 { 6 } else { 33 }]);
    }
    if !matches!(draft.get("GlxyMap"), Some(Value::Struct(_))) {
        let mut map = Struct::new(0);
        map.set("GlxyMapNumPnts", Value::U32(16));
        map.set("GlxyMapPlntMsk", Value::U32(0));
        map.set("GlxyMapSelPnt", Value::I32(-1));
        draft.structure("GlxyMap", map);
    }
    draft.finish(ROOT)
}

/// Gives a list that has to have a certain length its entries, unless the save had them.
fn fill(draft: &mut Draft<'_>, label: &str, length: usize, fields: &[(&str, Value)]) {
    if !matches!(draft.get(label), Some(Value::List(list)) if !list.is_empty()) {
        let mut entry = Struct::new(0);
        fields.iter().for_each(|(label, value)| entry.set(label, value.clone()));
        draft.list(label, vec![entry; length]);
    }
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
    for (place, portrait) in header.portraits.iter().take(3).enumerate() {
        draft.name(&format!("PORTRAIT{place}"), ResRef::new(portrait.as_str()).unwrap_or_default());
    }
    draft.finish(ROOT)
}
