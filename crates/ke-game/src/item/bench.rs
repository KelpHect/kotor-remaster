//! The workbench, where the player builds parts into items and gives lightsabers another color.
//!
//! The player puts together on the screen what an item is to have, and the game builds all of that at once. Parts that come
//! out go back to the party.

use std::cell::OnceCell;
use std::iter;

use ke_formats::objects::{Source, Uti};
use ke_formats::{Game, ResRef};
use ke_frame::{BenchItem, BenchKind, BenchPart, BenchResult, BenchSlot, ItemView, ObjectId};
use ke_rules::{Bench, ColorCrystal, Fitting, Rules, Slot};

use super::inventory::{Stow, discard, item, item_mut, make, split, stow, take_out};
use super::view::{look, property};
use super::{Item, Property, base, wear};
use crate::content::Content;
use crate::object::{Object, template};
use crate::party::{self, Companion};
use crate::world::World;

/// How everything here goes to the party: it hasn't got anything new.
const QUIETLY: Stow = Stow { stacks: true, tells: false, is_new: false };

/// A place of an item for a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Place {
    /// Its number, by which K2 stores what is in it.
    number: usize,
    fitting: Fitting,
    /// What is in it: a row of `upgrade.2da`, or of `upcrystals.2da` for the color.
    row: Option<u16>,
}

/// An item that is taken off for the work, or a weapon beside it.
type Worn = (Slot, ObjectId);

/// Whose things can be changed besides those that nobody wears: of the player's character and of every companion who can be
/// chosen (K1 0x006c5b90). In K2 it is everybody on the player's side, or only who is here while the player is somebody
/// else than the character that he made (K2 0x008c7510).
fn has_part(game: Game, companion: &Companion) -> bool {
    companion.available && (game == Game::K2 || companion.selectable != 0)
}

/// Brings everybody into the world whose things can be changed. The original leaves them there until the party travels on.
pub(super) fn gather(world: &mut World, game: Game) {
    if game == Game::K1 || world.party.played.is_none() {
        party::bring_all(world, |companion| has_part(game, companion));
    }
}

/// What the party has, with who wears it and where. What is worn comes first.
fn things(world: &World, game: Game) -> Vec<(ObjectId, Option<(ObjectId, Slot)>)> {
    let party = &world.party;
    let owners: Vec<ObjectId> = if game == Game::K2 && party.played.is_some() {
        party.members().to_vec()
    } else {
        let companions = party.companions.iter().filter(|companion| has_part(game, companion));
        iter::once(party.player).chain(companions.map(|companion| companion.object)).collect()
    };
    let worn = owners.into_iter().filter_map(|who| Some((who, world.objects.get(who)?.creature()?)));
    let worn =
        worn.flat_map(|(who, creature)| creature.goods.worn.iter().map(move |(slot, item)| (item, Some((who, slot)))));
    worn.chain(world.supplies.items.items().iter().map(|item| (*item, None))).collect()
}

/// The page of the workbench for an item and its places, if it takes parts. There is none for a lightsaber of a color that
/// no crystal has.
fn places(content: &Content, object: &Object) -> Option<(Bench, Vec<Place>)> {
    let (rules, item) = (content.rules()?, object.item()?);
    let waiting = item.properties.iter().filter_map(|property| property.upgrade);
    let bench = rules.bench(item.base, waiting, item.upgrade_level)?;
    let mut places: Vec<Place> = Vec::new();
    for (number, fitting) in rules.places(bench) {
        let row = match (fitting, content.game()) {
            (Fitting::Color, _) => Some(color(rules, object, item)?),
            (Fitting::Part(_), Game::K1) => None,
            (Fitting::Part(_), Game::K2) => item.parts[*number].and_then(|row| u16::try_from(row).ok()),
        };
        places.push(Place { number: *number, fitting: *fitting, row });
    }
    if content.game() == Game::K1 {
        // K1 only knows what is built in, and not where. Each part shows up in the first free place for its kind
        // (K1 0x006c4d70).
        for (row, part) in (0_u16..).zip(rules.parts()).filter(|(row, _)| item.has_upgrade(*row)) {
            let fits = |place: &&mut Place| place.row.is_none() && place.fitting == Fitting::Part(part.kind);
            if let Some(place) = places.iter_mut().find(fits) {
                place.row = Some(row);
            }
        }
    }
    Some((bench, places))
}

