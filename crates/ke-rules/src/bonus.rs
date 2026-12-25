//! What effects add up to. The original does all of it in one function (K1 0x004f3fe0, K2 0x00582010), with other rules for
//! each kind of number. The rules are the same in both games, only the limits differ.

use crate::{Ability, Change, Danger, DefencePart, Effect, EffectKind, ItemKey, Opponent, Save, Skill, Source, Strike};
use crate::{DamageTypes, Versus};

/// How much effects can add to a number at most, and take from it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Limit {
    pub gain: i32,
    pub loss: i32,
}

impl Limit {
    pub const fn both(most: i32) -> Self {
        Self { gain: most, loss: most }
    }

    /// The difference, with both sides cut to the limit.
    pub fn cut(self, gain: i32, loss: i32) -> i32 {
        gain.min(self.gain) - loss.min(self.loss)
    }
}

/// What effects add to an ability score.
///
/// Of increases from one source only the largest counts. Decreases all count.
pub(crate) fn ability_bonus<'a>(effects: impl IntoIterator<Item = &'a Effect>, ability: Ability, limit: Limit) -> i32 {
    let (mut gain, mut loss) = (Tally::default(), 0);
    for effect in effects {
        match effect.kind {
            EffectKind::Ability { change, ability: of, amount } if of == ability => match change {
                Change::Increase => gain.keep_largest(Key::of(effect.source), amount),
                Change::Decrease => loss += amount,
            },
            _ => {}
        }
    }
    limit.cut(gain.total(), loss)
}

/// What effects add to an attack roll.
///
/// Every effect for one weapon counts. Of effects for all weapons only the largest of each power does; the item that an
/// effect comes from makes no difference here.
pub(crate) fn attack_bonus<'a>(
    effects: impl IntoIterator<Item = &'a Effect>,
    strike: Strike,
    opponent: Option<Opponent>,
    limit: Limit,
) -> i32 {
    let (mut gain, mut loss) = (Tally::default(), Tally::default());
    for effect in effects {
        let EffectKind::Attack { change, amount, weapon, versus } = effect.kind else { continue };
        if weapon.is_some_and(|place| !strike.uses(place)) || !versus.includes(opponent) {
            continue;
        }
        let tally = if change == Change::Increase { &mut gain } else { &mut loss };
        tally.keep_largest(if weapon.is_none() { effect.source.spell.map(Key::Spell) } else { None }, amount);
    }
    limit.cut(gain.total(), loss.total())
}

/// What effects add to a saving throw and what they take away, before the limit.
///
/// Of effects from one source only the largest counts. An effect against one danger counts only when that is what the
/// throw is `against`.
pub(crate) fn save_changes<'a>(
    effects: impl IntoIterator<Item = &'a Effect>,
    save: Save,
    against: Option<Danger>,
    opponent: Option<Opponent>,
) -> (i32, i32) {
    let counts = |of: Option<Save>, danger: Option<Danger>, versus: Versus| {
        of.is_none_or(|of| of == save) && (danger.is_none() || danger == against) && versus.includes(opponent)
    };
    by_source(effects, |kind| match *kind {
        EffectKind::Save { change, save, amount, against, versus } if counts(save, against, versus) => {
            Some((change, amount))
        }
        _ => None,
    })
}

/// What effects add to a skill. Of effects from one source only the largest counts.
pub(crate) fn skill_bonus<'a>(
    effects: impl IntoIterator<Item = &'a Effect>,
    skill: Skill,
    opponent: Option<Opponent>,
    limit: Limit,
) -> i32 {
    let (gain, loss) = by_source(effects, |kind| match *kind {
        EffectKind::Skill { change, skill: of, amount, versus }
            if of.is_none_or(|of| of == skill) && versus.includes(opponent) =>
        {
            Some((change, amount))
        }
        _ => None,
    });
    limit.cut(gain, loss)
}

/// What effects against everyone change about each part of a creature's defence.
///
/// Dodge bonuses add up, to 10 at most after the penalties. Of every other part the largest bonus and the largest penalty
/// count. K1 0x004d8d80, 0x004d8f80 and 0x004ed1d0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DefenceBonus {
    pub dodge: i32,
    pub natural: i32,
    pub armor: i32,
    pub shield: i32,
    pub deflection: i32,
}

