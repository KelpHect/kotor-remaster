use ke_rules::{FeatId, Wield};

use crate::content::Content;
use crate::object::Object;
use crate::script::Ctx;

/// What decides which clips a creature has for a fight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Fighter {
    /// Whether it moves like a person. All others have the few clips of creatures.
    pub is_person: bool,
    /// What it holds, by the numbers that the tables use (K1 0x00613710): 1 a stun baton, 2 a blade, 3 a staff, 4 two blades,
    /// 5 a pistol, 6 two pistols, 7 a rifle, 8 nothing, 9 a heavy weapon, 0 what doesn't go together.
    pub arms: u8,
    /// Whether it fights with a blade or a staff. Two who do have clips that fit together (K1 0x004d2b70).
    pub fences: bool,
}

impl Fighter {
    pub fn new(is_person: bool, right: Option<Wield>, left: Option<Wield>) -> Self {
        let arms = match (right, left) {
            (None, None) => 8,
            (Some(Wield::StunBaton), None) => 1,
            (Some(Wield::OneHanded), None) => 2,
            (Some(Wield::TwoHanded), None) => 3,
            (Some(_), Some(Wield::OneHanded)) => 4,
            (Some(Wield::Pistol), None) => 5,
            (Some(_), Some(Wield::Pistol)) => 6,
            (Some(Wield::Rifle), None) => 7,
            (Some(Wield::Heavy), None) => 9,
            _ => 0,
        };
        Self { is_person, arms, fences: matches!(right, Some(Wield::OneHanded | Wield::TwoHanded)) }
    }
}

/// How the clip of an attack with a blade or bare hands is chosen. All rows are those of `animations.2da`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Move {
    pub feat: Option<FeatId>,
    /// Whether the two take turns with clips that fit together.
    pub is_duel: bool,
    /// Whether one of the two is no person. Then the clips needn't fit.
    pub meets_beast: bool,
}

impl Move {
    /// How many clips there are to choose from: five for a duel of two persons, otherwise two (K1 0x0060d0e0).
    pub fn variants(self) -> i32 {
        if self.is_duel && !self.meets_beast { 5 } else { 2 }
    }

    /// The row of the clip (K1 0x00613da0). Some weapons have none for it.
    pub fn row(self, me: Fighter, variant: i32) -> Option<i32> {
        if let Some(feat) = self.feat.filter(|_| me.is_person) {
            let place = usize::from(me.arms).checked_sub(1)?;
            return special_rows(feat)?.get(place).copied().filter(|row| *row != 0);
        }
        let Self { is_duel, meets_beast, .. } = self;
        Some(match me.arms {
            _ if !me.is_person => 276 + variant,
            1 => 87 + variant % 2,
            8 => 247 + variant % 2,
            2 => {
                variant
                    + if !is_duel {
                        122
                    } else if meets_beast {
                        125
                    } else {
                        94
                    }
            }
            3 => {
                variant
                    + if !is_duel {
                        163
                    } else if meets_beast {
                        166
                    } else {
                        135
                    }
            }
            4 => {
                variant
                    + if !is_duel {
                        204
                    } else if meets_beast {
                        207
                    } else {
                        176
                    }
            }
            _ => return None,
        })
    }
}

/// The clips for a special way of attacking, with a baton, a blade, a staff and two blades.
fn special_rows(feat: FeatId) -> Option<[i32; 4]> {
    Some(match feat {
        FeatId::CRITICAL_STRIKE | FeatId::IMPROVED_CRITICAL_STRIKE | FeatId::MASTER_CRITICAL_STRIKE => {
            [87, 113, 154, 195]
        }
        FeatId::FLURRY | FeatId::IMPROVED_FLURRY | FeatId::MASTER_FLURRY => [88, 114, 155, 196],
        FeatId::POWER_ATTACK | FeatId::IMPROVED_POWER_ATTACK | FeatId::MASTER_POWER_ATTACK => [87, 115, 156, 197],
        FeatId::FORCE_JUMP | FeatId::ADVANCED_FORCE_JUMP | FeatId::MASTER_FORCE_JUMP => [0, 386, 387, 388],
        _ => return None,
    })
}

/// The row of the clip for a shot (K1 0x00614110).
pub(super) fn shot_row(me: Fighter, feat: Option<FeatId>) -> Option<i32> {
    // For a creature that is no person, then for a pistol, two of them, a rifle and a heavy weapon.
    let rows = match feat {
        Some(FeatId::POWER_BLAST | FeatId::IMPROVED_POWER_BLAST | FeatId::MASTER_POWER_BLAST) => {
            [361, 362, 363, 364, 365]
        }
        Some(FeatId::RAPID_SHOT | FeatId::IMPROVED_RAPID_SHOT | FeatId::MASTER_RAPID_SHOT) => [289, 218, 232, 240, 353],
        Some(FeatId::SNIPER_SHOT | FeatId::IMPROVED_SNIPER_SHOT | FeatId::MASTER_SNIPER_SHOT) => {
            [351, 219, 233, 241, 354]
        }
        _ => [288, 217, 231, 239, 352],
    };
    match me.arms {
        _ if !me.is_person => Some(rows[0]),
        5 => Some(rows[1]),
        6 => Some(rows[2]),
        7 => Some(rows[3]),
        9 => Some(rows[4]),
        _ => None,
    }
}