/// The crystal that gives a lightsaber its color, by its row.
fn color(rules: &Rules, object: &Object, item: &Item) -> Option<u16> {
    let crystal = rules.crystal_in(item.base, &object.tag().to_string())?;
    let row = rules.color_crystals().iter().position(|other| other.template == crystal.template)?;
    u16::try_from(row).ok()
}

/// The first item with this tag that the party carries. A part has the name of its template as its tag.
pub(super) fn in_stock(world: &World, template: ResRef) -> Option<ObjectId> {
    let has_tag = |id: &ObjectId| {
        let tag = world.objects.get(*id).map(Object::tag);
        tag.is_some_and(|tag| tag.as_bytes().eq_ignore_ascii_case(template.as_str().as_bytes()))
    };
    world.supplies.items.items().iter().copied().find(has_tag)
}

/// How a part looks and what it does.
pub(super) struct Sample {
    /// How many the party has is its number.
    pub seen: ItemView,
    item: Item,
}

/// The parts of one table, by their rows. Many items ask for the same ones, so each is looked up once.
pub(super) struct Shelf {
    templates: Vec<ResRef>,
    samples: Vec<OnceCell<Option<Sample>>>,
}

impl Shelf {
    pub fn new(templates: impl Iterator<Item = ResRef>) -> Self {
        let templates: Vec<ResRef> = templates.collect();
        Self { samples: templates.iter().map(|_| OnceCell::new()).collect(), templates }
    }

    /// The part in a row: one that the party has, or one like it.
    pub fn get(&self, world: &World, content: &Content, row: u16) -> Option<&Sample> {
        let (cell, template) = (self.samples.get(usize::from(row))?, self.templates[usize::from(row)]);
        let find = || {
            if let Some(object) = in_stock(world, template).and_then(|id| world.objects.get(id)) {
                let seen = ItemView { object: object.id(), ..look(content, object)? };
                return Some(Sample { seen, item: object.item()?.clone() });
            }
            let object = template::item(content.source::<Uti>(&Source::Template(template))?, content);
            Some(Sample { seen: ItemView { count: 0, ..look(content, &object)? }, item: object.item()?.clone() })
        };
        cell.get_or_init(find).as_ref()
    }

    /// The rows of those that the party has.
    fn in_stock(&self, world: &World, content: &Content) -> impl Iterator<Item = u16> {
        let rows = 0..self.templates.len() as u16;
        rows.filter(|row| self.get(world, content, *row).is_some_and(|sample| sample.seen.count > 0))
    }
}

/// What the workbench shows of the world.
struct Sight<'a> {
    world: &'a World,
    content: &'a Content,
    rules: &'a Rules,
    parts: Shelf,
    crystals: Shelf,
}

/// What lies on the workbench: everything that can be changed, or the one item that a script has put there.
pub(super) fn view(world: &World, content: &Content, only: Option<ObjectId>) -> Vec<BenchItem> {
    let Some(rules) = content.rules() else { return Vec::new() };
    let parts = Shelf::new(rules.parts().iter().map(|part| part.template));
    let crystals = Shelf::new(rules.color_crystals().iter().map(|crystal| crystal.template));
    let sight = Sight { world, content, rules, parts, crystals };
    let is_shown = |id: &ObjectId| only.is_none_or(|only| only == *id);
    let shown = things(world, content.game()).into_iter().filter(|(id, _)| is_shown(id));
    shown.filter_map(|(id, wearer)| sight.item(id, wearer)).collect()
}

