use crate::property::Property;
use crate::{
    Ability, BaseItem, BaseItemId, Change, Creature, DamageTypes, Effect, EffectKind, FeatId, Immunity, ItemKey, Pool,
    PowerId, Race, Rules, Slot, Source, Versus, WeaponPlace, Wearer, Wield,
};

/// An item as far as the rules go.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: ItemKey,
    pub base: BaseItemId,
    pub properties: Vec<ItemProperty>,
    /// The rows of `upgrade.2da` that are built in, as a set of bits.
    pub upgrades: u32,
}

/// A property of an item, and what it needs to work.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemProperty {
    pub property: Property,
    /// The row of `upgrade.2da` that has to be built in. `None` for a property that the item always has.
    pub upgrade: Option<u8>,
}

impl Item {
    /// The properties at work: the item's own, and those of the upgrades that are built in. K1 0x00553bb0.
    pub fn active(&self) -> impl Iterator<Item = &Property> {
        let works = |upgrade: u8| self.upgrades.checked_shr(upgrade.into()).is_some_and(|bits| bits & 1 != 0);
        self.properties.iter().filter(move |entry| entry.upgrade.is_none_or(works)).map(|entry| &entry.property)
    }

    /// Whether a property that `matches` is at work.
    pub fn has(&self, matches: impl FnMut(&Property) -> bool) -> bool {
        self.active().any(matches)
    }

    /// Whether it is meant for somebody. K2 asks after [`Creature::can_wear`]; K1 has no such items.
    ///
    /// # Errors
    ///
    /// Says what is wrong with him. K2 0x005d3b60 and 0x005d3c90.
    pub fn is_for(&self, person: Person) -> Result<(), WearError> {
        // Someone of the third gender, which is both, passes for a man and for a woman.
        let is_other = |gender| gender != person.gender && (gender > 1 || person.gender != 2);
        if self.has(|property| matches!(property, Property::LimitGender(gender) if is_other(*gender))) {
            return Err(WearError::WrongGender);
        }
        let is_limited = self.has(|property| matches!(property, Property::LimitPerson(_)));
        let is_named = self.has(|property| matches!(property, Property::LimitPerson(row) if Some(*row) == person.row));
        if is_limited && !is_named { Err(WearError::WrongPerson) } else { Ok(()) }
    }
}

/// What a creature wears.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Equipment(Vec<(Slot, Item)>);

impl Equipment {
    /// What is worn in `slot`.
    pub fn get(&self, slot: Slot) -> Option<&Item> {
        self.0.iter().find(|(worn, _)| *worn == slot).map(|(_, item)| item)
    }

    /// Puts an item into `slot` and gives back what was there.
    pub fn put(&mut self, slot: Slot, item: Item) -> Option<Item> {
        let old = self.take(slot);
        let place = self.0.partition_point(|(worn, _)| *worn < slot);
        self.0.insert(place, (slot, item));
        old
    }

    /// Takes off what is worn in `slot`.
    pub fn take(&mut self, slot: Slot) -> Option<Item> {
        let place = self.0.iter().position(|(worn, _)| *worn == slot)?;
        Some(self.0.remove(place).1)
    }

    /// Everything that is worn, by the number of the slot.
    pub fn iter(&self) -> impl Iterator<Item = (Slot, &Item)> {
        self.0.iter().map(|(slot, item)| (*slot, item))
    }
}

/// Why someone can't wear an item. K1 0x0051aa60.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WearError {
    /// The item isn't made for this place.
    WrongPlace,
    /// This feat is missing, which the kind of item needs.
    NeedsFeat(FeatId),
    /// The item is for another side of the Force.
    WrongAlignment,
    /// The item is for other classes.
    WrongClass,
    /// The item is for droids and not for humans, or the other way round.
    WrongRace,
    /// This feat is missing, which the item itself needs.
    LimitedToFeat(FeatId),
    /// The item is for men or for women.
    WrongGender,
    /// The item is for somebody else.
    WrongPerson,
    /// The score of this ability is too low for the item.
    NeedsAbility(Ability),
}