impl DefenceBonus {
    /// The bonuses that `effects` give.
    pub fn new<'a>(effects: impl IntoIterator<Item = &'a Effect> + Clone) -> Self {
        let largest = |part, change| defence_effects(effects.clone(), part, change).max().unwrap_or(0);
        let net = |part| largest(part, Change::Increase) - largest(part, Change::Decrease);
        let sum = |change| defence_effects(effects.clone(), DefencePart::Dodge, change).sum::<i32>();
        Self {
            dodge: (sum(Change::Increase) - sum(Change::Decrease)).min(10),
            natural: net(DefencePart::Natural),
            armor: net(DefencePart::Armor),
            shield: net(DefencePart::Shield),
            deflection: net(DefencePart::Deflection),
        }
    }

    /// The bonuses against one attack, which is what an attack roll meets.
    ///
    /// Effects against some opponents join in here, but the original only counts part of them: those for natural armor,
    /// armor and shields change nothing, deflection penalties are forgotten, and a penalty to shields against some
    /// opponents is a bonus. K1 0x005ad0e0.
    pub fn versus<'a>(
        effects: impl IntoIterator<Item = &'a Effect> + Clone,
        opponent: Opponent,
        attack: DamageTypes,
    ) -> Self {
        let mut this = Self::new(effects.clone());
        this.deflection =
            defence_effects(effects.clone(), DefencePart::Deflection, Change::Increase).max().unwrap_or(0);
        let mut shield_penalty = 0;
        for effect in effects {
            let EffectKind::Defence { change, part, amount, versus, against } = effect.kind else { continue };
            let everyone = versus == Versus::default() && against.is_none();
            if everyone || !versus.includes(Some(opponent)) || against.is_some_and(|types| !guards(types, attack)) {
                continue;
            }
            match (part, change) {
                (DefencePart::Dodge, Change::Increase) => this.dodge += amount,
                (DefencePart::Dodge, Change::Decrease) => this.dodge -= amount,
                (DefencePart::Deflection, Change::Increase) => this.deflection = this.deflection.max(amount),
                (DefencePart::Shield, Change::Decrease) => shield_penalty = shield_penalty.max(amount),
                _ => {}
            }
        }
        this.deflection += shield_penalty;
        this
    }
}

/// Whether defence against `types` counts for an attack. The original compares the bits of the one with the numbers of the
/// other, so it is off by one kind. K1 0x005ad0e0.
fn guards(types: DamageTypes, attack: DamageTypes) -> bool {
    matches!((types.bits(), attack.bits()), (1, 0) | (2, 1) | (4, 2))
}

/// The amounts of the effects on one part of the defence that count against everyone.
fn defence_effects<'a>(
    effects: impl IntoIterator<Item = &'a Effect>,
    part: DefencePart,
    change: Change,
) -> impl Iterator<Item = i32> {
    effects.into_iter().filter_map(move |effect| match effect.kind {
        EffectKind::Defence { change: is, part: of, amount, versus, against: None }
            if is == change && of == part && versus == Versus::default() =>
        {
            Some(amount)
        }
        _ => None,
    })
}

/// The immunity to one kind of damage in percent, from -100 to 100. Effects add up in the order in which they came.
/// K1 0x004d9620, 0x004d9680 and 0x004caf20.
pub fn damage_immunity<'a>(effects: impl IntoIterator<Item = &'a Effect>, kind: usize) -> i32 {
    damage_immunity_of(effects.into_iter().map(|effect| &effect.kind), kind)
}

pub(crate) fn damage_immunity_of<'a>(effects: impl Iterator<Item = &'a EffectKind>, kind: usize) -> i32 {
    effects.fold(0, |total: i32, effect| match *effect {
        // An effect for several kinds changes only the first of them.
        EffectKind::DamageImmunity { change, types, percent } if types.iter().next() == Some(kind) => {
            let percent = if change == Change::Increase { percent } else { -percent };
            (total + percent).clamp(-100, 100)
        }
        _ => total,
    })
}

/// The resistance to Force powers: the largest increase less the largest decrease, and never negative. K1 0x005a5a60,
/// 0x004db180 and 0x004db210.
pub fn force_resistance<'a>(effects: impl IntoIterator<Item = &'a Effect>) -> i32 {
    let (mut gain, mut loss) = (0, 0);
    for effect in effects {
        match effect.kind {
            EffectKind::ForceResistance { change: Change::Increase, amount } => gain = amount.max(gain),
            EffectKind::ForceResistance { change: Change::Decrease, amount } => loss = amount.max(loss),
            _ => {}
        }
    }
    (gain.min(128) - loss.min(128)).max(0)
}