impl Sight<'_> {
    fn item(&self, id: ObjectId, wearer: Option<(ObjectId, Slot)>) -> Option<BenchItem> {
        let object = self.world.objects.get(id)?;
        let (bench, places) = places(self.content, object)?;
        let (model, texture) = shape(self.content, object.item()?, bench)?;
        let slot = |place: &Place| {
            let parts: Vec<BenchPart> = match place.fitting {
                Fitting::Color => {
                    let rows = self.colors(place).into_iter();
                    rows.filter_map(|row| self.crystal(object, row, place.row)).collect()
                }
                Fitting::Part(kind) => {
                    let rows = self.fitting(bench, &places, kind).into_iter();
                    rows.filter_map(|row| self.part(object, bench, wearer, place, row)).collect()
                }
            };
            BenchSlot { built_in: place.row.and_then(|row| parts.iter().position(|part| part.row == row)), parts }
        };
        Some(BenchItem {
            item: ItemView { object: id, ..bare(self.content, object)? },
            kind: match bench {
                Bench::Lightsaber => BenchKind::Lightsaber,
                Bench::Ranged => BenchKind::Ranged,
                Bench::Melee => BenchKind::Melee,
                Bench::Armor => BenchKind::Armor,
            },
            wearer: wearer.map(|(who, _)| who),
            model,
            texture,
            slots: places.iter().map(slot).collect(),
        })
    }

    /// The crystals for the color of a lightsaber: the one that is in it, and those that the party has.
    fn colors(&self, place: &Place) -> Vec<u16> {
        let others = self.crystals.in_stock(self.world, self.content).filter(|row| Some(*row) != place.row);
        place.row.into_iter().chain(others).collect()
    }

    /// The parts for a place, by their rows. Outside of lightsabers K1 has one for each place, whether the party has it or
    /// not: what is built in, or else the last one of its kind (K1 0x006c4d70). Otherwise there are those that the party
    /// has, and what is in the two places for the same kind.
    fn fitting(&self, bench: Bench, places: &[Place], kind: u8) -> Vec<u16> {
        let is_built_in =
            |row: u16| places.iter().any(|place| place.fitting != Fitting::Color && place.row == Some(row));
        let is_of_kind = |row: &u16| self.rules.parts()[usize::from(*row)].kind == kind;
        let of_kind = (0..self.rules.parts().len() as u16).filter(is_of_kind);
        if self.content.game() == Game::K1 && bench != Bench::Lightsaber {
            let rows: Vec<u16> = of_kind.collect();
            return rows.iter().find(|row| is_built_in(**row)).or(rows.last()).copied().into_iter().collect();
        }
        let has = |row: u16| self.parts.get(self.world, self.content, row).is_some_and(|sample| sample.seen.count > 0);
        of_kind.filter(|row| is_built_in(*row) || has(*row)).collect()
    }

    fn part(
        &self,
        object: &Object,
        bench: Bench,
        wearer: Option<(ObjectId, Slot)>,
        place: &Place,
        row: u16,
    ) -> Option<BenchPart> {
        let sample = self.parts.get(self.world, self.content, row)?;
        let whole = object.item()?;
        let is_first = self.content.game() == Game::K1;
        let (properties, is_too_good) = if is_first {
            // The item knows already what each part does to it.
            let own = whole.properties.iter().filter(|entry| entry.upgrade.map(u16::from) == Some(row));
            (own.map(property).collect(), false)
        } else {
            let is_too_good = !bench.takes(whole.upgrade_level, sample.item.upgrade_level);
            (added(&sample.item).map(property).collect(), is_too_good)
        };
        // Only K1 asks, and not for lightsabers (K1 0x006c6500).
        let is_asked = is_first && bench != Bench::Lightsaber && place.row != Some(row);
        let unfits_wearer = wearer.filter(|_| is_asked).is_some_and(|(who, slot)| {
            let mut changed = whole.clone();
            changed.upgrades |= 1_u32.checked_shl(row.into()).unwrap_or(0);
            !self.fits(who, slot, &changed)
        });
        Some(BenchPart { item: sample.seen.clone(), row, properties, unfits_wearer, is_too_good, result: None })
    }

    /// Whether somebody could wear an item that he has taken off, and with it the weapon in his other hand.
    fn fits(&self, who: ObjectId, slot: Slot, item: &Item) -> bool {
        let mut rest = wear::equipment(self.world, self.rules, who);
        let (right, left) = slot.weapon_set().unwrap_or((slot, slot));
        for hand in [right, left] {
            rest.take(hand);
        }
        wear::fit_item(self.world, self.content, who, item, slot, &rest).is_ok()
    }

    /// A crystal for the color, and the lightsaber that it makes.
    fn crystal(&self, object: &Object, row: u16, now: Option<u16>) -> Option<BenchPart> {
        let crystal = self.rules.color_crystals().get(usize::from(row))?;
        let seen = self.crystals.get(self.world, self.content, row)?.seen.clone();
        let result = || {
            let template = crystal.lightsaber(object.item()?.base)?;
            let other = template::item(self.content.source::<Uti>(&Source::Template(template))?, self.content);
            let (model, _) = shape(self.content, other.item()?, Bench::Lightsaber)?;
            Some(Box::new(BenchResult { item: bare(self.content, &other)?, model }))
        };
        let result = if now == Some(row) { None } else { Some(result()?) };
        Some(BenchPart { item: seen, row, result, ..BenchPart::default() })
    }
}

