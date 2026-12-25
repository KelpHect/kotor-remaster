//! What a creature picks for itself: the best weapon and the best armor that it has.

use ke_frame::ObjectId;
use ke_rules::{Creature, Dice, Equipment, Grip, Hand, Hit, Slot, Strike, Weighting};

use super::inventory::{Stow, carried, item, stow};
use super::task::{self, When};
use super::{base, wear};
use crate::content::Content;
use crate::object::{by_rules, by_rules_wearing};
use crate::world::World;

/// Dice that always show the most.
struct Highest;

impl Dice for Highest {
    fn draw(&mut self) -> u16 {
        u16::MAX
    }

    fn below(&mut self, limit: u16) -> i32 {
        i32::from(limit.saturating_sub(1))
    }
}

/// The most damage that a creature can do with the weapon in one hand (K1 0x005a9050).
fn most_damage(world: &World, content: &Content, by: &Creature<'_>, hand: Hand, target: ObjectId) -> i32 {
    let protection = by_rules(world, content, target, |target| (target.protection(), target.as_opponent()));
    let (mut protection, opponent) = protection.unzip();
    let hit = Hit {
        strike: by.strike(hand, false),
        is_critical: false,
        is_sneak_attack: false,
        combat_move: None,
        weighting: Weighting::None,
        opponent,
    };
    by.roll_damage(&hit, protection.get_or_insert_default(), &mut Highest).damage.total
}

/// Whether the weapon in a hand can hurt a target at all (K1 0x004edb20).
pub(super) fn can_hurt(world: &World, content: &Content, who: ObjectId, hand: Hand, target: ObjectId) -> bool {
    let is_safe = world.objects.get(target).is_some_and(|target| target.plot);
    let damage = by_rules(world, content, who, |by| {
        let hand = if by.equipment.get(Slot::LeftWeapon).is_some() { hand } else { Hand::Main };
        most_damage(world, content, by, hand, target)
    });
    !is_safe && damage.is_some_and(|damage| damage > 0)
}

/// What a creature has on, without what is in `empty`.
fn without(world: &World, content: &Content, who: ObjectId, empty: &[Slot]) -> Option<Equipment> {
    let mut equipment = wear::equipment(world, content.rules()?, who);
    for slot in empty {
        equipment.take(*slot);
    }
    Some(equipment)
}

/// The weapons that a creature could take in `slot` once `empty` are free: first the one that is there, then what it
/// carries. Each comes with what the creature would wear then.
fn candidates(
    world: &World,
    content: &Content,
    who: ObjectId,
    slot: Slot,
    empty: &[Slot],
) -> Vec<(ObjectId, Equipment)> {
    let (Some(rules), Some(free)) = (content.rules(), without(world, content, who, empty)) else { return Vec::new() };
    let held = world.objects.get(who).and_then(|object| object.creature()?.goods.worn.get(slot));
    let carried = carried(world, who).map(|items| items.items()).unwrap_or_default();
    let would_wear = |id: &ObjectId| {
        let item = item(world, *id)?;
        let grip = wear::fit_beside(world, content, who, *id, slot, &free);
        if !base(content, item)?.is_weapon || !matches!(grip, Ok(Grip::Free(_))) {
            return None;
        }
        let mut equipment = free.clone();
        equipment.put(slot, item.rule(*id, rules));
        Some((*id, equipment))
    };
    held.iter().chain(carried).filter_map(would_wear).collect()
}

/// Puts the weapon in a hand away.
fn put_away(world: &mut World, content: &Content, who: ObjectId, slot: Slot) {
    let held = world.objects.get(who).and_then(|object| object.creature()?.goods.worn.get(slot));
    if let Some(held) = held {
        wear::undress(world, content, who, held);
        stow(world, content, who, held, Stow { stacks: false, tells: false, is_new: true });
    }
}

fn is_ranged(world: &World, content: &Content, id: ObjectId) -> bool {
    item(world, id).and_then(|item| base(content, item)).is_some_and(|base| base.is_ranged)
}

