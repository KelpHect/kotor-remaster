//! K2: things that are made of components at a workbench or of chemicals in a lab, and broken up into them.

use ke_formats::ResRef;
use ke_formats::objects::{Source, Uti};
use ke_frame::{CraftView, ItemView, ObjectId, RecipeView, ScrapPages, ScrapView};
use ke_reflect::Reflect;
use ke_rules::{Recipe, Station};

use super::inventory::{hand_over, item, make};
use super::usage::{self, Use};
use super::view::look;
use super::{Coin, base, bench, cost, purse_mut};
use crate::content::Content;
use crate::object::{Object, by_rules, template};
use crate::world::World;

/// Where things are made, as a script has opened it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Craft {
    /// Who breaks things up. More is left of them when he is skilled.
    pub worker: ObjectId,
    /// The table of what can be made, when a script names its own.
    pub table: Option<ResRef>,
}

/// The table of what can be made in a lab. The workbench leaves these things to it.
const LAB: &str = "chemicalcreate";
/// The same for the lesson about making things, in which the workbench has a table of its own (K2 0x008d2ff0).
const LAB_OF_LESSON: &str = "tutchemcreate";

/// What a station works with.
fn coin(station: Station) -> Coin {
    match station {
        Station::Workbench => Coin::Components,
        Station::Lab => Coin::Chemicals,
    }
}

/// What can be made, by the rows of the table.
fn recipes(content: &Content, station: Station, craft: &Craft) -> Vec<Recipe> {
    let name = craft.table.map_or_else(|| station.table().to_owned(), |name| name.to_string());
    let Some(table) = content.table(&name) else { return Vec::new() };
    Recipe::read_all(&name, table.clone()).unwrap_or_else(|error| {
        ke_log::warn!("nothing can be made here: {error}");
        Vec::new()
    })
}

fn price(world: &World, station: Station, thing: &Object) -> u32 {
    station.cost(cost(world, thing).max(0) as u32)
}

/// What a station shows (K2 0x008d26b0, 0x008d2ff0, 0x008d7fb0, 0x008d8530).
pub(super) fn view(world: &World, content: &Content, station: Station, craft: &Craft) -> Option<CraftView> {
    /// How much the screen spends or gains without asking, for each level of the player's character (K2 0x008d4680,
    /// 0x008d4ac0).
    const FREE: u32 = 50;
    /// The most that it gains without asking.
    const MOST_GAIN: u32 = 250;
    let recipes = recipes(content, station, craft);
    let shown = |maker: &ke_rules::Creature<'_>| {
        let shown = (0..).zip(&recipes).filter(|(_, recipe)| recipe.is_shown_to(maker));
        let shown: Vec<(u16, &Recipe, bool)> =
            shown.map(|(row, recipe)| (row, recipe, recipe.can_be_made_by(maker))).collect();
        (shown, maker.level().max(0) as u32)
    };
    let (shown, level) = by_rules(world, content, world.party.player, shown)?;
    let recipe = |(row, recipe, is_possible): &(u16, &Recipe, bool)| {
        let thing = template::item(content.source::<Uti>(&Source::Template(recipe.item))?, content);
        let view = ItemView { count: owned(world, &thing), ..look(content, &thing)? };
        (!thing.plot).then(|| RecipeView {
            row: *row,
            item: view,
            page: recipe.page,
            cost: price(world, station, &thing),
            skill: recipe.skill as u8,
            rank: recipe.rank,
            is_possible: *is_possible,
        })
    };
    Some(CraftView {
        stock: world.supplies.purse.get(coin(station)).max(0) as u32,
        recipes: shown.iter().filter_map(recipe).collect(),
        scraps: scraps(world, content, station, craft),
        free_cost: FREE * level,
        free_gain: (FREE * level).min(MOST_GAIN),
    })
}

/// How many of a thing the party has, by its tag.
fn owned(world: &World, thing: &Object) -> u32 {
    let worn = world.party.members().iter().filter_map(|member| world.objects.get(*member)?.creature());
    let worn = worn.flat_map(|creature| creature.goods.worn.iter().map(|(_, item)| item));
    let all = world.supplies.items.items().iter().copied().chain(worn).filter_map(|id| world.objects.get(id));
    all.filter(|item| item.tag() == thing.tag()).filter_map(|item| Some(item.item()?.count.max(0) as u32)).sum()
}