/// What the increases and the decreases add up to, of each source only the largest.
fn by_source<'a>(
    effects: impl IntoIterator<Item = &'a Effect>,
    counts: impl Fn(&EffectKind) -> Option<(Change, i32)>,
) -> (i32, i32) {
    let (mut gain, mut loss) = (Tally::default(), Tally::default());
    for effect in effects {
        match counts(&effect.kind) {
            Some((Change::Increase, amount)) => gain.keep_largest(Key::of(effect.source), amount),
            Some((Change::Decrease, amount)) => loss.keep_largest(Key::of(effect.source), amount),
            None => {}
        }
    }
    (gain.total(), loss.total())
}

/// What keeps effects apart.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Item(ItemKey),
    Spell(u16),
}

impl Key {
    /// The item, or else the power. An effect with neither stands alone.
    fn of(source: Source) -> Option<Self> {
        source.item.map(Self::Item).or(source.spell.map(Self::Spell))
    }
}

/// One amount for each source.
#[derive(Default)]
struct Tally(Vec<(Option<Key>, i32)>);

impl Tally {
    fn keep_largest(&mut self, key: Option<Key>, amount: i32) {
        match self.0.iter_mut().find(|(known, _)| key.is_some() && *known == key) {
            Some((_, largest)) => *largest = amount.max(*largest),
            None => self.0.push((key, amount)),
        }
    }

    fn total(&self) -> i32 {
        self.0.iter().map(|(_, amount)| amount).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AlignmentGroup, Race, WeaponPlace};

    const ITEM: Source = Source { item: Some(ItemKey(1)), spell: None };
    const OTHER_ITEM: Source = Source { item: Some(ItemKey(2)), spell: None };
    const POWER: Source = Source { item: None, spell: Some(12) };
    const NOTHING: Source = Source { item: None, spell: None };
    const DROID: Opponent = Opponent { race: Race::DROID, alignment: AlignmentGroup::Neutral };
    const LIMIT: Limit = Limit { gain: 20, loss: 30 };

    fn strength(change: Change, amount: i32, source: Source) -> Effect {
        Effect { kind: EffectKind::Ability { change, ability: Ability::Strength, amount }, source }
    }

    fn attack(amount: i32, weapon: Option<WeaponPlace>, source: Source) -> Effect {
        let kind = EffectKind::Attack { change: Change::Increase, amount, weapon, versus: Versus::default() };
        Effect { kind, source }
    }

    fn defence(part: DefencePart, change: Change, amount: i32) -> Effect {
        let kind = EffectKind::Defence { change, part, amount, versus: Versus::default(), against: None };
        Effect { kind, source: NOTHING }
    }

    #[test]
    fn two_items_add_up_but_one_item_counts_once() {
        let up = |amount, source| strength(Change::Increase, amount, source);
        let bonus = |effects: &[Effect], ability| ability_bonus(effects, ability, LIMIT);
        assert_eq!(bonus(&[up(2, ITEM), up(3, OTHER_ITEM)], Ability::Strength), 5);
        assert_eq!(bonus(&[up(2, ITEM), up(3, ITEM)], Ability::Strength), 3);
        assert_eq!(bonus(&[up(2, POWER), up(4, POWER), up(1, NOTHING), up(1, NOTHING)], Ability::Strength), 6);
        assert_eq!(bonus(&[up(2, ITEM)], Ability::Wisdom), 0);
    }

    #[test]
    fn ability_losses_from_one_source_all_count() {
        let down = |amount| strength(Change::Decrease, amount, POWER);
        assert_eq!(ability_bonus(&[down(2), down(2), down(3)], Ability::Strength, LIMIT), -7);
    }

    #[test]
    fn ability_changes_have_limits() {
        let many =
            |change| (0..10).map(move |item| strength(change, 5, Source { item: Some(ItemKey(item)), spell: None }));
        let bonus = |change| ability_bonus(&many(change).collect::<Vec<_>>(), Ability::Strength, LIMIT);
        assert_eq!([bonus(Change::Increase), bonus(Change::Decrease)], [20, -30]);
    }

    #[test]
    fn a_weapon_bonus_counts_for_its_own_hand() {
        let effects = [attack(2, Some(WeaponPlace::MainHand), ITEM), attack(1, Some(WeaponPlace::MainHand), ITEM)];
        let bonus = |strike| attack_bonus(&effects, strike, None, LIMIT);
        assert_eq!(bonus(Strike::MainHand), 3, "both properties of the weapon count");
        assert_eq!([bonus(Strike::ExtraMainHand), bonus(Strike::OffHand)], [3, 0]);
    }

