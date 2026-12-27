//! What creatures wear, and what that does to them.

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_rules::{BaseItemId, Effect, Equipment, Grip, Person, Rules, Slot, WearError};

use super::inventory::{Stow, are_alike, item, item_mut, most_in_stack, set_holder, split, stow, take_out};
use super::signal::{self, Signal};
use super::{Item, Property, base};
use crate::combat;
use crate::content::Content;
use crate::effect;
use crate::object::{Object, ObjectType, by_rules, by_rules_wearing, look};
use crate::party::stealth;
use crate::script::Ctx;
use crate::world::World;

/// What a creature wears: an item for every place.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Worn([ObjectId; 20]);

impl Worn {
    /// What is in a place.
    pub fn get(&self, slot: Slot) -> Option<ObjectId> {
        Some(self.0[slot as usize]).filter(|item| item.is_valid())
    }

    /// Where an item is.
    pub fn slot_of(&self, item: ObjectId) -> Option<Slot> {
        self.iter().find(|(_, worn)| *worn == item).map(|(slot, _)| slot)
    }

    /// Everything that is worn, by the number of the place.
    pub fn iter(&self) -> impl Iterator<Item = (Slot, ObjectId)> {
        Slot::ALL.into_iter().filter_map(|slot| Some((slot, self.get(slot)?)))
    }

    pub(super) fn set(&mut self, slot: Slot, item: Option<ObjectId>) {
        self.0[slot as usize] = item.unwrap_or_default();
    }

    /// Gives every item the number that `new` has for it.
    pub(super) fn renumber(&mut self, new: impl Fn(ObjectId) -> ObjectId) {
        for item in self.0.iter_mut().filter(|item| item.is_valid()) {
            *item = new(*item);
        }
    }
}

/// What is seen of an item that somebody wears.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "WornLook")]
pub struct Look {
    /// The row in `baseitems.2da`.
    pub base: BaseItemId,
    /// Which of the models of its kind it has.
    pub model: u8,
    /// Which texture it has.
    pub texture: u8,
}

/// Why somebody can't wear an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// A script forbids it, or there is no free hand. The original says nothing then.
    Silent,
    /// The rules say why.
    Rule(WearError),
    /// K2: Bao-Dur's arm fits into no robe (K2 0x005d4190).
    Arm,
}

/// What somebody wears.
fn worn(world: &World, who: ObjectId) -> Option<&Worn> {
    Some(&world.objects.get(who)?.creature()?.goods.worn)
}

/// Whether a creature wears this item.
pub(super) fn is_worn(world: &World, who: ObjectId, id: ObjectId) -> bool {
    worn(world, who).is_some_and(|worn| worn.slot_of(id).is_some())
}

/// What a creature wears, as the rules see it.
pub fn equipment(world: &World, rules: &Rules, who: ObjectId) -> Equipment {
    let mut equipment = Equipment::default();
    for (slot, id) in worn(world, who).into_iter().flat_map(Worn::iter) {
        if let Some(item) = item(world, id) {
            equipment.put(slot, item.rule(id, rules));
        }
    }
    equipment
}

/// What everything that a creature wears does to it. The second set of weapons rests (K2 0x0056d6f0).
pub fn effects(rules: &Rules, equipment: &Equipment) -> Vec<Effect> {
    let working = equipment.iter().filter(|(slot, _)| !matches!(slot, Slot::RightWeapon2 | Slot::LeftWeapon2));
    working.flat_map(|(slot, item)| rules.worn_effects(item, slot)).collect()
}

/// Where an item goes that somebody puts on in `slot`, and what has to make way for it (K1 0x0051aa60, K2 0x005bd6a0).
///
/// # Errors
///
/// Fails when he can't wear it there.
pub fn fit(world: &World, content: &Content, who: ObjectId, id: ObjectId, slot: Slot) -> Result<Grip, Refusal> {
    let Some(rules) = content.rules() else { return Err(Refusal::Silent) };
    fit_beside(world, content, who, id, slot, &equipment(world, rules, who))
}

/// The same for somebody who wears `equipment` and nothing else.
pub(super) fn fit_beside(
    world: &World,
    content: &Content,
    who: ObjectId,
    id: ObjectId,
    slot: Slot,
    equipment: &Equipment,
) -> Result<Grip, Refusal> {
    fit_item(world, content, who, item(world, id).ok_or(Refusal::Silent)?, slot, equipment)
}