/// What can be broken up. A lab takes what it can make, except for the things of page 5, and a workbench everything else.
fn scraps(world: &World, content: &Content, station: Station, craft: &Craft) -> Vec<ScrapView> {
    const NEVER: i32 = 5;
    let name = if craft.table.is_some() { LAB_OF_LESSON } else { LAB };
    let table = content.table(name);
    let page_in_lab = |thing: &Object| {
        let (table, tag) = (table?, thing.tag());
        let (label, page) = (table.column("label"), table.column("group"));
        let is_it = |row: &usize| table.text(*row, label).is_some_and(|label| label.as_bytes() == tag.as_bytes());
        (0..table.rows()).find(is_it).map(|row| table.int(row, page).unwrap_or(0))
    };
    let things = world.supplies.items.items().iter().filter_map(|id| world.objects.get(*id));
    let mut found: Vec<(&Object, u8)> = Vec::new();
    for thing in things.filter(|thing| !thing.plot && cost(world, thing) != 0) {
        let Some(base) = thing.item().and_then(|part| base(content, part)) else { continue };
        let is_here = match (station, page_in_lab(thing)) {
            (Station::Workbench, page) => page.is_none(),
            (Station::Lab, page) => page.is_some_and(|page| page != NEVER),
        };
        if is_here {
            found.push((thing, base.store_order));
        }
    }
    if station == Station::Lab {
        found.sort_by_key(|(_, order)| *order);
    }
    let gains = by_rules(world, content, craft.worker, |worker| {
        found.iter().map(|(thing, _)| station.salvage(cost(world, thing) as u32, worker)).collect::<Vec<_>>()
    });
    let scrap = |((thing, _), gain): (&(&Object, u8), u32)| {
        Some(ScrapView {
            item: thing.id(),
            gain,
            pages: pages(world, content, craft.worker, thing)?,
            has_parts: bench::has_parts(thing.item()?),
        })
    };
    found.iter().zip(gains.unwrap_or_default()).filter_map(scrap).collect()
}

fn pages(world: &World, content: &Content, worker: ObjectId, thing: &Object) -> Option<ScrapPages> {
    const DATA_PAD: u8 = 24;
    let base = base(content, thing.item()?)?;
    let tools = usage::is_usable(world, content, worker, thing.id(), Use::Any);
    Some(ScrapPages {
        weapons: base.slots & 0x30 != 0,
        clothes: base.slots & 0x78B != 0,
        tools,
        rest: base.slots == 0 && base.item_type != DATA_PAD && !tools,
    })
}

/// Makes a thing, when the player's character has the skill and the party has what it takes. Whether it did (K2
/// 0x008d5e20, 0x008da9b0).
pub(super) fn build(world: &mut World, content: &Content, station: Station, craft: &Craft, row: u16) -> bool {
    let recipes = recipes(content, station, craft);
    let (Some(recipe), maker) = (recipes.get(usize::from(row)), world.party.player) else { return false };
    let is_able = |maker: &ke_rules::Creature<'_>| recipe.is_shown_to(maker) && recipe.can_be_made_by(maker);
    if by_rules(world, content, maker, is_able) != Some(true) {
        return false;
    }
    let source = Source::Template(recipe.item);
    let Some(thing) = content.source::<Uti>(&source).map(|from| template::item(from, content)) else { return false };
    let price = price(world, station, &thing) as i32;
    let Some(purse) = purse_mut(world, maker).filter(|purse| purse.get(coin(station)) >= price) else { return false };
    purse.take(coin(station), price);
    if let Some(id) = make(world, content, &source) {
        hand_over(world, content, id, ObjectId::INVALID, maker, true);
    }
    true
}

/// Breaks up one of an item. Whether it did (K2 0x008d6090, 0x008dac20).
pub(super) fn break_up(world: &mut World, content: &Content, station: Station, craft: &Craft, id: ObjectId) -> bool {
    let found = scraps(world, content, station, craft).into_iter().find(|scrap| scrap.item == id && !scrap.has_parts);
    let (Some(scrap), true) = (found, item(world, id).is_some()) else { return false };
    let player = world.party.player;
    if let Some(purse) = purse_mut(world, player) {
        purse.add(coin(station), scrap.gain as i32);
    }
    bench::spend(world, id);
    true
}