/// Who somebody is, for the items of K2 that are made for one person or gender.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Person {
    /// The row of `gender.2da`.
    pub gender: u8,
    /// The row of `iprp_pc.2da` that names him. 0 is the player's own character.
    pub row: Option<u16>,
}

/// What happens to the weapons that are held when another one is taken in hand. K1 0x00510cd0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Grip {
    /// It goes into this hand, which is free.
    Free(Slot),
    /// It takes the place of what is in this hand.
    Swaps(Slot),
    /// It goes into the right hand, and both hands have to be free for it.
    SwapsBoth,
}

impl Rules {
    /// The effects of `item` on whoever wears it in `slot`, in the order in which the original applies them.
    ///
    /// K1 0x004ea9f0 has the list of the functions that do it.
    pub fn worn_effects(&self, item: &Item, slot: Slot) -> Vec<Effect> {
        let Some(base) = self.base_item(item.base) else { return vec![] };
        let weapon = slot.weapon_place();
        let two_ends = base.wield == Some(Wield::TwoHanded);
        let mut kinds = Vec::new();
        // The other end of a staff counts as the weapon of the other hand, and gets its effect first.
        let for_weapon = |kind: &dyn Fn(Option<WeaponPlace>) -> EffectKind| {
            let ends = two_ends.then_some(Some(WeaponPlace::OffHand)).into_iter().chain([weapon]);
            ends.map(kind).collect::<Vec<_>>()
        };
        for property in item.active() {
            let attack = |change, amount, versus| move |weapon| EffectKind::Attack { change, amount, weapon, versus };
            let damage = |change, bonus, types, versus| {
                move |weapon| EffectKind::Damage { change, bonus, types, weapon, versus }
            };
            let everyone = Versus::default();
            let (up, down) = (Change::Increase, Change::Decrease);
            match *property {
                Property::Ability { ability, amount } => {
                    kinds.push(EffectKind::Ability { change: up, ability, amount });
                }
                Property::AbilityPenalty { ability, amount } => {
                    kinds.push(EffectKind::Ability { change: down, ability, amount });
                }
                Property::Defence { amount, versus, against } => {
                    let part = base.defence_part;
                    kinds.push(EffectKind::Defence { change: up, part, amount, versus, against });
                }
                Property::DefencePenalty { part, amount } => {
                    kinds.push(EffectKind::Defence { change: down, part, amount, versus: everyone, against: None });
                }
                Property::Enhancement { amount, damage: bonus, versus } if amount != 0 => {
                    kinds.extend(for_weapon(&attack(up, amount, versus)));
                    kinds.extend(for_weapon(&damage(up, bonus, base.damage, versus)));
                }
                Property::Attack { amount, versus } => kinds.extend(for_weapon(&attack(up, amount, versus))),
                Property::AttackPenalty { amount } => kinds.extend(for_weapon(&attack(down, amount, everyone))),
                Property::Damage { bonus, types, versus } => {
                    kinds.extend(for_weapon(&damage(up, bonus, types, versus)));
                }
                Property::DamagePenalty { bonus } => {
                    kinds.extend(for_weapon(&damage(down, bonus, base.damage, everyone)));
                }
                Property::DamageImmunity { types, percent } => {
                    kinds.push(EffectKind::DamageImmunity { change: up, types, percent });
                }
                Property::DamageVulnerability { types, percent } => {
                    kinds.push(EffectKind::DamageImmunity { change: down, types, percent });
                }
                Property::DamageReduction { amount, power } => {
                    kinds.push(EffectKind::DamageReduction { amount, power, left: None });
                }
                Property::DamageResistance { types, amount } => {
                    let weak_to = DamageTypes::NONE;
                    kinds.push(EffectKind::DamageResistance { types, amount, left: None, weak_to, is_shield: false });
                }
                Property::BonusFeat(feat) => kinds.push(EffectKind::BonusFeat(feat)),
                Property::Save { save, amount } => {
                    kinds.push(EffectKind::Save { change: up, save, amount, against: None, versus: everyone });
                }
                Property::SavePenalty { save, amount } => {
                    kinds.push(EffectKind::Save { change: down, save, amount, against: None, versus: everyone });
                }
                Property::Skill { skill, amount } => {
                    kinds.push(EffectKind::Skill { change: up, skill: Some(skill), amount, versus: everyone });
                }
                Property::SkillPenalty { skill, amount } => {
                    kinds.push(EffectKind::Skill { change: down, skill: Some(skill), amount, versus: everyone });
                }
                Property::Immunity(to) => kinds.push(EffectKind::Immunity { to, versus: everyone }),
                Property::DrainImmunity => {
                    kinds.extend(immunities([Immunity::NegativeLevel, Immunity::AbilityDecrease]))
                }
                // K1 0x004e6ad0.
                Property::FreedomOfMovement => kinds.extend(immunities([
                    Immunity::Paralysis,
                    Immunity::Slow,
                    Immunity::Entangle,
                    Immunity::MovementSpeedDecrease,
                ])),
                Property::ForceResistance(amount) => {
                    kinds.push(EffectKind::ForceResistance { change: up, amount });
                }
                Property::Regeneration(amount) => {
                    kinds.push(EffectKind::Regeneration { pool: Pool::HitPoints, amount, interval: 6000 });
                }
                Property::ForceRegeneration(amount) => {
                    kinds.push(EffectKind::Regeneration { pool: Pool::ForcePoints, amount, interval: 6000 });
                }
                Property::BoltDeflection(amount) => kinds.push(EffectKind::BoltDeflection { change: up, amount }),
                Property::BoltDeflectionPenalty(amount) => {
                    kinds.push(EffectKind::BoltDeflection { change: down, amount });
                }
                _ => {}
            }
        }
        // An amount of 0 makes no effect.
        kinds.retain(|kind| !kind.is_refused(false, |_| false) && !does_nothing(kind));
        let source = Source { item: Some(item.key), spell: None };
        kinds.into_iter().map(|kind| Effect { kind, source }).collect()
    }