/// The same for an item that needn't be anywhere.
pub(super) fn fit_item(
    world: &World,
    content: &Content,
    who: ObjectId,
    item: &Item,
    slot: Slot,
    equipment: &Equipment,
) -> Result<Grip, Refusal> {
    let rules = content.rules().filter(|_| !item.forbidden).ok_or(Refusal::Silent)?;
    // Nothing that is asked here depends on the number of the item.
    let rule = item.rule(ObjectId::INVALID, rules);
    let grip = match slot.weapon_set() {
        Some(_) => rules.grip(equipment, item.base, slot),
        None if equipment.get(slot).is_some() => Some(Grip::Swaps(slot)),
        None => Some(Grip::Free(slot)),
    };
    // Without a free hand the place is as asked for: what else is wrong comes first.
    let place = match grip {
        Some(Grip::Free(slot) | Grip::Swaps(slot)) => slot,
        Some(Grip::SwapsBoth) => slot.weapon_set().map_or(slot, |(right, _)| right),
        None => slot,
    };
    let answer = by_rules_wearing(world, content, who, equipment, |wearer| wearer.can_wear(&rule, place));
    answer.ok_or(Refusal::Silent)?.map_err(Refusal::Rule)?;
    if content.game() == Game::K2 {
        rule.is_for(person(world, content, who)).map_err(Refusal::Rule)?;
        let is_robe = matches!(item.base.0, 35..=37 | 97..=100 | 102);
        if is_robe && world.objects.get(who).is_some_and(|wearer| wearer.tag().as_bytes() == b"baodur") {
            return Err(Refusal::Arm);
        }
    }
    grip.ok_or(Refusal::Silent)
}

/// Who somebody is for the items that are made for one person (K2 0x005d3c90).
fn person(world: &World, content: &Content, who: ObjectId) -> Person {
    let Some(object) = world.objects.get(who) else { return Person { gender: 0, row: None } };
    let gender = object.creature().and_then(|creature| u8::try_from(creature.gender).ok()).unwrap_or_default();
    if world.party.player == who {
        return Person { gender, row: Some(0) };
    }
    let row = content.table("iprp_pc").and_then(|table| {
        let tags = table.column("expectedtag");
        let is_he = |row: &usize| {
            table.text(*row, tags).is_some_and(|tag| tag.as_bytes().eq_ignore_ascii_case(object.tag().as_bytes()))
        };
        (1..table.rows()).find(is_he)
    });
    Person { gender, row: row.and_then(|row| u16::try_from(row).ok()) }
}

/// Puts an item on somebody who has it, or whose party has it (K1 0x00501de0). A stack gives one of its items. What was
/// there goes into the inventory. Whether it worked.
pub(super) fn put_on(world: &mut World, content: &Content, who: ObjectId, id: ObjectId, slot: Slot) -> bool {
    let Some(holder) = item(world, id).map(|item| item.holder) else { return false };
    let is_shared = world.party.contains(holder) || world.supplies.items.contains(id);
    if holder != who && !(is_shared && world.party.contains(who)) {
        return false;
    }
    let Ok(grip) = fit(world, content, who, id, slot) else { return false };
    let at = |slot| worn(world, who).and_then(|worn| worn.get(slot));
    let (place, old) = match grip {
        Grip::Free(slot) => (slot, [None, None]),
        Grip::Swaps(slot) => (slot, [at(slot), None]),
        Grip::SwapsBoth => {
            let (right, left) = slot.weapon_set().unwrap_or((slot, slot));
            (right, [at(right), at(left)])
        }
    };
    if let [Some(old), None] = old {
        let (Some(a), Some(b)) = (world.objects.get(old), world.objects.get(id)) else { return false };
        // Changing one for another of the same stack would change nothing.
        let is_stackable = b.item().is_some_and(|item| most_in_stack(content, item) > 1);
        if is_stackable && matches!(grip, Grip::Swaps(_)) && are_alike(a, b) {
            return false;
        }
    }
    for old in old.into_iter().flatten() {
        undress(world, content, who, old);
        stow(world, content, who, old, Stow { stacks: true, tells: false, is_new: false });
    }
    let one = match item(world, id).map(|item| item.count) {
        Some(2..) => split(world, id, 1),
        _ => Some(id),
    };
    let Some(one) = one else { return false };
    take_out(world, who, one);
    if item(world, one).is_some_and(|item| item.holder != who) {
        set_holder(world, one, who, false, None);
    }
    dress(world, content, who, one, place);
    true
}