/// An item without what its parts add to it.
fn bare(content: &Content, object: &Object) -> Option<ItemView> {
    let own = object.item()?.properties.iter().filter(|entry| entry.upgrade.is_none() && entry.part.is_none());
    Some(ItemView { properties: own.map(property).collect(), ..look(content, object)? })
}

/// The model and the texture with which the workbench shows an item. Somebody of its own shows armor (K1 0x006c3460,
/// 0x006c3630, K2 0x008cd060). Textures for all of it are there, so the way out of the original isn't needed.
fn shape(content: &Content, item: &Item, bench: Bench) -> Option<(ResRef, Option<ResRef>)> {
    /// His row in `appearance.2da`.
    const MANNEQUIN: usize = 137;
    let base = base(content, item)?;
    if bench != Bench::Armor {
        return Some((base.model(item.model, false)?, None));
    }
    let table = content.table("appearance")?;
    let bodies = if content.game() == Game::K1 { 10 } else { 14 };
    let letter = char::from(b'a' + base.body.clamp(1, bodies) - 1);
    let cell = |name: &str| table.text(MANNEQUIN, table.column(&format!("{name}{letter}")));
    let texture = cell("tex").and_then(|name| ResRef::new(&format!("{name}{:02}", item.texture)));
    Some((ResRef::new(cell("model")?)?, texture))
}

/// What a part of K2 brings along for the item that it is built into (K2 0x00615d60).
fn added(part: &Item) -> impl Iterator<Item = &Property> {
    part.properties.iter().filter(|property| !property.is_used())
}

/// Gives an item the parts that the player has chosen for it: for each of its places a row, or nothing. What the party
/// doesn't have or what doesn't fit is left out.
///
/// Who wears the item takes it off for that, and a second weapon with it. When he can't wear it any more, the party has it
/// (K1 0x006c2df0, 0x006c5e90, K2 0x008c9750).
pub(super) fn assemble(world: &mut World, content: &Content, id: ObjectId, wanted: &[Option<u16>]) {
    let wearer = things(world, content.game()).into_iter().find(|(thing, _)| *thing == id);
    let (Some((_, wearer)), Some(object)) = (wearer, world.objects.get(id)) else { return };
    let Some((bench, places)) = places(content, object) else { return };
    let changes: Vec<(Place, Option<u16>)> =
        places.into_iter().zip(wanted.iter().copied()).filter(|(place, row)| place.row != *row).collect();
    let beside = wearer.and_then(|(who, slot)| {
        let (right, left) = slot.weapon_set()?;
        let hand = if slot == right { left } else { right };
        Some((hand, world.objects.get(who)?.creature()?.goods.worn.get(hand)?))
    });
    let taken = match wearer {
        Some((who, _)) => {
            for worn in iter::once(id).chain(beside.map(|(_, weapon)| weapon)) {
                wear::undress(world, content, who, worn);
            }
            Some(id)
        }
        None => take_one(world, id),
    };
    let Some(mut item) = taken else { return };
    for (place, _) in &changes {
        if let Place { fitting: Fitting::Part(_), row: Some(row), .. } = *place {
            take_part(world, content, item, place.number, row);
        }
    }
    for (place, row) in changes {
        let Some(row) = row else { continue };
        match place.fitting {
            Fitting::Color => item = recolor(world, content, item, place.row, row).unwrap_or(item),
            Fitting::Part(kind) => drop(add_part(world, content, item, bench, place.number, kind, row)),
        }
    }
    put_back(world, content, item, wearer, beside);
}

/// One of a stack that the party carries, for the work.
fn take_one(world: &mut World, id: ObjectId) -> Option<ObjectId> {
    let player = world.party.player;
    match item(world, id)?.count {
        2.. => split(world, id, 1),
        _ => take_out(world, player, id).then_some(id),
    }
}