    /// Puts `item` on, and gives back what has to make way for it. A weapon may go into the other hand, or push both weapons
    /// out. When it finds no hand it comes back itself.
    pub fn put_on(&self, equipment: &mut Equipment, item: Item, slot: Slot) -> Vec<Item> {
        let Some((right, left)) = slot.weapon_set() else {
            return equipment.put(slot, item).into_iter().collect();
        };
        match self.grip(equipment, item.base, slot) {
            None => vec![item],
            Some(Grip::Free(slot) | Grip::Swaps(slot)) => equipment.put(slot, item).into_iter().collect(),
            Some(Grip::SwapsBoth) => {
                let left = equipment.take(left);
                equipment.put(right, item).into_iter().chain(left).collect()
            }
        }
    }

    /// Where a weapon goes that is taken in `hand`, and what it replaces. `None` when that isn't possible, which only
    /// happens when the left hand holds something and the right one nothing. The second set of K2 has the same rule for
    /// itself (K2 0x005bd3e0).
    pub fn grip(&self, equipment: &Equipment, weapon: BaseItemId, hand: Slot) -> Option<Grip> {
        let held = |slot| equipment.get(slot);
        let new = self.base_item(weapon)?;
        let (right, left) = hand.weapon_set()?;
        let Some(first) = held(right) else {
            return held(left).is_none().then_some(Grip::Free(right));
        };
        let first = self.base_item(first.base)?;
        if new.needs_both_hands() {
            return Some(Grip::SwapsBoth);
        }
        let alike = first.is_ranged == new.is_ranged;
        Some(match held(left) {
            Some(_) if alike => Grip::Swaps(hand),
            Some(_) => Grip::SwapsBoth,
            None if alike && first.can_be_paired() && hand == left => Grip::Free(left),
            None => Grip::Swaps(right),
        })
    }
}