/// Takes off an item and puts it into the inventory (K1 0x005023a0, K2 0x005676d0). When the right hand gets empty, the
/// weapon in the left one moves over. Gives back what is in the inventory now: the item, or the stack that it joined.
pub(super) fn take_off(
    world: &mut World,
    content: &Content,
    who: ObjectId,
    id: ObjectId,
    stacks: bool,
) -> Option<ObjectId> {
    let slot = worn(world, who)?.slot_of(id).filter(|_| item(world, id).is_some_and(|item| item.holder == who))?;
    let other = slot.weapon_set().filter(|(right, _)| *right == slot).and_then(|(_, left)| worn(world, who)?.get(left));
    let is_weapon =
        |id: &ObjectId| item(world, *id).and_then(|item| base(content, item)).is_some_and(|base| base.is_weapon);
    let other = other.filter(is_weapon);
    undress(world, content, who, id);
    let kept = stow(world, content, who, id, Stow { stacks, tells: false, is_new: false });
    if let Some(other) = other {
        undress(world, content, who, other);
        dress(world, content, who, other, slot);
    }
    let kept = kept?;
    set_holder(world, kept, who, false, None);
    Some(kept)
}

/// Makes a change to what somebody wears. Something that changes his abilities moves his points along (K1 0x004ffaf0).
fn change(world: &mut World, content: &Content, who: ObjectId, id: ObjectId, change: impl FnOnce(&mut World)) {
    /// `itempropdef.2da`: more or less of an ability.
    const ABILITY: u16 = 0;
    if item(world, id).is_some_and(|item| item.active().any(|property| property.what.name == ABILITY)) {
        effect::moving_points(world, content, who, change);
    } else {
        change(world);
    }
}

/// As whom an item disguises its wearer: a row of `appearance.2da`.
fn disguise(world: &World, id: ObjectId) -> Option<i32> {
    /// `itempropdef.2da`: a disguise.
    const DISGUISE: u16 = 59;
    let mut properties = item(world, id)?.active();
    properties.find(|property| property.what.name == DISGUISE).map(|property| property.what.subtype.into())
}

/// The rows of `itempropdef.2da` for items that give back hit points and Force points.
const RESTORING: [u16; 2] = [35, 54];

/// Lets what a creature wears give it points back, once in six seconds, as long as it lacks some (K1 0x004e7c00,
/// 0x004d1730). The time runs from when it puts the item on.
pub(crate) fn restore(ctx: &mut Ctx<'_>, who: ObjectId) {
    const INTERVAL: u64 = 6000;
    let now = ctx.world.clock.now();
    let Some(goods) = ctx.world.objects.get(who).and_then(Object::creature).map(|creature| &creature.goods) else {
        return;
    };
    if !goods.restores || combat::is_out(ctx.world, who) {
        return;
    }
    let is_due = |property: &Property| property.used.is_some_and(|last| now.since(last) > INTERVAL);
    let working = goods.worn.iter().filter(|(slot, _)| !matches!(slot, Slot::RightWeapon2 | Slot::LeftWeapon2));
    let due: Vec<(ObjectId, usize, u16, u16)> = working
        .filter_map(|(_, id)| Some((id, item(ctx.world, id)?)))
        .flat_map(|(id, item)| item.properties.iter().enumerate().map(move |(place, property)| (id, place, property)))
        .filter(|(_, _, property)| RESTORING.contains(&property.what.name) && is_due(property))
        .map(|(id, place, property)| (id, place, property.what.name, property.what.cost_value))
        .collect();
    for (id, place, kind, amount) in due {
        let Some(object) = ctx.world.objects.get(who) else { return };
        let is_whole = if kind == RESTORING[0] {
            object.hit_points >= object.max_hit_points
        } else {
            let most = by_rules(ctx.world, ctx.content, who, |it| it.max_force_points()).unwrap_or(0);
            object.creature().is_none_or(|creature| creature.force_points >= most)
        };
        if is_whole {
            continue;
        }
        let points = effect::make(ctx.world, id, effect::Kind::Heal, &[amount.into(), kind.into()]);
        effect::apply(ctx, who, points);
        if let Some(property) = item_mut(ctx.world, id).and_then(|item| item.properties.get_mut(place)) {
            property.used = Some(now);
        }
    }
}

/// Lets everything that is worn in the world wait anew. The original puts it on again (K1 0x005026d0).
pub(crate) fn start_timers(world: &mut World) {
    let now = world.clock.now();
    let items: Vec<ObjectId> = world.objects.of_type(ObjectType::Item).map(Object::id).collect();
    for id in items {
        let properties = item_mut(world, id).into_iter().flat_map(|item| &mut item.properties);
        for property in properties.filter(|property| RESTORING.contains(&property.what.name)) {
            property.used = property.used.map(|_| now);
        }
    }
}