/// Puts an item where it was before the work.
fn put_back(
    world: &mut World,
    content: &Content,
    item: ObjectId,
    wearer: Option<(ObjectId, Slot)>,
    beside: Option<Worn>,
) {
    let player = world.party.player;
    let Some((who, slot)) = wearer else {
        stow(world, content, player, item, QUIETLY);
        return;
    };
    let is_worn = wear::fit(world, content, who, item, slot).is_ok();
    if !is_worn {
        stow(world, content, player, item, QUIETLY);
    }
    // A weapon that is left alone goes to the right hand.
    let beside = beside.map(|(hand, weapon)| {
        let right = hand.weapon_set().map_or(hand, |(right, _)| right);
        (if is_worn { hand } else { right }, weapon)
    });
    let mut worn: Vec<Worn> = is_worn.then_some((slot, item)).into_iter().chain(beside).collect();
    worn.sort_by_key(|(slot, _)| *slot as u8);
    for (slot, item) in worn {
        wear::dress(world, content, who, item, slot);
    }
}

/// Gives the party an item made from a template.
pub(super) fn give_back(world: &mut World, content: &Content, template: ResRef) {
    if let Some(part) = make(world, content, &Source::Template(template)) {
        stow(world, content, world.party.player, part, QUIETLY);
    }
}

/// Takes a part out of an item (K2 0x00615e90).
fn take_part(world: &mut World, content: &Content, id: ObjectId, number: usize, row: u16) {
    let Some(item) = item_mut(world, id) else { return };
    match content.game() {
        Game::K1 => item.upgrades &= !1_u32.checked_shl(row.into()).unwrap_or(0),
        Game::K2 => {
            item.parts[number] = None;
            item.properties.retain(|property| property.part != Some(mark(number)));
        }
    }
    if let Some(part) = content.rules().and_then(|rules| rules.parts().get(usize::from(row))) {
        give_back(world, content, part.template);
    }
}

/// How K2 marks the properties that came with the part in a place.
fn mark(number: usize) -> u16 {
    number as u16 + 1
}

/// Builds a part of the party into an item. No part goes into the same item twice.
fn add_part(
    world: &mut World,
    content: &Content,
    id: ObjectId,
    bench: Bench,
    number: usize,
    kind: u8,
    row: u16,
) -> Option<()> {
    let part = content.rules()?.parts().get(usize::from(row)).filter(|part| part.kind == kind)?;
    let stock = in_stock(world, part.template)?;
    let new = item(world, stock)?;
    let (level, mut properties) = (new.upgrade_level, added(new).copied().collect::<Vec<_>>());
    let whole = item_mut(world, id)?;
    match content.game() {
        Game::K1 => {
            let bit = 1_u32.checked_shl(row.into()).filter(|bit| whole.upgrades & bit == 0)?;
            whole.upgrades |= bit;
        }
        Game::K2 => {
            let row = Some(i32::from(row));
            if whole.parts.contains(&row) || !bench.takes(whole.upgrade_level, level) {
                return None;
            }
            whole.parts[number] = row;
            properties.iter_mut().for_each(|property| property.part = Some(mark(number)));
            whole.properties.append(&mut properties);
        }
    }
    spend(world, stock);
    Some(())
}

/// Whether something is built into an item of K2 (K2 0x008d4680).
pub(super) fn has_parts(item: &Item) -> bool {
    item.parts.iter().flatten().any(|row| *row >= 0)
}

/// One of the party's items is used up at once.
pub(super) fn spend(world: &mut World, id: ObjectId) {
    if let Some(one) = take_one(world, id) {
        discard(world, one);
    }
}

/// Gives a lightsaber the crystal of another color. That makes it another item, which keeps the parts of the old one
/// (K1 0x006c5510, K2 0x008cdb00).
fn recolor(world: &mut World, content: &Content, id: ObjectId, now: Option<u16>, row: u16) -> Option<ObjectId> {
    let crystals = content.rules()?.color_crystals();
    let crystal: &ColorCrystal = crystals.get(usize::from(row))?;
    let stock = in_stock(world, crystal.template)?;
    let old = item(world, id)?.clone();
    let new = make(world, content, &Source::Template(crystal.lightsaber(old.base)?))?;
    let made = item_mut(world, new)?;
    (made.identified, made.stolen, made.holder) = (true, old.stolen, old.holder);
    (made.upgrades, made.parts) = (old.upgrades, old.parts);
    made.properties.extend(old.properties.iter().filter(|property| property.part.is_some()));
    discard(world, id);
    spend(world, stock);
    if let Some(before) = now.and_then(|now| crystals.get(usize::from(now))) {
        give_back(world, content, before.template);
    }
    Some(new)
}
