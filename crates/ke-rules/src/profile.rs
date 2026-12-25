use crate::bonus::Limit;
use crate::combat::CombatMove;
use crate::damage::Cut;
use crate::{Ability, FeatId, Fitting};
use ke_formats::Game;

/// What the two games do differently although no table says so. Feats and powers that only one game has need no place here:
/// nobody knows them in the other.
#[derive(Debug)]
pub(crate) struct Profile {
    /// The ways of attacking that feats give.
    pub moves: &'static [(FeatId, CombatMove)],
    /// What effects can add to a number and take from it at most. K1 0x004f3fe0, K2 0x00582010.
    pub limits: Limits,
    /// The die of a blow with bare hands: of small creatures, then of all others. K1 0x005a4d60, K2 0x006a8fe0.
    pub unarmed_dice: [u8; 2],
    /// What each rank of Force Focus adds to the difficulty of powers. K1 0x004ef6e0, K2 0x0058a1c0.
    pub force_focus: [i32; 4],
    /// What comes to a shot within five metres. K1 0x005a7ea0, K2 0x006a93a0.
    pub close_shot: i32,
    /// What comes to a blow at someone who holds a blaster.
    pub blow_at_shooter: i32,
    /// The feat that it takes to use dexterity with a lightsaber. In K1 everyone can. K1 0x005a54f0, K2 0x006b8da0.
    pub saber_finesse: Option<FeatId>,
    /// Whether the feats for dueling also help bare hands. K1 0x005a9f50, K2 0x006b6600.
    pub duels_with_bare_hands: bool,
    /// The abilities that give Force points. K1 0x004fd490, K2 0x0057eca0.
    pub force_abilities: &'static [Ability],
    /// Whether the grip changes what strength adds to damage. K1 0x005a8be0, K2 0x006abf70.
    pub grip_counts_for_strength: bool,
    /// Whether effects for all weapons add to damage. K1 rolls them and forgets the result. K1 0x005a9050, K2 0x006adec0.
    pub counts_shared_damage: bool,
    /// Whether all properties for critical hits count, or the first.
    pub counts_all_massive_criticals: bool,
    /// What improved toughness takes from damage. K1 0x004d0e40, K2 0x00541fd0.
    pub improved_toughness: Cut,
    /// Whether a lightsaber stops only the bolts of blasters, and not those of extra attacks. K1 0x005b78e0, K2 0x006e24b0.
    pub deflects_only_blasters: bool,
    /// Whether effects that make deflecting harder do so. In K1 they make it easier. K1 0x005b8e50, K2 0x006e1c60.
    pub deflection_can_fall: bool,
    /// The most attacks that effects add to a round. K1 0x004d2a10, K2 0x005922c0.
    pub most_extra_attacks: i32,
    /// Whether charisma, the room and two forms change what powers cost, and none is free. K2 0x006c4120.
    pub costs_have_extras: bool,
    /// The lines of powers whose stronger ones have the next number. On the display only those are to be seen then. K2
    /// 0x008495c0.
    pub continued_lines: &'static [i32],
    /// Whether half of a class's skill points count, or all. K1 0x00648a00, K2 0x00846200.
    pub halves_skill_points: bool,
    /// Whether the levels that the game takes for companions follow the rules of the player's: the character level counts
    /// and not that of the class, intelligence counts without effects, and every power of the level is chosen. K1
    /// 0x005b27e0, K2 0x006bedf0.
    pub levels_all_alike: bool,
    /// What standing in somebody's back takes from being seen. K1 0x004f1fd0, K2 0x00578850.
    pub unseen_behind: i32,
    /// What every three metres after the first six do to being seen. K2 has the sign wrong, so there distance helps the
    /// eyes. K1 0x004f1fd0, K2 0x00578850.
    pub sight_by_distance: i32,
    /// Whether a companion whom the player meets receives experience at once. K1 0x00564300, K2 0x005f9ff0.
    pub joining_is_rewarded: bool,
    /// What being as light as possible raises for a consular. K1 0x004dee90, K2 0x005a9730.
    pub light_consular_gains: Ability,
    /// What being as dark as possible raises for a sentinel. In K1 poison can't harm him instead. K1 0x004df160, K2
    /// 0x005a9ba0.
    pub dark_sentinel_gains: Option<Ability>,
    /// Whether the kind of an item says which page of the workbench it opens, or its properties. K1 0x005541c0, K2
    /// 0x006076d0.
    pub benches_by_item: bool,
    /// The places on each page of the workbench, by the order of [`Bench`](crate::Bench).
    pub places: [&'static [(usize, Fitting)]; 4],
}

/// The limits of effects on each kind of number.
#[derive(Debug)]
pub(crate) struct Limits {
    pub ability: Limit,
    pub attack: Limit,
    pub save: Limit,
    pub skill: Limit,
    /// Only for the numbers on the screens.
    pub damage: Limit,
}

impl Profile {
    pub fn of(game: Game) -> &'static Self {
        match game {
            Game::K1 => &K1,
            Game::K2 => &K2,
        }
    }
}

