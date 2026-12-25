use crate::{Ability, AlignmentGroup, DamageBonus, DamageTypes, FeatId, Race, Skill};

/// An effect on a creature that changes a number or keeps other effects away.
///
/// It doesn't say how long it lasts or who made it: that is the business of the game.
#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub kind: EffectKind,
    pub source: Source,
}

/// What an effect comes from. Effects from one source don't add up like those from different ones: see the functions that
/// add effects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Source {
    /// The item, when one made it.
    pub item: Option<ItemKey>,
    /// The row in `spells.2da` of the power or ability that made it.
    pub spell: Option<u16>,
}

/// Tells one item from every other one. Any number does, such as the item's number in the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ItemKey(pub u32);

/// What an effect does.
#[derive(Clone, Debug, PartialEq)]
pub enum EffectKind {
    Ability {
        change: Change,
        ability: Ability,
        amount: i32,
    },
    Attack {
        change: Change,
        amount: i32,
        /// The weapon it is for. `None` for all.
        weapon: Option<WeaponPlace>,
        versus: Versus,
    },
    Damage {
        change: Change,
        bonus: DamageBonus,
        types: DamageTypes,
        weapon: Option<WeaponPlace>,
        versus: Versus,
    },
    Defence {
        change: Change,
        part: DefencePart,
        amount: i32,
        versus: Versus,
        /// The attacks it counts against, as the original stores it. `None` for all.
        against: Option<DamageTypes>,
    },
    Save {
        change: Change,
        /// `None` for all three.
        save: Option<Save>,
        amount: i32,
        /// What is saved against. `None` for everything.
        against: Option<Danger>,
        versus: Versus,
    },
    Skill {
        change: Change,
        /// `None` for all.
        skill: Option<Skill>,
        amount: i32,
        versus: Versus,
    },
    DamageImmunity {
        change: Change,
        types: DamageTypes,
        /// The share of the damage in percent.
        percent: i32,
    },
    /// Takes `amount` from the damage of attacks whose bonus is below `power`.
    DamageReduction {
        amount: i32,
        power: i32,
        /// How much damage it can still take before it is used up. `None` for any amount.
        left: Option<i32>,
    },
    /// Takes `amount` from damage of these types.
    DamageResistance {
        types: DamageTypes,
        amount: i32,
        /// How much damage it can still take before it is used up. `None` for any amount.
        left: Option<i32>,
        /// The types that use it up twice as fast.
        weak_to: DamageTypes,
        /// Whether it comes from an energy shield. In K2 a power attack uses it up faster.
        is_shield: bool,
    },
    ForceResistance {
        change: Change,
        amount: i32,
    },
    /// Gives points back again and again.
    Regeneration {
        pool: Pool,
        amount: i32,
        /// The time between two gains, in milliseconds.
        interval: u32,
    },
    /// Makes the creature faster or slower. See [`SpeedFactor`](crate::SpeedFactor).
    Speed {
        change: Change,
        percent: i32,
    },
    /// K2: makes points come back faster by themselves.
    RecoveryRate {
        pool: Pool,
        percent: i32,
    },
    /// Raises the most Force points that the creature can have.
    MaxForcePoints(i32),
    /// K2: the body bears a part of what powers cost, less in each of the three stages.
    ForceBody {
        stage: u8,
    },
    /// Attacks of the main hand on top of the usual ones in each round.
    ExtraAttacks(i32),
    /// Gives a feat as long as it lasts.
    BonusFeat(FeatId),
    /// Changes the roll to deflect bolts.
    BoltDeflection {
        change: Change,
        amount: i32,
    },
    Immunity {
        to: Immunity,
        versus: Versus,
    },
}

/// What a creature spends and gets back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pool {
    HitPoints,
    ForcePoints,
}

/// Whether an effect adds or takes away. The original counts the two apart, each under rules of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Change {
    Increase,
    Decrease,
}

/// The opponents for whom an effect counts. The default is everyone.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Versus {
    pub race: Option<Race>,
    pub alignment: Option<AlignmentGroup>,
}

impl Versus {
    /// Whether the effect counts against `opponent`. Without an opponent only effects against everyone do.
    pub fn includes(self, opponent: Option<Opponent>) -> bool {
        self.race.is_none_or(|race| opponent.is_some_and(|opponent| opponent.race == race))
            && self.alignment.is_none_or(|group| opponent.is_some_and(|opponent| opponent.alignment == group))
    }
}

/// What effects can ask about the creature on the other side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Opponent {
    pub race: Race,
    pub alignment: AlignmentGroup,
}

/// Where a weapon is worn, with the numbers that effects use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WeaponPlace {
    MainHand = 1,
    OffHand = 2,
    CreatureLeft = 3,
    CreatureRight = 4,
    CreatureBite = 5,
    /// Gloves, for blows with bare hands.
    Hands = 7,
}

impl WeaponPlace {
    /// The place with this number.
    pub fn from_number(number: i32) -> Option<Self> {
        let places =
            [Self::MainHand, Self::OffHand, Self::CreatureLeft, Self::CreatureRight, Self::CreatureBite, Self::Hands];
        places.into_iter().find(|place| *place as i32 == number)
    }
}

