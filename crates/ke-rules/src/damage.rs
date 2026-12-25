use crate::bonus::Limit;
use crate::{Change, DamageBonus, DamageTypes, Dice, Effect, EffectKind, Opponent, Strike};
use ke_reflect::Reflect;

/// Damage by its kinds, and what of it reaches the target.
///
/// The two are booked apart, and the kinds don't have to add up to the total: only the total takes hit points away. K1
/// 0x004dfa40. That's why damage shields, which should hurt whoever strikes their owner, never do: they book a kind and no
/// total. K1 0x005b7d10, K2 0x006e3650.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Damage {
    by_kind: [i32; DamageTypes::COUNT],
    /// What the target loses, before temporary hit points and difficulty.
    pub total: i32,
}

impl Damage {
    /// Damage that isn't from a weapon, such as that of a power.
    pub fn new(types: DamageTypes, amount: i32) -> Self {
        let mut damage = Self { total: amount, ..Self::default() };
        damage.add_kind(types, amount);
        damage
    }

    /// The same damage when only `total` of it is left. Every kind that is in it has as much then. K1 0x004dfa40.
    #[must_use]
    pub fn cut_to(self, total: i32) -> Self {
        Self { by_kind: self.by_kind.map(|amount| if amount > 0 { total } else { amount }), total }
    }

    /// The damage of the kind with this number.
    pub fn of_kind(&self, kind: usize) -> i32 {
        self.by_kind.get(kind).copied().unwrap_or(0)
    }

    /// Books damage under its kind. Once there is some, a penalty leaves at least 1. K1 0x004d20d0.
    pub(crate) fn add_kind(&mut self, types: DamageTypes, amount: i32) {
        if let Some(kind) = types.place().and_then(|place| self.by_kind.get_mut(place)) {
            *kind = if *kind <= 0 { amount.max(0) } else { (*kind + amount).max(1) };
        }
    }

    /// Adds to the total. An amount replaces a total that isn't positive, so a penalty is lost when the damage of the
    /// weapon follows it. K1 0x004d2030.
    pub(crate) fn add_total(&mut self, amount: i32) {
        self.total = if self.total <= 0 { amount } else { self.total + amount };
    }
}

/// What protects a target from damage. It remembers what each effect has taken, so that several kinds of damage of one
/// attack use the same effect up.
///
/// Damage meets [`Protection::immune`] first and then [`Protection::resist`]. What is left of the damage of a weapon itself
/// comes to [`Protection::reduce`]. K1 0x005a9050 and 0x004f3fe0, K2 0x006adec0 and 0x00582010.
#[derive(Clone, Debug, Default)]
pub struct Protection {
    /// The effects that are left, with their places in the target's list.
    effects: Vec<(usize, EffectKind)>,
    /// What feats take from every kind of damage, one after the other: those of K2 against pain, Improved Toughness, and
    /// the best of the Wookiees.
    toughness: [Cut; 3],
    wear: Vec<Wear>,
    /// Whether the attack uses energy shields up faster.
    pub(crate) meets_smash: bool,
}

/// What a feat takes from damage: `fixed` points and a share of the rest, which is `least` points or more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cut {
    pub fixed: i32,
    pub percent: i32,
    pub least: i32,
}

impl Cut {
    fn of(self, damage: i32) -> i32 {
        self.fixed + ((damage - self.fixed) * self.percent / 100).max(self.least)
    }
}

/// What an attack has done to an effect that protects its target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wear {
    /// The place of the effect in the target's list.
    pub effect: usize,
    /// How much damage it can still take. At 0 it is used up and has to go.
    pub left: i32,
}