impl Creature<'_> {
    /// Whether it can wear `item` in `slot`. What else it wears there doesn't matter; see [`Rules::put_on`].
    ///
    /// # Errors
    ///
    /// Says what is in the way, the first thing that the original would name. K1 0x0051aa60.
    pub fn can_wear(&self, item: &Item, slot: Slot) -> Result<(), WearError> {
        let base = self.rules.base_item(item.base).filter(|base| base.slots != 0).ok_or(WearError::WrongPlace)?;
        self.meets_limits(item, base)?;
        // What fits into a hand fits into the same hand of the second set. K2 0x005bd6a0.
        let place = match slot {
            Slot::RightWeapon2 => Slot::RightWeapon,
            Slot::LeftWeapon2 => Slot::LeftWeapon,
            slot => slot,
        };
        if base.slots & place.mask() == 0 { Err(WearError::WrongPlace) } else { Ok(()) }
    }

    /// Whether it can use `item` at all, also one that isn't worn. A weapon can be one size larger than its user. K1
    /// 0x0051b440.
    pub fn can_use(&self, item: &Item) -> bool {
        self.rules.base_item(item.base).is_some_and(|base| {
            let is_too_big = base.is_weapon && i32::from(base.size) - i32::from(self.size) > 1;
            !is_too_big && self.meets_limits(item, base).is_ok()
        })
    }

    /// Whether nothing speaks against it but the place. Only for what can be worn it needs to be trained.
    fn meets_limits(&self, item: &Item, base: &BaseItem) -> Result<(), WearError> {
        // Someone who can use everything passes all limits but those of race. K1 0x005145a0, 0x00518210 and 0x00514650.
        let proficient = self.has_feat(FeatId::PROFICIENCY_ALL);
        if !proficient {
            let mut required = base.required_feats.iter().filter(|_| base.slots != 0);
            if let Some(feat) = required.find(|feat| !self.has_feat(**feat)) {
                return Err(WearError::NeedsFeat(*feat));
            }
            let alignment = self.sheet.alignment.group();
            if item.has(|property| matches!(property, Property::LimitAlignment(group) if *group != alignment)) {
                return Err(WearError::WrongAlignment);
            }
            let mut classes = item.active().filter_map(|property| match property {
                Property::LimitClass(class) => Some(class),
                _ => None,
            });
            let limited = item.has(|property| matches!(property, Property::LimitClass(_)));
            if limited && !classes.any(|class| self.sheet.classes.iter().any(|entry| entry.class == *class)) {
                return Err(WearError::WrongClass);
            }
        }
        self.check_race(item, base)?;
        if !proficient {
            for property in item.active() {
                if let Property::LimitFeat(feat) = property
                    && !self.has_feat(*feat)
                {
                    return Err(WearError::LimitedToFeat(*feat));
                }
            }
        }
        for property in item.active() {
            if let Property::LimitAbility { ability, score } = *property {
                // K2 looks at the constitution where the item asks for intelligence (0x005d3ee0).
                let asked = if ability == Ability::Intelligence { Ability::Constitution } else { ability };
                if i32::from(self.sheet.abilities[asked]) < score {
                    return Err(WearError::NeedsAbility(ability));
                }
            }
        }
        Ok(())
    }

    /// K1 0x005182f0, K2 0x005d3650.
    fn check_race(&self, item: &Item, base: &BaseItem) -> Result<(), WearError> {
        let race = self.sheet.race;
        // An item with this power is for droids and humans, whatever its kind says.
        let for_all = item.has(|property| matches!(property, Property::Power { power: PowerId(129), .. }));
        let right_kind = match base.wearer {
            Wearer::Anyone => true,
            Wearer::Humans => race == Race::HUMAN,
            Wearer::Droids => race == Race::DROID,
        };
        let denied = base.denied_subraces.checked_shr(self.sheet.subrace.into()).is_some_and(|bits| bits & 1 != 0);
        let limited = item.has(|property| matches!(property, Property::LimitRace(_) | Property::LimitSubrace(_)));
        let named = item.has(|property| match *property {
            Property::LimitRace(named) => named == race,
            Property::LimitSubrace(named) => race != Race::DROID && named == self.sheet.subrace,
            _ => false,
        });
        if (right_kind || for_all) && !denied && (!limited || named) { Ok(()) } else { Err(WearError::WrongRace) }
    }
}

