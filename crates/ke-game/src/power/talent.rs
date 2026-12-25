//! What a creature can do, and which of it scripts choose for it in a fight.

use ke_frame::ObjectId;
use ke_rules::{FeatId, PowerId, Skill};
use ke_script::Talent;

use super::{can_afford, has_ability};
use crate::combat;
use crate::content::Content;
use crate::item::{Item, Property, inventory};
use crate::object::{Creature, Object, by_rules};
use crate::script::Ctx;
use crate::world::World;

/// The kinds of talents, by their numbers in scripts.
pub(super) const POWER: i32 = 0;
pub(super) const FEAT: i32 = 1;
pub(super) const SKILL: i32 = 2;

/// Stands for the place of a class: an ability of one's own.
pub(super) const OWN_ABILITY: u8 = 254;
/// Stands for the place of a class: none.
pub(super) const NO_CLASS: u8 = 255;

/// What a script wants a creature to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Wish {
    /// The group of talents: see [`ke_rules::Talent`].
    pub group: i32,
    /// Whether it has to be the strongest one. The original lets a script say how strong it may be, and then only asks
    /// whether it said something.
    pub is_strongest: bool,
    /// The kind and the number of one that it must not be, because the creature has just done that.
    pub without: (i32, i32),
}

/// Whether a creature can use a power, a feat or a skill now (K1 0x005aaa30).
pub(super) fn has(world: &World, content: &Content, id: ObjectId, kind: i32, number: i32) -> bool {
    let Ok(number) = u16::try_from(number) else { return false };
    if combat::is_out(world, id) {
        return false;
    }
    match kind {
        POWER => has_power(world, content, id, PowerId(number)),
        FEAT => by_rules(world, content, id, |it| it.has_feat(FeatId(number))).unwrap_or(false),
        SKILL => Skill::from_number(number.into())
            .and_then(|skill| by_rules(world, content, id, |it| it.can_use_skill(skill) || it.skill(skill, None) > 0))
            .unwrap_or(false),
        _ => false,
    }
}

/// Whether a creature can use a power now. What it learned needs Force points. Its own abilities and its items only count
/// when it also has a class without the Force.
fn has_power(world: &World, content: &Content, id: ObjectId, power: PowerId) -> bool {
    let Some(rules) = content.rules().filter(|rules| rules.power(power).is_some()) else { return false };
    let Some(creature) = world.objects.get(id).and_then(Object::creature) else { return false };
    let classes = &creature.sheet.classes;
    let is_learned = || creature.sheet.knows(power) && can_afford(world, content, id, power);
    let is_otherwise = || has_ability(world, id, power) || find_item(world, content, id, power).is_some();
    let uses_force = |class: &ke_rules::ClassLevels| rules.class(class.class).is_some_and(|class| class.uses_force);
    let is_possible = !classes.is_empty() && is_learned() || !classes.iter().all(uses_force) && is_otherwise();
    is_possible && creature.condition.faculties.can_use_powers()
}

/// An item with which somebody can use a power now: what he wears comes before what he carries. Gives back the item and the
/// place of the property among its own (K1 0x005a72e0, 0x005a74a0).
pub(super) fn find_item(world: &World, content: &Content, id: ObjectId, power: PowerId) -> Option<(ObjectId, i32)> {
    let creature = world.objects.get(id)?.creature()?;
    let found = |found: Offer| (found.power == power).then_some((found.item, found.property));
    worn(world, creature).find_map(found).or_else(|| carried(world, content, id).into_iter().find_map(found))
}

/// A power that an item offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Offer {
    power: PowerId,
    item: ObjectId,
    /// The place of the property among those of the item.
    property: i32,
}

/// The powers of what a creature wears, as far as they are ready.
fn worn<'a>(world: &'a World, creature: &'a Creature) -> impl Iterator<Item = Offer> + 'a {
    creature.goods.worn.iter().flat_map(|(_, item)| offers(world, item, false))
}