/// An item gets to its place (K1 0x004feb90). The module hears of it, but not of a second set of weapons.
pub(super) fn dress(world: &mut World, content: &Content, who: ObjectId, id: ObjectId, slot: Slot) {
    let look = item(world, id).map(|item| Look { base: item.base, model: item.model, texture: item.texture });
    change(world, content, who, id, |world| {
        if let Some(creature) = world.objects.get_mut(who).and_then(|object| object.creature_mut()) {
            creature.goods.worn.set(slot, Some(id));
            creature.goods.show(slot, look);
        }
    });
    let now = world.clock.now();
    let mut restores = false;
    for property in item_mut(world, id).into_iter().flat_map(|item| &mut item.properties) {
        if RESTORING.contains(&property.what.name) {
            (property.used, restores) = (Some(now), true);
        }
    }
    if let Some(creature) = world.objects.get_mut(who).and_then(|object| object.creature_mut()) {
        creature.goods.restores |= restores;
    }
    let is_there = world.objects.placed().contains(&who);
    if let Some(appearance) = disguise(world, id).filter(|_| !world.is_dead(who)) {
        // It takes the place of the one before (K1 0x004e31d0).
        look::undisguise(world, content, who);
        look::disguise(world, content, who, appearance, is_there);
    }
    if slot == Slot::Body {
        change_body(world, content, who, look);
    }
    combat::put_on(world, content, who, id, slot);
    if !matches!(slot, Slot::RightWeapon2 | Slot::LeftWeapon2) {
        signal::send(world, who, world.module.object, Signal::PutOn { item: id });
    }
}

/// An item leaves its place (K1 0x004faa70). It is nowhere then.
pub(super) fn undress(world: &mut World, content: &Content, who: ObjectId, id: ObjectId) {
    let Some(slot) = worn(world, who).and_then(|worn| worn.slot_of(id)) else { return };
    change(world, content, who, id, |world| {
        if let Some(creature) = world.objects.get_mut(who).and_then(|object| object.creature_mut()) {
            creature.goods.worn.set(slot, None);
            creature.goods.show(slot, None);
        }
    });
    if disguise(world, id).is_some() {
        look::undisguise(world, content, who);
    }
    if slot == Slot::Body {
        change_body(world, content, who, None);
    }
    if item(world, id).and_then(|item| base(content, item)).is_some_and(|base| base.item_type == stealth::STEALTH_UNIT)
    {
        stealth::end(world, who);
    }
}

/// In K2 some bodies are another row of `appearance.2da` for each kind of armor: a cell for the model says which, behind the
/// letter `&` (K2 0x0056d6f0, 0x0056df50).
fn change_body(world: &mut World, content: &Content, who: ObjectId, armor: Option<Look>) {
    if content.game() == Game::K1 {
        return;
    }
    let kind = armor.and_then(|look| content.rules()?.base_item(look.base)).map_or(1, |base| base.body);
    let Some(object) = world.objects.get(who) else { return };
    let Some(creature) = object.creature() else { return };
    if armor.is_some() && object.tag().as_bytes() == b"handmaiden" {
        // She has her own rows: for her underwear, by her alignment, and for everything else.
        let row = match kind {
            2 if creature.sheet.alignment.value() > 40 => 454,
            2 => 669,
            _ => 638,
        };
        look::change_body(world, content, who, row);
        if kind == 2 {
            return;
        }
    }
    let row = || {
        let table = content.table("appearance")?;
        let row = usize::try_from(world.objects.get(who)?.creature()?.appearance).ok()?;
        let letter = char::from(b'a' + kind.clamp(1, 12) - 1);
        let cell = table.text(row, table.column(&format!("model{letter}")))?;
        cell.strip_prefix('&')?.trim().parse::<i32>().ok().filter(|row| *row != 0)
    };
    if let Some(row) = row() {
        look::change_body(world, content, who, row);
    }
}

/// What an item is worth as armor (K1 0x0053a130, 0x004f3a60): the defence of its kind, and the numbers of all its bonuses
/// to armor. The numbers are rows of a table, and the original adds them as they are.
pub(super) fn armor_value<'a>(content: &Content, of: &Item, properties: impl Iterator<Item = &'a Property>) -> i32 {
    /// `itempropdef.2da`: a bonus to armor.
    const ARMOR: u16 = 1;
    let bonuses = properties.filter(|property| property.what.name == ARMOR);
    of.armor(base(content, of)) + bonuses.map(|property| i32::from(property.what.cost_value)).sum::<i32>()
}