/// What an attack is made with. K1 0x004d3da0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Strike {
    MainHand,
    OffHand,
    /// The weapon that grows on the creature.
    Creature,
    /// An attack with the main hand beyond the creature's usual number.
    ExtraMainHand,
    Unarmed,
    /// A blow with bare hands beyond the creature's usual number.
    ExtraUnarmed,
}

impl Strike {
    /// Whether an effect for the weapon in `place` counts for this attack. K1 0x004f3fe0.
    pub fn uses(self, place: WeaponPlace) -> bool {
        match self {
            Self::MainHand => place == WeaponPlace::MainHand,
            Self::OffHand => place == WeaponPlace::OffHand,
            Self::Creature => place == WeaponPlace::CreatureLeft,
            Self::ExtraMainHand => matches!(place, WeaponPlace::MainHand | WeaponPlace::CreatureLeft),
            Self::Unarmed | Self::ExtraUnarmed => place == WeaponPlace::Hands,
        }
    }
}

/// The parts of defence that effects change. Only dodge bonuses add up; of the others the largest counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DefencePart {
    Dodge,
    Natural,
    Armor,
    Shield,
    Deflection,
}

impl DefencePart {
    /// The part with the original's number.
    pub fn from_number(number: i32) -> Option<Self> {
        let parts = [Self::Dodge, Self::Natural, Self::Armor, Self::Shield, Self::Deflection];
        parts.get(usize::try_from(number).ok()?).copied()
    }
}

/// The three saving throws, with the original's numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Save {
    Fortitude = 1,
    Reflex = 2,
    Will = 3,
}

impl Save {
    /// The saving throw with this number. 0 stands for all three and is none.
    pub fn from_number(number: i32) -> Option<Self> {
        [Self::Fortitude, Self::Reflex, Self::Will].into_iter().find(|save| *save as i32 == number)
    }
}

/// What a saving throw is made against, with the numbers that scripts use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Danger {
    Acid = 1,
    SneakAttack = 2,
    Cold = 3,
    Death = 4,
    Disease = 5,
    LightSide = 6,
    Electrical = 7,
    Fear = 8,
    Fire = 9,
    MindAffecting = 10,
    DarkSide = 11,
    Poison = 12,
    Sonic = 13,
    Trap = 14,
    ForcePower = 15,
    Ion = 16,
    Blaster = 17,
    Paralysis = 18,
}

impl Danger {
    /// The danger with this number. 0 stands for all of them and is none.
    pub fn from_number(number: i32) -> Option<Self> {
        let dangers = [
            Self::Acid,
            Self::SneakAttack,
            Self::Cold,
            Self::Death,
            Self::Disease,
            Self::LightSide,
            Self::Electrical,
            Self::Fear,
            Self::Fire,
            Self::MindAffecting,
            Self::DarkSide,
            Self::Poison,
            Self::Sonic,
            Self::Trap,
            Self::ForcePower,
            Self::Ion,
            Self::Blaster,
            Self::Paralysis,
        ];
        dangers.into_iter().find(|danger| *danger as i32 == number)
    }
}

/// What a creature can be immune to, with the numbers that scripts use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Immunity {
    /// Everything below.
    All = 0,
    MindAffecting = 1,
    Poison = 2,
    Disease = 3,
    Fear = 4,
    Trap = 5,
    Paralysis = 6,
    Blindness = 7,
    Deafness = 8,
    Slow = 9,
    Entangle = 10,
    Silence = 11,
    Stun = 12,
    Sleep = 13,
    Charm = 14,
    Domination = 15,
    Confusion = 16,
    Curse = 17,
    Daze = 18,
    AbilityDecrease = 19,
    AttackDecrease = 20,
    DamageDecrease = 21,
    DamageImmunityDecrease = 22,
    DefenceDecrease = 23,
    MovementSpeedDecrease = 24,
    SaveDecrease = 25,
    ForceResistanceDecrease = 26,
    SkillDecrease = 27,
    Knockdown = 28,
    NegativeLevel = 29,
    SneakAttack = 30,
    CriticalHit = 31,
    Death = 32,
    /// K2.
    DroidConfusion = 33,
}

impl Immunity {
    /// The immunity with this number.
    pub fn from_number(number: i32) -> Option<Self> {
        let all = [
            Self::All,
            Self::MindAffecting,
            Self::Poison,
            Self::Disease,
            Self::Fear,
            Self::Trap,
            Self::Paralysis,
            Self::Blindness,
            Self::Deafness,
            Self::Slow,
            Self::Entangle,
            Self::Silence,
            Self::Stun,
            Self::Sleep,
            Self::Charm,
            Self::Domination,
            Self::Confusion,
            Self::Curse,
            Self::Daze,
            Self::AbilityDecrease,
            Self::AttackDecrease,
            Self::DamageDecrease,
            Self::DamageImmunityDecrease,
            Self::DefenceDecrease,
            Self::MovementSpeedDecrease,
            Self::SaveDecrease,
            Self::ForceResistanceDecrease,
            Self::SkillDecrease,
            Self::Knockdown,
            Self::NegativeLevel,
            Self::SneakAttack,
            Self::CriticalHit,
            Self::Death,
            Self::DroidConfusion,
        ];
        usize::try_from(number).ok().and_then(|index| all.get(index)).copied()
    }
}