impl Protection {
    /// The protection that `effects` give, and feats that take `toughness` from every kind of damage. For anything but
    /// creatures there is [`Protection::default`].
    pub(crate) fn new<'a>(effects: impl IntoIterator<Item = &'a Effect>, toughness: [Cut; 3]) -> Self {
        let protects = |kind: &EffectKind| {
            matches!(
                kind,
                EffectKind::DamageResistance { .. }
                    | EffectKind::DamageReduction { .. }
                    | EffectKind::DamageImmunity { .. }
            )
        };
        let effects = effects.into_iter().enumerate();
        let effects = effects.filter(|(_, effect)| protects(&effect.kind));
        let effects = effects.map(|(place, effect)| (place, effect.kind.clone())).collect();
        Self { effects, toughness, ..Self::default() }
    }

    /// What the attack has worn, once for each effect.
    pub fn wear(&self) -> &[Wear] {
        &self.wear
    }

    /// What each of the feats takes from damage, in their order.
    pub(crate) fn toughness(&self, damage: i32) -> [i32; 3] {
        let mut left = damage;
        self.toughness.map(|cut| {
            let taken = cut.of(left);
            left -= taken;
            taken
        })
    }

    /// What is left of damage after resistances and feats. K1 0x004d0e40, K2 0x00541fd0.
    ///
    /// Of all resistances against any of the kinds, the largest counts. One with a limit is used up by all the damage, not
    /// only by what it takes; with its last bit it takes as much as it still could.
    pub fn resist(&mut self, damage: i32, types: DamageTypes) -> i32 {
        let mut best: Option<(usize, i32, bool)> = None;
        let mut is_weak = false;
        for (index, (_, kind)) in self.effects.iter().enumerate() {
            let EffectKind::DamageResistance { types: of, amount, weak_to, is_shield, .. } = *kind else { continue };
            is_weak |= weak_to.intersects(types);
            if of.intersects(types) && amount > best.map_or(0, |(_, amount, _)| amount) {
                best = Some((index, amount, is_shield));
            }
        }
        let taken = best.map_or(0, |(index, amount, is_shield)| {
            let speed = 1 + i32::from(is_weak) + i32::from(is_shield && self.meets_smash);
            self.wear_out(index, damage * speed).unwrap_or(amount)
        });
        (damage - taken - self.toughness(damage).iter().sum::<i32>()).max(0)
    }

    /// What is left of damage after the immunity against its kinds, or what it grows to when that is negative. Of several
    /// kinds the least immunity counts, and an immunity takes at least 1. K1 0x004cf160 and 0x004caf70.
    pub fn immune(&self, damage: i32, types: DamageTypes) -> i32 {
        let of_kind = |kind| crate::bonus::damage_immunity_of(self.effects.iter().map(|(_, effect)| effect), kind);
        let percent = types.iter().fold(0, |least, kind| {
            let percent = of_kind(kind);
            if least != 0 && percent >= least { least } else { percent }
        });
        let taken = damage * percent / 100;
        damage - if percent > 0 { taken.max(1) } else { taken }
    }

    /// What is left of the damage of an attack with the bonus `power` after the best damage reduction. An attack that is
    /// strong enough isn't reduced, but it wears out the effect all the same. K1 0x004d09e0.
    ///
    /// The original keeps the power in a byte, so that a negative one is larger than any reduction.
    pub fn reduce(&mut self, damage: i32, power: i32) -> i32 {
        let power = i32::from(power as u8);
        let mut best: Option<(usize, i32, i32)> = None;
        for (index, (_, kind)) in self.effects.iter().enumerate() {
            let EffectKind::DamageReduction { amount, power, .. } = *kind else { continue };
            if amount > best.map_or(0, |(_, amount, _)| amount) {
                best = Some((index, amount, power));
            }
        }
        let Some((index, amount, needed)) = best else { return damage.max(0) };
        let amount = self.wear_out(index, damage).unwrap_or(amount);
        if power < needed { (damage - amount).max(0) } else { damage }
    }

    /// Lets `damage` wear the effect at `index`. When it breaks, gives what it could still take.
    fn wear_out(&mut self, index: usize, damage: i32) -> Option<i32> {
        let (place, kind) = &mut self.effects[index];
        let (EffectKind::DamageResistance { left, .. } | EffectKind::DamageReduction { left, .. }) = kind else {
            return None;
        };
        let before = left.filter(|left| *left != 0)?;
        let after = (before - damage).max(0);
        *left = Some(after);
        let wear = Wear { effect: *place, left: after };
        match self.wear.iter_mut().find(|old| old.effect == wear.effect) {
            Some(old) => *old = wear,
            None => self.wear.push(wear),
        }
        (after == 0).then(|| {
            self.effects.remove(index);
            before
        })
    }
}