static K1: Profile = Profile {
    moves: &[
        (FeatId::POWER_ATTACK, strong(5)),
        (FeatId::IMPROVED_POWER_ATTACK, strong(8)),
        (FeatId::MASTER_POWER_ATTACK, strong(10)),
        (FeatId::POWER_BLAST, strong(5)),
        (FeatId::IMPROVED_POWER_BLAST, strong(8)),
        (FeatId::MASTER_POWER_BLAST, strong(10)),
        (FeatId::FLURRY, fast(-4, 4)),
        (FeatId::IMPROVED_FLURRY, fast(-2, 2)),
        (FeatId::MASTER_FLURRY, fast(-1, 1)),
        (FeatId::RAPID_SHOT, fast(-4, 4)),
        (FeatId::IMPROVED_RAPID_SHOT, fast(-2, 2)),
        (FeatId::MASTER_RAPID_SHOT, fast(-1, 1)),
        (FeatId::CRITICAL_STRIKE, exact(1, Ability::Strength)),
        (FeatId::IMPROVED_CRITICAL_STRIKE, exact(2, Ability::Strength)),
        (FeatId::MASTER_CRITICAL_STRIKE, exact(3, Ability::Strength)),
        (FeatId::SNIPER_SHOT, exact(1, Ability::Intelligence)),
        (FeatId::IMPROVED_SNIPER_SHOT, exact(2, Ability::Intelligence)),
        (FeatId::MASTER_SNIPER_SHOT, exact(3, Ability::Intelligence)),
        (FeatId::FORCE_JUMP, jump(0)),
        (FeatId::ADVANCED_FORCE_JUMP, jump(2)),
        (FeatId::MASTER_FORCE_JUMP, jump(4)),
    ],
    limits: Limits {
        ability: Limit { gain: 20, loss: 30 },
        attack: Limit::both(20),
        save: Limit::both(20),
        skill: Limit::both(30),
        damage: Limit::both(36),
    },
    unarmed_dice: [2, 1],
    force_focus: [0, 1, 2, 4],
    close_shot: 10,
    blow_at_shooter: 10,
    saber_finesse: None,
    duels_with_bare_hands: false,
    force_abilities: &[Ability::Wisdom, Ability::Charisma],
    grip_counts_for_strength: false,
    counts_shared_damage: false,
    counts_all_massive_criticals: false,
    improved_toughness: Cut { fixed: 2, percent: 0, least: 0 },
    deflects_only_blasters: false,
    deflection_can_fall: false,
    most_extra_attacks: i32::MAX,
    costs_have_extras: false,
    continued_lines: &[],
    halves_skill_points: true,
    levels_all_alike: false,
    unseen_behind: 5,
    sight_by_distance: -1,
    joining_is_rewarded: false,
    light_consular_gains: Ability::Charisma,
    dark_sentinel_gains: None,
    benches_by_item: false,
    places: [
        &[(0, Fitting::Part(0)), (1, Fitting::Color), (2, Fitting::Part(0))],
        &[(0, Fitting::Part(4)), (1, Fitting::Part(5)), (2, Fitting::Part(6)), (3, Fitting::Part(7))],
        &[(0, Fitting::Part(1)), (1, Fitting::Part(2)), (2, Fitting::Part(3))],
        &[(1, Fitting::Part(8)), (2, Fitting::Part(9))],
    ],
};