impl EffectKind {
    /// Whether the game leaves this effect out when it would be put on a creature: because it does nothing, or because the
    /// creature is protected. `protected` is the creature's plot flag, `immune` whether it is immune against whoever made
    /// the effect. K1 0x004d84d0 and the functions that follow it.
    pub fn is_refused(&self, protected: bool, immune: impl FnOnce(Immunity) -> bool) -> bool {
        let (change, does_nothing, immunity) = match *self {
            Self::Ability { change, amount, .. } => (change, amount < 1, Immunity::AbilityDecrease),
            Self::Attack { change, amount, .. } => (change, amount < 1, Immunity::AttackDecrease),
            Self::Damage { change, .. } => {
                return change == Change::Decrease && immune(Immunity::DamageDecrease);
            }
            Self::Defence { change, amount, .. } => (change, amount < 1, Immunity::DefenceDecrease),
            Self::Save { change, amount, .. } => (change, amount < 1, Immunity::SaveDecrease),
            Self::Skill { change, amount, .. } => (change, amount < 0, Immunity::SkillDecrease),
            Self::DamageImmunity { change, percent, .. } => (change, percent < 0, Immunity::DamageImmunityDecrease),
            Self::ForceResistance { change, amount } => (change, amount < 0, Immunity::ForceResistanceDecrease),
            // K1 0x004da990.
            Self::Speed { change, percent } => {
                (change, change == Change::Decrease && percent >= 100, Immunity::MovementSpeedDecrease)
            }
            _ => return false,
        };
        does_nothing || change == Change::Decrease && (protected || immune(immunity))
    }
}

/// Whether `effects` make a creature immune to `danger` from `opponent`. K1 0x005a6960.
pub fn is_immune<'a>(
    effects: impl IntoIterator<Item = &'a Effect>,
    danger: Immunity,
    opponent: Option<Opponent>,
) -> bool {
    effects.into_iter().any(|effect| match effect.kind {
        EffectKind::Immunity { to, versus } => (to == Immunity::All || to == danger) && versus.includes(opponent),
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const DROID: Opponent = Opponent { race: Race::DROID, alignment: AlignmentGroup::Neutral };

    #[test]
    fn an_effect_against_droids_needs_a_droid() {
        let versus = Versus { race: Some(Race::DROID), alignment: None };
        assert!(versus.includes(Some(DROID)));
        assert!(!versus.includes(Some(Opponent { race: Race::HUMAN, ..DROID })));
        assert!(!versus.includes(None), "no opponent is no droid");
        assert!(Versus::default().includes(None));
    }

    #[test]
    fn an_extra_attack_uses_the_main_weapon() {
        assert!(Strike::ExtraMainHand.uses(WeaponPlace::MainHand));
        assert!(Strike::ExtraUnarmed.uses(WeaponPlace::Hands));
        assert!(!Strike::MainHand.uses(WeaponPlace::OffHand));
    }

    #[test]
    fn a_protected_creature_loses_nothing_but_gains() {
        let ability = |change| EffectKind::Ability { change, ability: Ability::Wisdom, amount: 2 };
        assert!(ability(Change::Decrease).is_refused(true, |_| false));
        assert!(!ability(Change::Increase).is_refused(true, |_| true));
        assert!(!ability(Change::Decrease).is_refused(false, |_| false));
        let nothing = EffectKind::Ability { change: Change::Increase, ability: Ability::Wisdom, amount: 0 };
        assert!(nothing.is_refused(false, |_| false));
    }

    #[test]
    fn the_numbers_of_the_original_find_their_names() {
        let immunities = (0..34).map(|number| Immunity::from_number(number).map(|immunity| immunity as i32));
        assert!(immunities.eq((0..34).map(Some)), "in their order");
        let dangers = (1..19).map(|number| Danger::from_number(number).map(|danger| danger as i32));
        assert!(dangers.eq((1..19).map(Some)));
        assert_eq!((Immunity::from_number(34), Danger::from_number(0)), (None, None));
        assert_eq!(
            [0, 2, 6, 7].map(WeaponPlace::from_number),
            [None, Some(WeaponPlace::OffHand), None, Some(WeaponPlace::Hands)]
        );
        assert_eq!([0, 3].map(Save::from_number), [None, Some(Save::Will)]);
    }

    #[test]
    fn a_decrease_is_refused_by_its_own_immunity() {
        let immune =
            |to| [Effect { kind: EffectKind::Immunity { to, versus: Versus::default() }, source: Source::default() }];
        let slower = EffectKind::Skill { change: Change::Decrease, skill: None, amount: 4, versus: Versus::default() };
        let refused = |to| slower.is_refused(false, |danger| is_immune(&immune(to), danger, Some(DROID)));
        assert!(refused(Immunity::SkillDecrease));
        assert!(refused(Immunity::All));
        assert!(!refused(Immunity::AbilityDecrease));
    }
}
