use ke_formats::Game;
use ke_reflect::Reflect;
use ke_script::Effect;

macro_rules! kinds {
    ($($(#[$doc:meta])* $name:ident = $number:literal,)+) => {
        /// What an effect does. The numbers are those in the saves of the original. It has a few more that nothing in
        /// the games makes.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(u16)]
        pub enum Kind {
            $($(#[$doc])* $name = $number,)+
        }

        impl Kind {
            /// The kind with this number.
            pub fn from_number(number: u16) -> Option<Self> {
                match number {
                    $($number => Some(Self::$name),)+
                    _ => None,
                }
            }
        }
    };
}

kinds! {
    /// Faster, harder to hit. Several count once, and each cancels a [`Slow`](Self::Slow).
    Haste = 1,
    /// Takes a number of points from damage of some types.
    DamageResistance = 2,
    /// The opposite of [`Haste`](Self::Haste).
    Slow = 3,
    /// Back to life.
    Resurrection = 4,
    /// Hit points or Force points come back again and again.
    Regenerate = 7,
    /// A [`State`] such as fear or sleep.
    State = 8,
    /// The strongest of all states of a creature at work. The game makes it.
    RulingState = 9,
    AttackIncrease = 10,
    AttackDecrease = 11,
    /// Takes a number of points from the damage of weapons that aren't strong enough.
    DamageReduction = 12,
    DamageIncrease = 13,
    DamageDecrease = 14,
    /// Hit points on top that go first.
    LentHitPoints = 15,
    DamageImmunityIncrease = 16,
    DamageImmunityDecrease = 17,
    /// Can't walk, and fights badly.
    Entangled = 18,
    Death = 19,
    Knockdown = 20,
    Immunity = 22,
    /// Takes away some of the [`Faculties`].
    LostFaculties = 23,
    SaveIncrease = 26,
    SaveDecrease = 27,
    SpeedIncrease = 28,
    SpeedDecrease = 29,
    /// A row of `visualeffects.2da`.
    Visual = 30,
    /// An area of effect that goes with the object.
    AreaOfEffect = 31,
    /// A beam from another object.
    Beam = 32,
    ForceResistanceIncrease = 33,
    ForceResistanceDecrease = 34,
    /// A row of `poison.2da`.
    Poison = 35,
    AbilityIncrease = 36,
    AbilityDecrease = 37,
    Damage = 38,
    Heal = 39,
    /// Two effects in one. It dissolves into them.
    Link = 40,
    /// What [`Haste`](Self::Haste) comes to when all of it is added up. The game makes it.
    Hastened = 41,
    /// The same for [`Slow`](Self::Slow).
    Slowed = 42,
    ExtraAttacks = 44,
    Invisibility = 47,
    DefenceIncrease = 48,
    DefenceDecrease = 49,
    /// Powers of one row of `spells.2da` do nothing.
    PowerImmunity = 50,
    /// Takes away the effects of powers, all or only the best.
    DispelAll = 51,
    DispelBest = 52,
    SkillIncrease = 55,
    SkillDecrease = 56,
    HitPointsWhenDying = 57,
    CannotRun = 59,
    ForcePush = 60,
    /// Hurts whoever strikes the creature.
    DamageShield = 61,
    /// Another row of `appearance.2da`.
    Disguise = 62,
    Sanctuary = 63,
    TimeStop = 64,
    /// Swallows powers.
    PowerAbsorption = 65,
    /// A row of `effecticon.2da` beside the portrait.
    Icon = 67,
    /// How far it sees. Nothing asks for it.
    Vision = 69,
    SeeInvisible = 70,
    TrueSeeing = 72,
    Blindness = 73,
    /// Attacks by the creature, or against it, miss with a chance in percent.
    MissChance = 75,
    Concealment = 76,
    /// Loses hit points until it is healed.
    Wounding = 84,
    ForceDrain = 90,
    /// Force points on top.
    LentForcePoints = 91,
    DeflectionIncrease = 92,
    DeflectionDecrease = 93,
    ForcePointsLoss = 95,
    ForcePointsGain = 96,
    /// Powers cost hit points.
    BodyFuel = 98,
    PsychicStatic = 99,
    LightsaberThrow = 100,
    AssuredHit = 101,
    ForceJump = 102,
    /// The end of a jump. The game makes it.
    Landing = 103,
    AssuredDeflection = 104,
    /// Shows that somebody resisted a power.
    ForceResisted = 105,
    /// Shows that a power failed.
    ForceFizzle = 106,
    /// A row of `forceshields.2da`.
    ForceShield = 107,
    /// What the best and the worst alignment give.
    PureLight = 108,
    PureDark = 109,
    /// K2: powers cost less Force and some hit points.
    ForceBody = 110,
    /// K2.
    Fury = 111,
    /// K2: Force points come back faster by themselves.
    ForceRecovery = 112,
    /// K2: hit points come back faster by themselves.
    HitPointRecovery = 113,
    /// K2.
    ForceSight = 114,
    /// K2: belongs to another faction for a time.
    FactionChange = 115,
    /// K2: takes energy shields away.
    ShieldBreaker = 116,
    /// K2: takes a part of the hit points that somebody has. The number is the rank of the feat behind it.
    AssassinAcid = 117,
}

/// A state that keeps a creature from doing what it wants. Of several the last one in this list rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Reflect)]
#[repr(u8)]
pub enum State {
    /// Does something else, by a script.
    Confused = 1,
    /// Runs away, by a script.
    Frightened = 2,
    /// A droid that is stunned.
    DroidStunned = 3,
    Stunned = 4,
    Paralysed = 5,
    Asleep = 6,
    Choked = 7,
    Horrified = 8,
    /// Thrown back by the Force.
    Pushed = 9,
    /// In a whirlwind.
    Whirled = 10,
    /// K2: thrown to the ground.
    KnockedDown = 14,
    /// K2.
    Crushed = 15,
    /// K2: a droid that is confused. Blinded creatures of K2 have this number, too.
    DroidConfused = 16,
    /// K2.
    MindTricked = 18,
    /// K2: a droid that does nothing of use.
    Scrambled = 19,
}

impl State {
    /// All of them, the weakest first.
    const ALL: [Self; 15] = [
        Self::Confused,
        Self::Frightened,
        Self::DroidStunned,
        Self::Stunned,
        Self::Paralysed,
        Self::Asleep,
        Self::Choked,
        Self::Horrified,
        Self::Pushed,
        Self::Whirled,
        Self::KnockedDown,
        Self::Crushed,
        Self::DroidConfused,
        Self::MindTricked,
        Self::Scrambled,
    ];

    /// The state with this number.
    pub fn from_number(number: i32) -> Option<Self> {
        Self::ALL.into_iter().find(|state| *state as i32 == number)
    }
}

/// The `EFFECT_TYPE_*` number of scripts. Many kinds have none and give 0 (K1 0x00503a70, K2 0x005e5f60).
pub(super) fn script_type(effect: &Effect, game: Game) -> i32 {
    let Some(kind) = Kind::from_number(effect.kind) else { return 0 };
    match kind {
        Kind::State => match effect.ints.first().and_then(|number| State::from_number(*number)) {
            Some(State::Confused) => 24,
            Some(State::Frightened) => 25,
            Some(State::Paralysed) => 27,
            Some(State::Stunned) => 29,
            Some(State::Asleep) => 30,
            Some(State::DroidStunned) => 35,
            Some(State::DroidConfused) if game == Game::K2 => 79,
            Some(State::MindTricked) if game == Game::K2 => 80,
            Some(State::Scrambled) if game == Game::K2 => 81,
            _ => 0,
        },
        Kind::DamageResistance => 1,
        Kind::Regenerate => 3,
        Kind::DamageReduction => 7,
        Kind::LentHitPoints => 9,
        Kind::Entangled => 11,
        Kind::Immunity => 15,
        Kind::AreaOfEffect => 20,
        Kind::Beam => 21,
        Kind::Poison => 31,
        Kind::Haste => 36,
        Kind::Slow => 37,
        Kind::AbilityIncrease => 38,
        Kind::AbilityDecrease => 39,
        Kind::AttackIncrease => 40,
        Kind::AttackDecrease => 41,
        Kind::DamageIncrease => 42,
        Kind::DamageDecrease => 43,
        Kind::DamageImmunityIncrease => 44,
        Kind::DamageImmunityDecrease => 45,
        Kind::DefenceIncrease => 46,
        Kind::DefenceDecrease => 47,
        Kind::SpeedIncrease => 48,
        Kind::SpeedDecrease => 49,
        Kind::SaveIncrease => 50,
        Kind::SaveDecrease => 51,
        Kind::ForceResistanceIncrease => 52,
        Kind::ForceResistanceDecrease => 53,
        Kind::SkillIncrease => 54,
        Kind::SkillDecrease => 55,
        Kind::Invisibility => 56,
        Kind::DispelAll => 59,
        Kind::DamageShield => 60,
        Kind::Disguise => 62,
        Kind::Sanctuary => 63,
        Kind::TrueSeeing => 64,
        Kind::SeeInvisible => 65,
        Kind::TimeStop => 66,
        Kind::Blindness => 67,
        Kind::PowerAbsorption => 68,
        Kind::DispelBest => 69,
        Kind::MissChance => 71,
        Kind::Concealment => 72,
        Kind::PowerImmunity => 73,
        Kind::AssuredHit => 74,
        Kind::Visual => 75,
        Kind::LightsaberThrow => 76,
        Kind::ForceJump => 77,
        Kind::AssuredDeflection => 78,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_and_states_have_the_numbers_of_the_original() {
        assert_eq!([1, 38, 107].map(Kind::from_number), [Kind::Haste, Kind::Damage, Kind::ForceShield].map(Some));
        assert_eq!([0, 6, 200].map(Kind::from_number), [None; 3]);
        assert_eq!([4, 19].map(State::from_number), [State::Stunned, State::Scrambled].map(Some));
        assert_eq!([-1, 0, 11, 17].map(State::from_number), [None; 4]);
    }

    #[test]
    fn scripts_have_numbers_of_their_own() {
        let effect = |kind: Kind, first| {
            let mut effect = Effect::new(1, kind as u16);
            effect.ints[0] = first;
            effect
        };
        let number = |effect: &Effect| [Game::K1, Game::K2].map(|game| script_type(effect, game));
        assert_eq!(number(&effect(Kind::State, State::Asleep as i32)), [30, 30]);
        assert_eq!(number(&effect(Kind::State, State::MindTricked as i32)), [0, 80], "K1 doesn't know it");
        assert_eq!(number(&effect(Kind::State, State::Choked as i32)), [0, 0], "nor does a script see a choke");
        assert_eq!(number(&effect(Kind::ForceShield, 0)), [0, 0]);
        assert_eq!(number(&Effect::default()), [0, 0]);
    }
}
