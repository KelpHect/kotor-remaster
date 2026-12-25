use crate::table::{Source, TableError};
use crate::{Growth, Rules, Sheet};
use ke_formats::TwoDa;

/// How K2 makes its creatures as strong as the player is when they appear. Members of the party aren't changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scaling {
    /// How often its own hit points count. They are multiplied once, when it appears, and saved like that: see
    /// [`Scaling::strengthen`].
    pub hit_points: i32,
    /// How often the dice of its weapons count. K2 0x006adec0.
    pub damage: i32,
    /// Added to its attack rolls. K2 0x006a6f80.
    pub attack: i32,
    /// Added to its defence. K2 0x0057e530.
    pub defence: i32,
    /// Added to its saving throws. K2 0x006b73a0.
    pub saves: i32,
    /// Added to its level. K2 0x006a4e00.
    pub level: i32,
    /// The challenge rating that takes the place of its own. K2 0x00575b20.
    pub challenge: Option<i32>,
}

impl Scaling {
    /// Of a creature that stays as it is.
    pub const NONE: Self =
        Self { hit_points: 1, damage: 1, attack: 0, defence: 0, saves: 0, level: 0, challenge: None };
}

impl Scaling {
    /// Gives a creature that has just appeared more hit points. K2 0x0058bce0.
    pub fn strengthen(&self, sheet: &mut Sheet) {
        if let Growth::Total { hit_points, .. } = &mut sheet.growth {
            *hit_points *= self.hit_points;
        }
    }
}

impl Default for Scaling {
    fn default() -> Self {
        Self::NONE
    }
}

/// A row of `autobalance.2da`: what each level of the player adds.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Balance {
    hit_points: f32,
    attack: f32,
    defence: f32,
    damage: f32,
    saves: f32,
    level: f32,
    challenge: i32,
}

/// K1 has no such table.
pub(crate) fn read_balances<F: FnMut(&str) -> Option<TwoDa>>(
    source: &mut Source<F>,
) -> Result<Vec<Balance>, TableError> {
    let Ok(table) = source.table("autobalance") else { return Ok(vec![]) };
    let (hit_points, attack, defence) =
        (table.column("vpmult")?, table.column("tohitmult")?, table.column("armormult")?);
    let (damage, saves, level) = (table.column("damagemult")?, table.column("savemult")?, table.column("levelmult")?);
    let challenge = table.column("crmod")?;
    let read = |row| Balance {
        hit_points: hit_points.float(row),
        attack: attack.float(row),
        defence: defence.float(row),
        damage: damage.float(row),
        saves: saves.float(row),
        level: level.float(row),
        challenge: challenge.int(row),
    };
    Ok((0..table.rows()).map(read).collect())
}

impl Rules {
    /// How a creature changes that appears when the player has `player_level`, which the original asks the global number
    /// `G_PC_LEVEL` of the scripts for (K2 0x0058bce0). `set` is the row of `autobalance.2da` that its template names; row 0
    /// changes nothing.
    pub fn scaling(&self, set: u8, player_level: u8) -> Scaling {
        let Some(balance) = self.balances.get(usize::from(set)).filter(|_| set != 0) else { return Scaling::NONE };
        let level = i32::from(player_level.max(1));
        let times = |share: f32, levels: i32| (f64::from(levels) * f64::from(share)) as i32;
        Scaling {
            // The player's level counts one less here than for the damage.
            hit_points: times(balance.hit_points, (level - 1).max(1) - 1) + 1,
            damage: times(balance.damage, level - 1) + 1,
            attack: times(balance.attack, level),
            defence: times(balance.defence, level),
            saves: times(balance.saves, level),
            level: times(balance.level, level) - 1,
            challenge: Some((balance.challenge + level).max(0)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{k2_rules, rules};

    #[test]
    fn a_creature_grows_with_the_player() {
        let rules = k2_rules();
        let expected =
            Scaling { hit_points: 5, damage: 2, attack: 9, defence: 6, saves: 9, level: 7, challenge: Some(8) };
        assert_eq!(rules.scaling(1, 11), expected, "hit points count 9 levels, damage counts 10");
        assert_eq!(rules.scaling(1, 10).attack, 8, "0.9 is a little less than that in the table");
        let first =
            Scaling { hit_points: 1, damage: 1, attack: 0, defence: 0, saves: 0, level: -1, challenge: Some(0) };
        assert_eq!([rules.scaling(1, 1), rules.scaling(1, 0)], [first; 2]);
    }

    #[test]
    fn a_creature_that_appears_gets_its_hit_points_once() {
        let mut sheet = crate::testing::sheet(0, 2);
        let scaling = Scaling { hit_points: 5, ..Scaling::NONE };
        let before = sheet.clone();
        scaling.strengthen(&mut sheet);
        assert_eq!(sheet, before, "the player has dice");
        sheet.growth = Growth::Total { hit_points: 12, force_points: 3 };
        scaling.strengthen(&mut sheet);
        assert_eq!(sheet.growth, Growth::Total { hit_points: 60, force_points: 3 });
    }

    #[test]
    fn row_0_and_the_first_game_leave_creatures_alone() {
        assert_eq!(k2_rules().scaling(0, 10), Scaling::NONE);
        assert_eq!(k2_rules().scaling(9, 10), Scaling::NONE);
        assert_eq!(rules().scaling(1, 10), Scaling::NONE);
    }
}