    #[test]
    fn a_power_adds_to_attacks_once_and_items_every_time() {
        let effects = [attack(2, None, POWER), attack(4, None, POWER), attack(1, None, ITEM), attack(1, None, ITEM)];
        assert_eq!(attack_bonus(&effects, Strike::MainHand, None, LIMIT), 6);
    }

    #[test]
    fn a_save_against_one_danger_needs_that_danger() {
        let kind = EffectKind::Save {
            change: Change::Increase,
            save: None,
            amount: 4,
            against: Some(Danger::Fear),
            versus: Versus::default(),
        };
        let effects = [Effect { kind, source: ITEM }];
        let gain = |against| save_changes(&effects, Save::Will, against, None).0;
        assert_eq!([gain(Some(Danger::Fear)), gain(Some(Danger::Poison)), gain(None)], [4, 0, 0]);
    }

    #[test]
    fn a_skill_effect_for_all_skills_counts_for_each() {
        let kind = |change| EffectKind::Skill { change, skill: None, amount: 40, versus: Versus::default() };
        let effects = |change| [Effect { kind: kind(change), source: ITEM }];
        assert_eq!(skill_bonus(&effects(Change::Increase), Skill::Stealth, None, LIMIT), 20);
        assert_eq!(skill_bonus(&effects(Change::Decrease), Skill::Repair, None, LIMIT), -30);
    }

    #[test]
    fn dodge_adds_up_to_ten_and_armor_does_not_add_up() {
        let up = |part, amount| defence(part, Change::Increase, amount);
        let effects = [
            up(DefencePart::Dodge, 4),
            up(DefencePart::Dodge, 4),
            up(DefencePart::Dodge, 4),
            up(DefencePart::Armor, 2),
            up(DefencePart::Armor, 5),
            defence(DefencePart::Armor, Change::Decrease, 1),
        ];
        let bonus = DefenceBonus::new(&effects);
        assert_eq!((bonus.dodge, bonus.armor), (10, 4));
        let less = [&effects[..], &[defence(DefencePart::Dodge, Change::Decrease, 3)]].concat();
        assert_eq!(DefenceBonus::new(&less).dodge, 9, "the limit comes after the penalty");
    }

    #[test]
    fn defence_against_some_opponents_only_shows_when_they_attack() {
        let special = |part, change, amount| Effect {
            kind: EffectKind::Defence {
                change,
                part,
                amount,
                versus: Versus { race: Some(Race::DROID), alignment: None },
                against: None,
            },
            source: NOTHING,
        };
        let effects = [
            special(DefencePart::Dodge, Change::Increase, 3),
            special(DefencePart::Deflection, Change::Increase, 2),
            special(DefencePart::Armor, Change::Increase, 5),
            special(DefencePart::Shield, Change::Decrease, 1),
        ];
        assert_eq!(DefenceBonus::new(&effects), DefenceBonus::default());
        let bonus = DefenceBonus::versus(&effects, DROID, DamageTypes::PIERCING);
        assert_eq!(bonus, DefenceBonus { dodge: 3, deflection: 3, ..DefenceBonus::default() });
        let human = Opponent { race: Race::HUMAN, ..DROID };
        assert_eq!(DefenceBonus::versus(&effects, human, DamageTypes::PIERCING), DefenceBonus::default());
    }

    #[test]
    fn immunity_to_damage_adds_up_within_its_limits() {
        let immunity = |change, percent| Effect {
            kind: EffectKind::DamageImmunity { change, types: DamageTypes::FIRE | DamageTypes::ION, percent },
            source: ITEM,
        };
        let fire = DamageTypes::FIRE.place().expect("fire has a place");
        let effects = [immunity(Change::Increase, 75), immunity(Change::Increase, 50), immunity(Change::Decrease, 25)];
        assert_eq!(damage_immunity(&effects, fire), 75, "100 is the most, then 25 less");
        let ion = DamageTypes::ION.place().expect("ion has a place");
        assert_eq!(damage_immunity(&effects, ion), 0, "only the first kind counts");
    }

    #[test]
    fn force_resistance_is_the_largest_and_never_negative() {
        let resistance = |change, amount| Effect { kind: EffectKind::ForceResistance { change, amount }, source: ITEM };
        let effects = [resistance(Change::Increase, 10), resistance(Change::Increase, 20)];
        assert_eq!(force_resistance(&effects), 20);
        assert_eq!(force_resistance(&[resistance(Change::Decrease, 5)]), 0);
    }
}