/// What the effects of an attacker do to the damage of an attack.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EffectDamage<'a> {
    pub effects: &'a [Effect],
    pub strike: Strike,
    pub opponent: Option<Opponent>,
    /// How often dice are rolled: once, or as often as a critical hit of the main weapon counts.
    pub rolls: i32,
    /// How often those of effects for all weapons are rolled.
    pub shared_rolls: i32,
}

impl EffectDamage<'_> {
    /// Adds the damage of effects for the weapon, which are those of the weapon itself, through the target's protection.
    /// Returns what effects for all weapons add up to, such as those that scripts make. K1 0x004f3fe0, K2 0x00582010.
    ///
    /// A penalty counts only when the weapon has a bonus with a rank, and is then taken from the bonuses alone.
    pub fn book(self, damage: &mut Damage, protection: &mut Protection, dice: &mut impl Dice) -> i32 {
        let mut gains = [0; DamageTypes::COUNT];
        let mut losses = [DamageBonus::default(); DamageTypes::COUNT];
        let mut shared = SharedEffects::default();
        // The rank of the last bonus of the weapon, which the original also compares other things with.
        let mut rank = 0;
        for change in [Change::Increase, Change::Decrease] {
            for effect in self.effects {
                let EffectKind::Damage { change: is, bonus, types, weapon, versus } = effect.kind else { continue };
                if is != change || !versus.includes(self.opponent) {
                    continue;
                }
                let Some(kind) = types.place().filter(|kind| *kind < DamageTypes::COUNT) else { continue };
                match weapon {
                    None => shared.add(change, effect.source.spell, types, bonus, rank),
                    Some(place) if !self.strike.uses(place) => {}
                    Some(_) if change == Change::Increase => {
                        rank = bonus.rank;
                        gains[kind] += if bonus.is_fixed() {
                            bonus.roll(dice)
                        } else {
                            (0..self.rolls).map(|_| bonus.roll(dice)).sum()
                        };
                    }
                    Some(_) => {
                        if rank > losses[kind].rank {
                            losses[kind] = bonus;
                        }
                    }
                }
            }
        }
        let mut last_kind = None;
        for (kind, (gain, loss)) in gains.into_iter().zip(losses).enumerate() {
            if let Some(types) = DamageTypes::from_index(kind).filter(|_| gain > 0) {
                last_kind = Some(types);
                let gain = protection.immune(gain, types);
                let gain = protection.resist(gain, types);
                damage.add_kind(types, gain);
                damage.add_total(gain);
            }
            if loss.max() > 0 {
                last_kind.into_iter().for_each(|types| damage.add_kind(types, -loss.max()));
                damage.add_total(-loss.max());
            }
        }
        shared.roll(self.shared_rolls, dice)
    }
}

/// Effects for all weapons, one for each power and kind of damage.
#[derive(Default)]
struct SharedEffects {
    gains: Vec<(Option<u16>, DamageTypes, DamageBonus)>,
    losses: Vec<(Option<u16>, DamageTypes, DamageBonus)>,
}

impl SharedEffects {
    fn add(&mut self, change: Change, spell: Option<u16>, types: DamageTypes, bonus: DamageBonus, rank: i32) {
        let list = if change == Change::Increase { &mut self.gains } else { &mut self.losses };
        let known = list.iter_mut().find(|(of, kinds, _)| spell.is_some() && *of == spell && *kinds == types);
        match known {
            // The original compares the old effect with the last bonus of a weapon instead of with the new effect.
            Some((_, _, old)) if rank > old.rank => *old = bonus,
            Some(_) => {}
            None => list.push((spell, types, bonus)),
        }
    }

    /// Rolls the dice, in the order of the original: a gain, then the loss at the same place. Returns the difference.
    fn roll(&self, rolls: i32, dice: &mut impl Dice) -> i32 {
        let mut total = 0;
        for place in 0..self.gains.len().max(self.losses.len()) {
            for (list, sign) in [(&self.gains, 1), (&self.losses, -1)] {
                if let Some((_, _, bonus)) = list.get(place) {
                    let rolls = if bonus.is_fixed() { 1 } else { rolls };
                    total += (0..rolls).map(|_| sign * bonus.roll(dice)).sum::<i32>();
                }
            }
        }
        total
    }
}