static K2: Profile = Profile {
    // K2 0x006acec0, 0x006ad1a0, 0x006afcd0, 0x006db4a0 and 0x006df2a0.
    moves: &[
        (FeatId::POWER_ATTACK, smash(3)),
        (FeatId::IMPROVED_POWER_ATTACK, smash(7)),
        (FeatId::MASTER_POWER_ATTACK, smash(12)),
        (FeatId::POWER_BLAST, blast(3)),
        (FeatId::IMPROVED_POWER_BLAST, blast(7)),
        (FeatId::MASTER_POWER_BLAST, blast(12)),
        (FeatId::FLURRY, fast(-4, 2)),
        (FeatId::IMPROVED_FLURRY, fast(-2, 1)),
        (FeatId::MASTER_FLURRY, fast(0, 0)),
        (FeatId::RAPID_SHOT, CombatMove { upgrade: 1, ..fast(-4, 4) }),
        (FeatId::IMPROVED_RAPID_SHOT, CombatMove { upgrade: 1, ..fast(-2, 2) }),
        (FeatId::MASTER_RAPID_SHOT, CombatMove { upgrade: 1, ..fast(-1, 1) }),
        (FeatId::CRITICAL_STRIKE, exact(1, Ability::Strength)),
        (FeatId::IMPROVED_CRITICAL_STRIKE, exact(2, Ability::Strength)),
        (FeatId::MASTER_CRITICAL_STRIKE, exact(3, Ability::Strength)),
        (FeatId::SNIPER_SHOT, CombatMove { upgrade: 4, ..exact(1, Ability::Intelligence) }),
        (FeatId::IMPROVED_SNIPER_SHOT, CombatMove { upgrade: 4, ..exact(2, Ability::Intelligence) }),
        (FeatId::MASTER_SNIPER_SHOT, CombatMove { upgrade: 4, ..exact(3, Ability::Intelligence) }),
        (FeatId::FORCE_JUMP, jump(0)),
        (FeatId::ADVANCED_FORCE_JUMP, jump(2)),
        (FeatId::MASTER_FORCE_JUMP, jump(4)),
        (FeatId::SHIELD_BREAKER, CombatMove { drops_shields: true, ..CombatMove::NONE }),
    ],
    limits: Limits {
        ability: Limit { gain: 60, loss: 90 },
        attack: Limit::both(60),
        save: Limit::both(60),
        skill: Limit::both(90),
        damage: Limit::both(108),
    },
    unarmed_dice: [4, 4],
    force_focus: [0, 2, 3, 4],
    close_shot: 0,
    blow_at_shooter: 6,
    saber_finesse: Some(FeatId::FINESSE_LIGHTSABERS),
    duels_with_bare_hands: true,
    force_abilities: &[Ability::Wisdom],
    grip_counts_for_strength: true,
    counts_shared_damage: true,
    counts_all_massive_criticals: true,
    improved_toughness: Cut { fixed: 0, percent: 10, least: 2 },
    deflects_only_blasters: true,
    deflection_can_fall: true,
    most_extra_attacks: 2,
    costs_have_extras: true,
    continued_lines: &[16, 20],
    halves_skill_points: false,
    levels_all_alike: true,
    unseen_behind: 10,
    sight_by_distance: 1,
    joining_is_rewarded: true,
    light_consular_gains: Ability::Wisdom,
    dark_sentinel_gains: Some(Ability::Dexterity),
    benches_by_item: true,
    places: [
        &[
            (0, Fitting::Part(0)),
            (1, Fitting::Color),
            (2, Fitting::Part(0)),
            (3, Fitting::Part(1)),
            (4, Fitting::Part(2)),
            (5, Fitting::Part(3)),
        ],
        &[(0, Fitting::Part(4)), (1, Fitting::Part(5)), (2, Fitting::Part(6))],
        &[(0, Fitting::Part(7)), (1, Fitting::Part(8)), (2, Fitting::Part(9))],
        &[(0, Fitting::Part(10)), (1, Fitting::Part(11))],
    ],
};

/// Less exact, and more damage.
const fn strong(damage: i32) -> CombatMove {
    CombatMove { attack: -3, damage, ..CombatMove::NONE }
}

/// A power attack of K2.
const fn smash(damage: i32) -> CombatMove {
    CombatMove { multiplier: 1, knockdown: Some(Ability::Strength), breaks_shields: true, ..strong(damage) }
}

/// A power blast of K2.
const fn blast(damage: i32) -> CombatMove {
    CombatMove { multiplier: 1, knockdown: Some(Ability::Dexterity), ..strong(damage) }
}

/// One attack more, at a price for attack and defence.
const fn fast(attack: i32, defence_penalty: i32) -> CombatMove {
    CombatMove { attack, extra_attacks: 1, defence_penalty, ..CombatMove::NONE }
}

/// More critical hits that also stun.
const fn exact(threat: i32, stun: Ability) -> CombatMove {
    CombatMove { threat, defence_penalty: 5, stun: Some(stun), ..CombatMove::NONE }
}

const fn jump(bonus: i32) -> CombatMove {
    CombatMove { attack: bonus, damage: bonus, ..CombatMove::NONE }
}