/// How the one who is attacked answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reaction {
    /// It is hit.
    Damage,
    /// It avoids the blow.
    Dodge,
    /// It stops the blow or the bolt.
    Parry,
}

/// The clip that answers the attack with this row, for somebody who holds this (K1 0x0060d140).
pub(super) fn reaction_row(content: &Content, attack: i32, reaction: Reaction, them: Fighter) -> Option<i32> {
    let table = content.table("combatanimations")?;
    let name = match reaction {
        Reaction::Damage => "damage",
        Reaction::Dodge => "dodge",
        Reaction::Parry => "parry",
    };
    let arms = if them.is_person { them.arms } else { 0 };
    table.int(table.row(&attack.to_string())?, table.column(&format!("{name}{arms}")))
}

/// When the blow with this number lands, counted from 0, in milliseconds after the start (K1 0x005b4f30). The tables only
/// know the first blow of a clip; the others follow it as soon as they can.
pub(super) fn hit_time(content: &Content, attack: Option<i32>, blow: usize) -> i32 {
    let time = || {
        let table = content.table("combatanimations")?;
        table.int(table.row(&attack?.to_string())?, table.column(&format!("hit{}", blow + 1)))
    };
    time().unwrap_or(0)
}

/// A shot of an attack. There are more of them than the attack has chances to hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Shot {
    /// When it leaves the weapon, in milliseconds after the start.
    pub at: i32,
    /// Whether the weapon in the left hand fires it.
    pub is_left: bool,
}

/// The shots of the clip with this row (K1 0x005b4fb0). Some creatures have their own in the same clip.
pub(super) fn shots(ctx: &Ctx<'_>, me: &Object, attack: Option<i32>) -> Vec<Shot> {
    /// The appearance whose clips have other times.
    const HK_47: i32 = 3;
    let find = || {
        let attack = attack?.to_string();
        let table = ctx.content.table("weapondischarge")?;
        let appearance = me.creature()?.appearance;
        let is_droid = table.int(table.row(&attack)?, table.column("droid")).unwrap_or(0) != 0;
        let name = if is_droid {
            let models = ctx.content.table("appearance")?;
            let model = models.text(usize::try_from(appearance).ok()?, models.column("race"))?;
            let codes = ctx.content.table("droiddischarge")?;
            let code = codes.text(codes.row(model)?, codes.column(&attack))?;
            format!("{code}_{attack}")
        } else if appearance == HK_47 {
            format!("{HK_47}_{attack}")
        } else {
            attack
        };
        let row = table.row(&name)?;
        let mask = table.text(row, table.column("switchmask")).unwrap_or_default().as_bytes();
        let count = usize::try_from(table.int(row, table.column("shots"))?).ok()?;
        let shot = |number: usize| Shot {
            at: table.int(row, table.column(&format!("shot{}", number + 1))).unwrap_or(0),
            is_left: mask.get(number) == Some(&b'1'),
        };
        Some((0..count).map(shot).collect())
    };
    find().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    const PERSON: fn(u8) -> Fighter = |arms| Fighter { is_person: true, arms, fences: false };

    #[test]
    fn what_the_hands_hold_has_a_number() {
        let arms = |right, left| Fighter::new(true, right, left).arms;
        assert_eq!(
            [arms(None, None), arms(Some(Wield::OneHanded), None), arms(Some(Wield::TwoHanded), None)],
            [8, 2, 3]
        );
        assert_eq!(arms(Some(Wield::OneHanded), Some(Wield::OneHanded)), 4);
        assert_eq!(arms(Some(Wield::Pistol), Some(Wield::Pistol)), 6);
        assert_eq!(arms(None, Some(Wield::OneHanded)), 0, "nobody holds a blade in the left hand only");
    }

    #[test]
    fn duels_of_persons_have_clips_of_their_own() {
        let plain = Move { feat: None, is_duel: true, meets_beast: false };
        assert_eq!((plain.variants(), plain.row(PERSON(2), 4)), (5, Some(98)));
        let single = Move { is_duel: false, ..plain };
        assert_eq!((single.variants(), single.row(PERSON(2), 1)), (2, Some(123)));
        let beast = Move { meets_beast: true, ..plain };
        assert_eq!((beast.variants(), beast.row(PERSON(4), 1)), (2, Some(208)));
        assert_eq!(plain.row(Fighter { is_person: false, ..PERSON(8) }, 1), Some(277));
        assert_eq!(plain.row(PERSON(8), 3), Some(248), "bare hands have two clips");
        assert_eq!(plain.row(PERSON(5), 0), None, "a pistol is no club");
    }

    #[test]
    fn a_special_attack_has_one_clip_for_each_weapon() {
        let jump = Move { feat: Some(FeatId::MASTER_FORCE_JUMP), is_duel: true, meets_beast: false };
        assert_eq!(
            [1, 2, 3, 4, 8].map(|arms| jump.row(PERSON(arms), 0)),
            [None, Some(386), Some(387), Some(388), None]
        );
        let flurry = Move { feat: Some(FeatId::FLURRY), ..jump };
        assert_eq!(flurry.row(PERSON(3), 0), Some(155));
        assert_eq!(shot_row(PERSON(7), Some(FeatId::RAPID_SHOT)), Some(240));
        assert_eq!([shot_row(PERSON(2), None), shot_row(PERSON(9), None)], [None, Some(352)]);
    }
}