/// What effects add to the least and to the most damage that the screens show for a weapon. K1 0x005a9e10.
///
/// The screens count effects for all weapons in both games, although attacks in K1 don't. The least is too high for those
/// with dice.
pub(crate) fn shown_damage(effects: &[Effect], strike: Strike, limit: Limit) -> (i32, i32) {
    let mut shared = SharedEffects::default();
    let (mut gain, mut loss, mut spread, mut rank) = (0, [DamageBonus::default(); DamageTypes::COUNT], 0, 0);
    for change in [Change::Increase, Change::Decrease] {
        for effect in effects {
            let EffectKind::Damage { change: is, bonus, types, weapon, versus } = effect.kind else { continue };
            if is != change || !versus.includes(None) {
                continue;
            }
            match weapon {
                None => shared.add(change, effect.source.spell, types, bonus, rank),
                Some(place) if !strike.uses(place) => {}
                Some(_) if change == Change::Increase => {
                    rank = bonus.rank;
                    gain += bonus.max();
                    spread += bonus.max() - bonus.min();
                }
                Some(_) => {
                    if let Some(old) = types.place().and_then(|kind| loss.get_mut(kind))
                        && rank > old.rank
                    {
                        *old = bonus;
                    }
                }
            }
        }
    }
    let sum =
        |list: &[(Option<u16>, DamageTypes, DamageBonus)]| list.iter().map(|(_, _, bonus)| bonus.max()).sum::<i32>();
    let gain = gain + sum(&shared.gains);
    let loss = loss.iter().map(|bonus| bonus.max()).sum::<i32>() + sum(&shared.losses);
    let most = limit.cut(gain, loss);
    (most - spread, most)
}

/// How the difficulty changes the dice of a weapon, in percent from `diffsettings.2da`. K1 0x00550d10.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Weighting {
    #[default]
    None,
    /// The player attacks someone outside the party: the damage is at least this share of the most possible.
    Player(i32),
    /// The player is attacked by someone else: the damage loses what is missing to 100, or gains what is beyond it.
    Foe(i32),
}

impl Weighting {
    /// What a roll of dice with the most possible result `most` becomes.
    pub(crate) fn apply(self, roll: i32, most: i32, dice: &mut impl Dice) -> i32 {
        match self {
            Self::Player(percent) if percent != 0 => {
                if most * percent / 100 == most {
                    return most;
                }
                let share = dice.below((100 - percent).clamp(0, 100) as u16) + percent;
                (share * most / 100 + roll).min(most)
            }
            Self::Foe(percent) if (1..100).contains(&percent) => (roll - (100 - percent) * most / 100).max(1),
            Self::Foe(percent) if percent > 100 => dice.below((percent - 100) as u16) * most / 100 + roll,
            _ => roll,
        }
    }
}