/// The powers of what a creature carries, or of what its party carries. Only things that nobody wears count, and they work
/// as long as they have charges.
fn carried(world: &World, content: &Content, id: ObjectId) -> Vec<Offer> {
    let is_loose = |item: &ObjectId| {
        let base =
            world.objects.get(*item).and_then(Object::item).and_then(|item| content.rules()?.base_item(item.base));
        base.is_some_and(|base| base.slots == 0)
    };
    let items = inventory::carried(world, id).map(inventory::Inventory::items).unwrap_or_default();
    items.iter().filter(|item| is_loose(item)).flat_map(|item| offers(world, *item, true)).collect()
}

fn offers(world: &World, id: ObjectId, is_carried: bool) -> impl Iterator<Item = Offer> {
    let item = world.objects.get(id).and_then(Object::item);
    let is_charged = is_carried && item.is_some_and(|item| item.charges > 0);
    let is_at_work = |item: &Item, property: &Property| property.upgrade.is_none_or(|row| item.has_upgrade(row.into()));
    let at_work = item
        .into_iter()
        .flat_map(move |item| (0..).zip(&item.properties).filter(move |(_, property)| is_at_work(item, property)));
    at_work
        .filter(move |(_, property)| property.what.name == Property::POWER && (property.ready || is_charged))
        .map(move |(place, property)| Offer { power: PowerId(property.what.subtype), item: id, property: place })
}

/// Chooses something that a creature can do and that belongs to the group a script asks for: a power or a feat, as a coin
/// decides. Without anything like that the talent is empty (K1 0x005b23a0).
pub(super) fn choose(ctx: &mut Ctx<'_>, id: ObjectId, wish: &Wish) -> Talent {
    let (mut no_power, mut no_feat) = (false, false);
    while !(no_power && no_feat) {
        let is_feat = ctx.world.random.effects.below(2) != 0;
        if is_feat && !no_feat {
            if wish.without == (FEAT, -1) {
                // An oddity of the original: whoever leaves out no feat in particular gets no power after this.
                no_power = true;
            }
            if let Some(feat) = pick(ctx, feats(ctx.world, ctx.content, id, wish)) {
                return feat;
            }
            no_feat = true;
        } else if !is_feat && !no_power {
            for find in [abilities, learned_powers, item_powers] {
                if let Some(power) = pick(ctx, find(ctx.world, ctx.content, id, wish)) {
                    return power;
                }
            }
            no_power = true;
        }
    }
    Talent::default()
}

/// Lets chance decide between several.
fn pick(ctx: &mut Ctx<'_>, talents: Vec<Talent>) -> Option<Talent> {
    if talents.is_empty() {
        return None;
    }
    let place = ctx.world.random.effects.below(talents.len() as i32);
    talents.get(place as usize).copied()
}

/// Keeps the strongest ones, if a script wants those, or all.
fn strongest(found: Vec<(i32, Talent)>, wish: &Wish) -> Vec<Talent> {
    let most = found.iter().map(|(strength, _)| *strength).max();
    let is_wanted = |strength: i32| !wish.is_strongest || Some(strength) == most;
    found.into_iter().filter(|(strength, _)| is_wanted(*strength)).map(|(_, talent)| talent).collect()
}

/// The abilities of the creature's own (K1 0x005ab9e0).
fn abilities(world: &World, content: &Content, id: ObjectId, wish: &Wish) -> Vec<Talent> {
    let Some(creature) = world.objects.get(id).and_then(Object::creature) else { return Vec::new() };
    let found = creature.abilities.iter().filter(|ability| ability.is_ready).filter_map(|ability| {
        let power = content.rules()?.power(ability.power)?;
        let is_fitting = power.talent.is_in(wish.group) && !power.is_never_chosen();
        let (multi_class, caster_level) = (OWN_ABILITY, ability.level);
        let talent = Talent { multi_class, caster_level, ..new(POWER, ability.power.0) };
        (is_fitting && has(world, content, id, POWER, talent.id)).then_some((power.talent.max_challenge, talent))
    });
    strongest(found.collect(), wish)
}