/// Lets a creature take the melee weapon that can do the most damage to a target (K1 0x00500e50, K2 0x00580330). Of equal
/// ones the last counts. A gun in the hand goes away first, even when there is nothing to take its place.
///
/// The original really puts on one after the other, and the module hears of each.
pub(super) fn take_melee_weapon(world: &mut World, content: &Content, who: ObjectId, hand: Hand, target: ObjectId) {
    let at = |world: &World, slot| world.objects.get(who).and_then(|object| object.creature()?.goods.worn.get(slot));
    let mut slot = match hand {
        Hand::Off => Slot::LeftWeapon,
        Hand::Main if at(world, Slot::CreatureLeft).is_some() => Slot::CreatureLeft,
        Hand::Main => Slot::RightWeapon,
    };
    if at(world, slot).is_some_and(|held| is_ranged(world, content, held)) {
        put_away(world, content, who, slot);
        if slot == Slot::RightWeapon {
            put_away(world, content, who, Slot::LeftWeapon);
        }
    }
    let right = at(world, Slot::RightWeapon).and_then(|right| base(content, item(world, right)?));
    if hand == Hand::Off && at(world, slot).is_none() && right.is_some_and(|right| right.needs_both_hands()) {
        slot = Slot::RightWeapon;
    }
    let mut best: Option<(i32, ObjectId)> = None;
    for (id, equipment) in candidates(world, content, who, slot, &[slot]) {
        if is_ranged(world, content, id) {
            continue;
        }
        let damage = by_rules_wearing(world, content, who, &equipment, |by| {
            // A weapon for the left hand is at most as big as its holder.
            let size = equipment.get(slot).and_then(|item| by.rules.base_item(item.base)).map_or(0, |base| base.size);
            let fits = hand == Hand::Main || (-2..=0).contains(&(i32::from(size) - i32::from(by.size)));
            fits.then(|| most_damage(world, content, by, hand, target))
        });
        if let Some(damage) = damage.flatten()
            && best.is_none_or(|(most, _)| damage >= most)
        {
            best = Some((damage, id));
        }
    }
    if let Some((_, best)) = best {
        task::put_on(world, content, who, best, slot, When::InRound);
    }
}

/// Lets a creature take the gun with which it hits a target best (K1 0x00501250, K2 0x00580900). Whether it takes
/// another one than it holds. The left hand is empty afterwards in any case.
pub(super) fn take_gun(world: &mut World, content: &Content, who: ObjectId, target: ObjectId) -> bool {
    let opponent = by_rules(world, content, target, |target| target.as_opponent());
    let bonus = |by: &Creature<'_>| by.attack_bonus(Strike::MainHand, opponent).total();
    let held = world.objects.get(who).and_then(|object| object.creature()?.goods.worn.get(Slot::RightWeapon));
    let gun = held.filter(|held| is_ranged(world, content, *held));
    let now = gun.and_then(|gun| Some((by_rules(world, content, who, bonus)?, gun)));
    // Without anything in the right hand the left one is in the way of everything.
    let hands: &[Slot] = if held.is_some() { &[Slot::RightWeapon, Slot::LeftWeapon] } else { &[] };
    let mut best = now;
    for (id, equipment) in candidates(world, content, who, Slot::RightWeapon, hands) {
        if !is_ranged(world, content, id) {
            continue;
        }
        let bonus = by_rules_wearing(world, content, who, &equipment, bonus);
        if let Some(bonus) = bonus.filter(|bonus| *bonus > best.map_or(-30, |(best, _)| best)) {
            best = Some((bonus, id));
        }
    }
    if held.is_some() {
        put_away(world, content, who, Slot::LeftWeapon);
    }
    let Some((_, best)) = best.filter(|(_, best)| Some(*best) != held) else { return false };
    task::put_on(world, content, who, best, Slot::RightWeapon, When::InRound);
    true
}

/// Lets a creature put on the armor that protects it best, of all that it carries itself (K1 0x004f3a60). Members of the
/// party carry nothing themselves.
pub(super) fn put_on_armor(world: &mut World, content: &Content, who: ObjectId) {
    let Some(goods) = world.objects.get(who).and_then(|object| object.creature()).map(|creature| &creature.goods)
    else {
        return;
    };
    let value = |id: ObjectId| item(world, id).map_or(0, |item| wear::armor_value(content, item, item.active()));
    let worn = goods.worn.get(Slot::Body);
    let mut best = (worn.map_or(0, value), worn);
    for id in goods.carried.items() {
        let is_armor = item(world, *id).and_then(|item| base(content, item)).is_some_and(|base| {
            // The kinds of clothes and armor.
            (31..=38).contains(&base.item_type)
        });
        if is_armor && wear::fit(world, content, who, *id, Slot::Body).is_ok() && value(*id) > best.0 {
            best = (value(*id), Some(*id));
        }
    }
    if let (_, Some(best)) = best {
        task::put_on(world, content, who, best, Slot::Body, When::InRound);
    }
}

/// Changes the weapons in the hands for those of the second set (K2 0x005df920).
pub(super) fn switch_weapons(world: &mut World, content: &Content, who: ObjectId) {
    let at = |world: &World, slot| world.objects.get(who).and_then(|object| object.creature()?.goods.worn.get(slot));
    let [right, left, second_right, second_left] =
        [Slot::RightWeapon, Slot::LeftWeapon, Slot::RightWeapon2, Slot::LeftWeapon2].map(|slot| at(world, slot));
    for held in [second_left, second_right, left, right].into_iter().flatten() {
        wear::take_off(world, content, who, held, false);
    }
    let places = [
        (second_right, Slot::RightWeapon),
        (second_left, Slot::LeftWeapon),
        (right, Slot::RightWeapon2),
        (left, Slot::LeftWeapon2),
    ];
    for (held, slot) in places {
        if let Some(held) = held {
            wear::put_on(world, content, who, held, slot);
        }
    }
}