/// What a creature loses when `damage` reaches it: temporary hit points take the first of it. `factor` is the multiplier of
/// the difficulty for members of the party. K1 0x004f3830.
///
/// Returns the hit points that are lost and the temporary ones that are left in each of `shields`, in their order.
pub fn take_damage(damage: i32, factor: Option<f32>, shields: &mut [i32]) -> i32 {
    let mut damage = factor.map_or(damage, |factor| (f64::from(damage) * f64::from(factor)) as i32);
    for shield in shields {
        let taken = damage.min(*shield);
        *shield -= taken;
        damage -= taken;
    }
    damage
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;

    fn effect(kind: EffectKind) -> Effect {
        Effect { kind, source: Source::default() }
    }

    fn resistance(types: DamageTypes, amount: i32, left: Option<i32>) -> Effect {
        effect(EffectKind::DamageResistance { types, amount, left, weak_to: DamageTypes::NONE, is_shield: false })
    }

    const NOTHING: Cut = Cut { fixed: 0, percent: 0, least: 0 };
    const TWO: Cut = Cut { fixed: 2, percent: 0, least: 0 };

    fn immunity(types: DamageTypes, percent: i32) -> Effect {
        effect(EffectKind::DamageImmunity { change: Change::Increase, types, percent })
    }

    #[test]
    fn the_largest_resistance_counts_and_feats_come_on_top() {
        let effects = [resistance(DamageTypes::FIRE, 5, None), resistance(DamageTypes::FIRE, 10, None)];
        let resist = |feat, damage, types| Protection::new(&effects, [NOTHING, feat, NOTHING]).resist(damage, types);
        assert_eq!([resist(NOTHING, 12, DamageTypes::FIRE), resist(NOTHING, 12, DamageTypes::COLD)], [2, 12]);
        assert_eq!([resist(TWO, 13, DamageTypes::FIRE), resist(TWO, 3, DamageTypes::COLD)], [1, 1]);
        assert_eq!(resist(TWO, 11, DamageTypes::FIRE), 0);
    }

    #[test]
    fn feats_can_take_a_share_of_the_damage_one_after_the_other() {
        let taken = |feats, damage| Protection::new(&[], feats).toughness(damage);
        let share = Cut { fixed: 0, percent: 10, least: 2 };
        assert_eq!([50, 15, 1].map(|damage| taken([share, NOTHING, NOTHING], damage)[0]), [5, 2, 2], "2 at least");
        let more = Cut { fixed: 8, percent: 10, least: 0 };
        assert_eq!(
            [30, 5].map(|damage| taken([more, NOTHING, NOTHING], damage)[0]),
            [10, 8],
            "8, and 2 of the other 22"
        );
        assert_eq!(taken([NOTHING, share, more], 50), [0, 5, 11], "8 and 3 of the 45 that are left");
        let left = |damage| Protection::new(&[], [NOTHING, share, more]).resist(damage, DamageTypes::FIRE);
        assert_eq!([left(50), left(5)], [34, 0]);
    }

    #[test]
    fn a_shield_is_worn_by_all_damage_and_breaks_with_a_last_effort() {
        let effects = [resistance(DamageTypes::ION, 1, None), resistance(DamageTypes::FIRE, 10, Some(25))];
        let mut shield = Protection::new(&effects, [NOTHING; 3]);
        assert_eq!(shield.resist(15, DamageTypes::FIRE), 5);
        assert_eq!(shield.wear(), [Wear { effect: 1, left: 10 }], "15 of 25 are gone, not 10");
        assert_eq!(shield.resist(15, DamageTypes::FIRE), 5);
        assert_eq!(shield.wear(), [Wear { effect: 1, left: 0 }]);
        assert_eq!(shield.resist(15, DamageTypes::FIRE), 15, "it is broken");
        let mut strong = Protection::new(&[resistance(DamageTypes::FIRE, 5, Some(20))], [NOTHING; 3]);
        assert_eq!(strong.resist(30, DamageTypes::FIRE), 10, "breaking, it takes all of its 20");
    }

    #[test]
    fn some_damage_wears_a_shield_faster() {
        let left = |weak_to, is_shield, meets_smash| {
            let types = DamageTypes::FIRE;
            let kind = EffectKind::DamageResistance { types, amount: 5, left: Some(50), weak_to, is_shield };
            let mut shield = Protection { meets_smash, ..Protection::new(&[effect(kind)], [NOTHING; 3]) };
            assert_eq!(shield.resist(10, types), 5);
            shield.wear()[0].left
        };
        assert_eq!([left(DamageTypes::NONE, true, false), left(DamageTypes::FIRE, true, false)], [40, 30]);
        assert_eq!([left(DamageTypes::NONE, true, true), left(DamageTypes::FIRE, true, true)], [30, 20]);
        assert_eq!(left(DamageTypes::NONE, false, true), 40, "only energy shields suffer from power attacks");
    }

    #[test]
    fn immunity_takes_a_share_but_at_least_one_point() {
        let effects = [immunity(DamageTypes::FIRE, 25), immunity(DamageTypes::COLD, 50)];
        let immune = |damage, types| Protection::new(&effects, [NOTHING; 3]).immune(damage, types);
        assert_eq!([immune(10, DamageTypes::FIRE), immune(2, DamageTypes::FIRE)], [8, 1]);
        assert_eq!(immune(10, DamageTypes::FIRE | DamageTypes::COLD), 8, "the least of the two");
        assert_eq!(
            Protection::new(&[immunity(DamageTypes::FIRE, -50)], [NOTHING; 3]).immune(10, DamageTypes::FIRE),
            15
        );
    }

    #[test]
    fn a_strong_attack_ignores_damage_reduction_but_wears_it() {
        let reduction = [effect(EffectKind::DamageReduction { amount: 10, power: 3, left: Some(50) })];
        let reduce = |power| {
            let mut protection = Protection::new(&reduction, [NOTHING; 3]);
            (protection.reduce(12, power), protection.wear()[0].left)
        };
        assert_eq!([reduce(2), reduce(3)], [(2, 38), (12, 38)]);
        assert_eq!(reduce(-1), (12, 38), "a negative power is a large one");
        let two = [3, 10].map(|amount| effect(EffectKind::DamageReduction { amount, power: 3, left: None }));
        assert_eq!(Protection::new(&two, [NOTHING; 3]).reduce(12, 0), 2, "the larger one counts");
    }

    #[test]
    fn the_screens_show_all_extra_damage_up_to_36() {
        let rules = crate::testing::rules();
        let extra = |row, weapon, spell| {
            let (change, bonus) = (Change::Increase, rules.damage_bonus(row));
            let kind =
                EffectKind::Damage { change, bonus, types: DamageTypes::FIRE, weapon, versus: Default::default() };
            Effect { kind, source: Source { item: None, spell: Some(spell) } }
        };
        let shown = |effects: &[Effect]| shown_damage(effects, Strike::MainHand, Limit::both(36));
        let own = extra(6, Some(crate::WeaponPlace::MainHand), 1);
        assert_eq!(shown(std::slice::from_ref(&own)), (1, 4), "one die of four");
        assert_eq!(shown(&[extra(6, None, 1)]), (4, 4), "for all weapons it is shown with its most");
        assert_eq!(shown(&[extra(6, None, 1), extra(6, None, 1)]), (4, 4), "one for each power");
        assert_eq!(shown(&[extra(6, None, 1), extra(6, None, 2)]), (8, 8));
        assert_eq!(shown(&[1, 2, 3, 4].map(|spell| extra(7, None, spell))), (36, 36), "not 48");
    }

    #[test]
    fn a_penalty_is_lost_when_the_weapon_damage_follows() {
        let mut damage = Damage::default();
        damage.add_total(-3);
        damage.add_total(8);
        assert_eq!(damage.total, 8);
        damage.add_total(-3);
        assert_eq!(damage.total, 5);
        damage.add_kind(DamageTypes::FIRE, 2);
        damage.add_kind(DamageTypes::FIRE, -5);
        assert_eq!(damage.of_kind(8), 1, "a kind of damage never quite goes away");
    }

    #[test]
    fn difficulty_weighs_the_dice() {
        let mut never = || -> u16 { panic!("no die is needed") };
        assert_eq!(Weighting::None.apply(3, 8, &mut never), 3);
        assert_eq!(Weighting::Player(100).apply(3, 8, &mut never), 8, "the player does the most possible");
        assert_eq!(Weighting::Player(50).apply(1, 8, &mut || 25), 7, "75 percent of 8, and the roll");
        assert_eq!(Weighting::Player(50).apply(7, 8, &mut || 25), 8, "but never more than possible");
        assert_eq!(Weighting::Foe(50).apply(7, 8, &mut never), 3);
        assert_eq!(Weighting::Foe(50).apply(2, 8, &mut never), 1);
        assert_eq!(Weighting::Foe(200).apply(2, 8, &mut || 50), 6);
    }

    #[test]
    fn temporary_hit_points_go_first() {
        let mut shields = [5, 10];
        assert_eq!((take_damage(8, None, &mut shields), shields), (0, [0, 7]));
        assert_eq!((take_damage(9, None, &mut shields), shields), (2, [0, 0]));
        assert_eq!(take_damage(7, Some(0.5), &mut []), 3);
    }
}