/// What an item costs before a shop changes the price: nothing for a plot item, and at least 1 for any other. `cost` is
/// the `AddCost` of the template, `factor` what a script has set for this kind of item. K1 0x00554000.
pub fn item_price(cost: u32, factor: f32, is_plot: bool) -> u32 {
    if is_plot { 0 } else { ((f64::from(factor) * f64::from(cost)) as u32).max(1) }
}

fn immunities<const N: usize>(immunities: [Immunity; N]) -> [EffectKind; N] {
    immunities.map(|to| EffectKind::Immunity { to, versus: Versus::default() })
}

/// The amounts that the original leaves out when it reads a property.
fn does_nothing(kind: &EffectKind) -> bool {
    match kind {
        EffectKind::Skill { amount, .. }
        | EffectKind::ForceResistance { amount, .. }
        | EffectKind::Regeneration { amount, .. }
        | EffectKind::BoltDeflection { amount, .. } => *amount == 0,
        EffectKind::Damage { bonus, .. } => bonus.max() == 0,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, item, rules, sheet};
    use crate::{Ability, Alignment, AlignmentGroup, ClassId, DamageBonus, DefencePart, Sheet, Skill};

    const SWORD: u16 = 0;
    const ARMOR: u16 = 1;
    const PLATING: u16 = 2;
    const PISTOL: u16 = 4;
    const STAFF: u16 = 5;

    /// What someone says to an item.
    fn check(sheet: &Sheet, item: &Item, slot: Slot) -> Result<(), WearError> {
        creature(&rules(), sheet, &Equipment::default(), &[]).can_wear(item, slot)
    }

    /// Someone of the light side with these feats.
    fn with_feats(feats: &[FeatId]) -> Sheet {
        Sheet { feats: feats.to_vec(), alignment: Alignment::new(80), ..sheet(0, 1) }
    }

    #[test]
    fn a_property_of_an_upgrade_works_once_it_is_built_in() {
        let keen = |upgrade| ItemProperty { property: Property::Keen, upgrade };
        let mut sword = Item { properties: vec![keen(Some(13))], ..item(1, SWORD, &[]) };
        assert_eq!(sword.active().count(), 0);
        sword.upgrades = 1 << 13;
        assert_eq!(sword.active().count(), 1);
        sword.properties = vec![keen(None), keen(Some(40))];
        assert_eq!(sword.active().count(), 1, "there are only 32 places for upgrades");
    }

    #[test]
    fn a_staff_gives_its_bonus_to_both_ends() {
        let rules = rules();
        let bonus = Property::Attack { amount: 2, versus: Versus::default() };
        let places = |base| {
            let effects = rules.worn_effects(&item(1, base, &[bonus]), Slot::RightWeapon);
            let place = |effect: &Effect| match effect.kind {
                EffectKind::Attack { weapon, amount: 2, .. } => weapon,
                _ => None,
            };
            effects.iter().map(place).collect::<Vec<_>>()
        };
        assert_eq!(places(SWORD), [Some(WeaponPlace::MainHand)]);
        assert_eq!(places(STAFF), [Some(WeaponPlace::OffHand), Some(WeaponPlace::MainHand)]);
    }

    #[test]
    fn armor_bonuses_are_dodge_and_gloves_only_help_bare_hands() {
        let rules = rules();
        let defence = Property::Defence { amount: 3, versus: Versus::default(), against: None };
        let effects = rules.worn_effects(&item(1, ARMOR, &[defence]), Slot::Body);
        assert!(matches!(effects[0].kind, EffectKind::Defence { part: DefencePart::Dodge, amount: 3, .. }));
        let attack = Property::Attack { amount: 1, versus: Versus::default() };
        let place = |slot| match rules.worn_effects(&item(1, 6, &[attack]), slot)[0].kind {
            EffectKind::Attack { weapon, .. } => weapon,
            _ => None,
        };
        assert_eq!([place(Slot::Hands), place(Slot::Head)], [Some(WeaponPlace::Hands), None]);
    }

    #[test]
    fn enhancement_does_the_damage_of_the_weapon() {
        let rules = rules();
        let damage = rules.damage_bonus(2);
        let enhancement = Property::Enhancement { amount: 2, damage, versus: Versus::default() };
        let effects = rules.worn_effects(&item(1, SWORD, &[enhancement]), Slot::RightWeapon);
        assert_eq!(effects.len(), 2);
        assert!(
            matches!(effects[1].kind, EffectKind::Damage { types: DamageTypes::SLASHING, bonus, .. } if bonus == damage)
        );
    }

    #[test]
    fn an_amount_of_nothing_makes_no_effect() {
        let nothing = [
            Property::Ability { ability: Ability::Wisdom, amount: 0 },
            Property::Skill { skill: Skill::Repair, amount: 0 },
            Property::Regeneration(0),
            Property::Damage { bonus: DamageBonus::default(), types: DamageTypes::FIRE, versus: Versus::default() },
        ];
        assert_eq!(rules().worn_effects(&item(1, ARMOR, &nothing), Slot::Body), []);
    }

    #[test]
    fn an_item_asks_for_feats_and_a_place() {
        let sword = item(1, SWORD, &[]);
        let trained = with_feats(&[FeatId(1)]);
        assert_eq!(check(&trained, &sword, Slot::RightWeapon), Ok(()));
        assert_eq!(check(&trained, &sword, Slot::Head), Err(WearError::WrongPlace));
        assert_eq!(check(&with_feats(&[]), &sword, Slot::RightWeapon), Err(WearError::NeedsFeat(FeatId(1))));
        let master = with_feats(&[FeatId::PROFICIENCY_ALL]);
        assert_eq!(check(&master, &sword, Slot::RightWeapon), Ok(()));
        assert_eq!(check(&master, &item(1, 7, &[]), Slot::Head), Err(WearError::WrongPlace), "no clothing");
    }

    #[test]
    fn who_can_use_an_item_needs_no_place_for_it() {
        let rules = rules();
        let equipment = Equipment::default();
        let can_use = |sheet: &Sheet, size: u8, item: &Item| {
            Creature { size, ..creature(&rules, sheet, &equipment, &[]) }.can_use(item)
        };
        let (medpac, sword) = (item(1, 7, &[]), item(2, SWORD, &[]));
        let (peasant, trained) = (with_feats(&[]), with_feats(&[FeatId(1)]));
        assert!(can_use(&peasant, 3, &medpac) && !can_use(&peasant, 3, &sword));
        assert_eq!([3, 2, 1].map(|size| can_use(&trained, size, &sword)), [true, true, false]);
        let for_the_dark = item(1, 7, &[Property::LimitAlignment(AlignmentGroup::Dark)]);
        assert!(!can_use(&trained, 3, &for_the_dark));
        assert!(!can_use(&Sheet { race: Race::DROID, ..trained }, 3, &medpac), "droids need other medicine");
    }

    #[test]
    fn limits_name_who_may_wear_an_item() {
        let (scout, rogue) = (ClassId(1), ClassId(2));
        let check = |property: &[Property], class: ClassId| {
            let mut wearer = with_feats(&[FeatId(1)]);
            wearer.classes.extend(sheet(class.0, 1).classes);
            check(&wearer, &item(1, SWORD, property), Slot::RightWeapon)
        };
        assert_eq!(check(&[Property::LimitAlignment(AlignmentGroup::Dark)], rogue), Err(WearError::WrongAlignment));
        assert_eq!(check(&[Property::LimitAlignment(AlignmentGroup::Light)], rogue), Ok(()));
        let both = [Property::LimitClass(scout), Property::LimitClass(rogue)];
        assert_eq!([check(&both, rogue), check(&both, ClassId(3))], [Ok(()), Err(WearError::WrongClass)]);
        assert_eq!(check(&[Property::LimitFeat(FeatId(3))], rogue), Err(WearError::LimitedToFeat(FeatId(3))));
        assert_eq!(check(&[Property::LimitRace(Race::DROID)], rogue), Err(WearError::WrongRace));
    }

    #[test]
    fn droids_and_humans_have_their_own_armor() {
        let human = with_feats(&[FeatId(1)]);
        let droid = Sheet { race: Race::DROID, ..human.clone() };
        let armor = |base, wearer: &Sheet| check(wearer, &item(1, base, &[]), Slot::Body);
        assert_eq!([armor(ARMOR, &human), armor(PLATING, &droid)], [Ok(()), Ok(())]);
        assert_eq!([armor(ARMOR, &droid), armor(PLATING, &human)], [Err(WearError::WrongRace); 2]);
        let wookiee = Sheet { subrace: 1, ..human.clone() };
        assert_eq!(armor(ARMOR, &wookiee), Err(WearError::WrongRace), "denied to the subrace with bit 1");
        let shared = item(1, PLATING, &[Property::Power { power: PowerId(129), uses: crate::Uses::Unlimited }]);
        assert_eq!(check(&human, &shared, Slot::Body), Ok(()));
    }

    #[test]
    fn the_second_game_also_asks_for_a_subrace_and_a_score() {
        let man = with_feats(&[FeatId(1)]);
        let wear =
            |properties: &[Property], wearer: &Sheet| check(wearer, &item(1, SWORD, properties), Slot::RightWeapon);
        let for_wookiees = [Property::LimitSubrace(1)];
        let wookiee = Sheet { subrace: 1, ..man.clone() };
        assert_eq!([wear(&for_wookiees, &man), wear(&for_wookiees, &wookiee)], [Err(WearError::WrongRace), Ok(())]);
        let either = [Property::LimitSubrace(1), Property::LimitRace(Race::HUMAN)];
        assert_eq!(wear(&either, &man), Ok(()), "one of the names is enough");

        let for_the = |ability| [Property::LimitAbility { ability, score: 14 }];
        let mut tough = man;
        tough.abilities[Ability::Constitution] = 14;
        assert_eq!(wear(&for_the(Ability::Wisdom), &tough), Err(WearError::NeedsAbility(Ability::Wisdom)));
        assert_eq!(wear(&for_the(Ability::Constitution), &tough), Ok(()));
        assert_eq!(wear(&for_the(Ability::Intelligence), &tough), Ok(()), "the wrong score is looked at");
    }

    #[test]
    fn some_items_are_for_one_gender_or_person() {
        let is_for = |properties: &[Property], gender, row| item(1, SWORD, properties).is_for(Person { gender, row });
        let for_women = [Property::LimitGender(1)];
        let answers = [0, 1, 2].map(|gender| is_for(&for_women, gender, None));
        assert_eq!(answers, [Err(WearError::WrongGender), Ok(()), Ok(())], "the third gender is both");
        let for_two = [Property::LimitPerson(0), Property::LimitPerson(4)];
        let answers = [None, Some(0), Some(4), Some(5)].map(|row| is_for(&for_two, 0, row));
        assert_eq!(answers, [Err(WearError::WrongPerson), Ok(()), Ok(()), Err(WearError::WrongPerson)]);
    }

    #[test]
    fn a_new_weapon_pushes_out_what_it_has_no_hand_for() {
        let rules = rules();
        let mut equipment = Equipment::default();
        let mut take = |key, base, slot| {
            let out = rules.put_on(&mut equipment, item(key, base, &[]), slot);
            let held = |slot| equipment.get(slot).map(|item| item.key.0);
            (out.iter().map(|item| item.key.0).collect::<Vec<_>>(), held(Slot::RightWeapon), held(Slot::LeftWeapon))
        };
        assert_eq!(take(1, SWORD, Slot::LeftWeapon), (vec![], Some(1), None), "the right hand comes first");
        assert_eq!(take(2, SWORD, Slot::LeftWeapon), (vec![], Some(1), Some(2)));
        assert_eq!(take(3, SWORD, Slot::LeftWeapon), (vec![2], Some(1), Some(3)));
        assert_eq!(take(4, STAFF, Slot::RightWeapon), (vec![1, 3], Some(4), None));
        assert_eq!(take(5, ARMOR, Slot::Body), (vec![], Some(4), None));
    }

    #[test]
    fn a_weapon_finds_its_hand() {
        let rules = rules();
        let holding = |right: Option<u16>, left: Option<u16>| {
            let mut equipment = Equipment::default();
            right.map(|base| equipment.put(Slot::RightWeapon, item(1, base, &[])));
            left.map(|base| equipment.put(Slot::LeftWeapon, item(2, base, &[])));
            equipment
        };
        let grip = |right, left, new, hand| rules.grip(&holding(right, left), BaseItemId(new), hand);
        let (right, left) = (Slot::RightWeapon, Slot::LeftWeapon);
        assert_eq!(grip(None, None, SWORD, left), Some(Grip::Free(right)), "the right hand comes first");
        assert_eq!(grip(Some(SWORD), None, SWORD, left), Some(Grip::Free(left)));
        assert_eq!(grip(Some(SWORD), None, PISTOL, left), Some(Grip::Swaps(right)), "no blade beside a blaster");
        assert_eq!(grip(Some(STAFF), None, SWORD, left), Some(Grip::Swaps(right)), "a staff needs both hands");
        assert_eq!(grip(Some(SWORD), Some(SWORD), SWORD, left), Some(Grip::Swaps(left)));
        assert_eq!(grip(Some(SWORD), Some(SWORD), PISTOL, left), Some(Grip::SwapsBoth));
        assert_eq!(grip(Some(SWORD), None, STAFF, right), Some(Grip::SwapsBoth));
        assert_eq!(grip(None, Some(SWORD), SWORD, right), None);
    }

    #[test]
    fn the_second_set_of_weapons_minds_only_itself() {
        let rules = rules();
        let mut equipment = Equipment::default();
        equipment.put(Slot::RightWeapon, item(1, STAFF, &[]));
        let mut take = |key, base, slot| {
            let out = rules.put_on(&mut equipment, item(key, base, &[]), slot);
            let held = [Slot::RightWeapon, Slot::RightWeapon2, Slot::LeftWeapon2];
            let held = held.map(|slot| equipment.get(slot).map_or(0, |item| item.key.0));
            (out.iter().map(|item| item.key.0).collect::<Vec<_>>(), held)
        };
        assert_eq!(take(2, SWORD, Slot::LeftWeapon2), (vec![], [1, 2, 0]), "the right hand comes first here, too");
        assert_eq!(take(3, SWORD, Slot::LeftWeapon2), (vec![], [1, 2, 3]));
        assert_eq!(take(4, STAFF, Slot::RightWeapon2), (vec![2, 3], [1, 4, 0]));
        let trained = with_feats(&[FeatId(1)]);
        assert_eq!(check(&trained, &item(5, SWORD, &[]), Slot::LeftWeapon2), Ok(()));
        assert_eq!(check(&trained, &item(5, STAFF, &[]), Slot::LeftWeapon2), Err(WearError::WrongPlace));
    }

    #[test]
    fn equipment_keeps_one_item_in_each_place() {
        let mut equipment = Equipment::default();
        assert_eq!(equipment.put(Slot::Belt, item(1, ARMOR, &[])), None);
        equipment.put(Slot::Head, item(2, ARMOR, &[]));
        let old = equipment.put(Slot::Belt, item(3, ARMOR, &[]));
        assert_eq!(old.map(|item| item.key), Some(ItemKey(1)));
        assert_eq!(
            equipment.iter().map(|(slot, item)| (slot, item.key.0)).collect::<Vec<_>>(),
            [(Slot::Head, 2), (Slot::Belt, 3)]
        );
        assert_eq!(equipment.take(Slot::Head).map(|item| item.key), Some(ItemKey(2)));
        assert!(equipment.get(Slot::Head).is_none());
    }

    #[test]
    fn a_plot_item_is_worth_nothing_and_any_other_something() {
        assert_eq!([item_price(100, 1.0, true), item_price(100, 1.0, false), item_price(0, 1.0, false)], [0, 100, 1]);
        assert_eq!(item_price(10, 0.7, false), 6, "0.7 is stored a little too small");
    }
}