/// The powers that the creature has learned, as a member of the first class that has a fitting one (K1 0x005afa30,
/// 0x005ac5d0).
fn learned_powers(world: &World, content: &Content, id: ObjectId, wish: &Wish) -> Vec<Talent> {
    let Some((creature, rules)) = world.objects.get(id).and_then(Object::creature).zip(content.rules()) else {
        return Vec::new();
    };
    let classes = (0..).zip(&creature.sheet.classes);
    let users = classes.filter(|(_, class)| rules.class(class.class).is_some_and(|class| class.uses_force));
    let of_class = |(place, class): (u8, &ke_rules::ClassLevels)| {
        let is_fitting = |power: &&PowerId| {
            let fits = rules.power(**power).is_some_and(|power| power.talent.is_in(wish.group));
            let is_allowed = wish.without != (POWER, i32::from(power.0));
            fits && is_allowed
                && can_afford(world, content, id, **power)
                && has(world, content, id, POWER, power.0.into())
        };
        let powers = class.powers.iter().filter(is_fitting);
        let mut found: Vec<_> = powers.map(|power| Talent { multi_class: place, ..new(POWER, power.0) }).collect();
        // The original means to look for the strongest one here as well, but forgets how strong the others were. So it is
        // always the last one.
        if wish.is_strongest && found.len() > 1 {
            found.drain(..found.len() - 1);
        }
        found
    };
    users.map(of_class).find(|found| !found.is_empty()).unwrap_or_default()
}

/// The powers of the creature's items. For those that it carries the original doesn't ask whether it is allowed to choose
/// them (K1 0x005abd00).
fn item_powers(world: &World, content: &Content, id: ObjectId, wish: &Wish) -> Vec<Talent> {
    let Some(creature) = world.objects.get(id).and_then(Object::creature) else { return Vec::new() };
    let talent = |offer: Offer| {
        let power = content.rules()?.power(offer.power).filter(|power| power.talent.is_in(wish.group))?;
        let (item, item_property) = (offer.item, offer.property);
        let talent = Talent { item, item_property, multi_class: NO_CLASS, ..new(POWER, offer.power.0) };
        Some((power, talent))
    };
    let is_allowed = |(power, talent): &(&ke_rules::Power, Talent)| {
        !power.is_never_chosen() && wish.without != (POWER, talent.id) && has(world, content, id, POWER, talent.id)
    };
    let worn = worn(world, creature).filter_map(talent).filter(is_allowed);
    let found = worn.chain(carried(world, content, id).into_iter().filter_map(talent));
    strongest(found.map(|(power, talent)| (power.talent.max_challenge, talent)).collect(), wish)
}

/// The creature's feats (K1 0x005ac370).
fn feats(world: &World, content: &Content, id: ObjectId, wish: &Wish) -> Vec<Talent> {
    let Some(creature) = world.objects.get(id).and_then(Object::creature) else { return Vec::new() };
    let found = creature.sheet.feats.iter().filter_map(|feat| {
        let rule = content.rules()?.feat(*feat).filter(|rule| rule.talent.is_in(wish.group))?;
        let talent = new(FEAT, feat.0);
        let is_allowed = wish.without != (FEAT, talent.id) && has(world, content, id, FEAT, talent.id);
        is_allowed.then_some((rule.talent.max_challenge, talent))
    });
    strongest(found.collect(), wish)
}

fn new(kind: i32, number: u16) -> Talent {
    Talent { kind, id: number.into(), ..Talent::default() }
}

/// The group that a talent belongs to (K1 0x00544d70).
pub(super) fn category(content: &Content, talent: &Talent) -> i32 {
    let Some((rules, number)) = content.rules().zip(u16::try_from(talent.id).ok()) else { return 0 };
    let found = match talent.kind {
        POWER => rules.power(PowerId(number)).map(|power| power.talent),
        FEAT => rules.feat(FeatId(number)).map(|feat| feat.talent),
        _ => None,
    };
    found.map_or(0, |talent| talent.category)
}
