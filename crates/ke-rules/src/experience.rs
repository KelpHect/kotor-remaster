use crate::Rules;
use crate::table::{Source, TableError};
use ke_formats::{Game, TwoDa};

/// What kills are worth, and how much of it each member of the party gets.
#[derive(Clone, Debug)]
pub(crate) struct Rewards {
    /// By the level of the player, from 1, then by the challenge rating of the creature.
    kills: Vec<Vec<u32>>,
    /// The last row and column that count. K2's table is larger than that.
    last_kill: usize,
    /// The percentage that each companion gets.
    companions: Vec<u32>,
    /// The percentage that everyone gets.
    everyone: u32,
    /// The percentage that each member of the party adds to a kill. 0 in both games.
    per_member: u32,
}

impl Rewards {
    pub fn read<F: FnMut(&str) -> Option<TwoDa>>(game: Game, source: &mut Source<F>) -> Result<Self, TableError> {
        let kills = source.table("xptable")?;
        // The first column has the level. The others have no names in common between the games.
        let columns = (1..).map_while(|index| kills.column_at(index)).collect::<Vec<_>>();
        let kills = (0..kills.rows()).map(|row| columns.iter().map(|column| column.number(row)).collect());
        let party = source.table("npc")?;
        let percent = party.column("percentxp")?;
        // The two rows after the companions are for everyone. K1 0x004ef930 and 0x004fb1e0, K2 0x0058a9f0 and 0x00575600.
        let (companions, last_kill) = match game {
            Game::K1 => (9, usize::MAX),
            Game::K2 => (13, 30),
        };
        Ok(Self {
            kills: kills.collect::<Result<_, _>>()?,
            last_kill,
            companions: (0..companions).map(|row| percent.number(row)).collect::<Result<_, _>>()?,
            everyone: percent.number(companions)?,
            per_member: percent.number(companions + 1)?,
        })
    }
}

/// A share in percent, rounded up. The original multiplies fractions, which gives the same for all numbers of both games.
fn share(amount: u32, percent: u32) -> u32 {
    (u64::from(amount) * u64::from(percent)).div_ceil(100) as u32
}

/// `amount` with what a companion adds who has the feat Mentor and is at `level`. The first one with the feat counts. K2
/// 0x005fe0c0.
///
/// The original stores 5 and 7 percent as a little more than that and rounds up, so that 100 become 106 and 108.
pub fn mentored_experience(amount: u32, level: u8) -> u32 {
    let share = match level {
        0 => 0.0,
        1..=6 => 0.03_f32,
        7..=12 => 0.05,
        13.. => 0.07,
    };
    amount + (f64::from(share) * f64::from(amount)).ceil() as u32
}

/// What becomes of the experience of a companion whom the player meets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Joining {
    /// What it receives at once. Like all experience this is shared out by [`Rules::experience_share`].
    pub received: u32,
    /// How much of its experience never counts as gained with the party.
    pub brought: u32,
}

impl Rules {
    /// The experience that the party gets when it kills a creature with this challenge rating. It depends on the level that
    /// the `experience` of the player allows, not on the levels that were taken. K1 0x004f19e0 and 0x004fb1e0.
    pub fn kill_experience(&self, experience: u32, challenge: f32, party: u8) -> u32 {
        let rewards = &self.rewards;
        let level = (0..self.max_level()).rfind(|level| experience >= self.experience_after(*level)).unwrap_or(0);
        let row = usize::from(level).min(rewards.last_kill);
        let column = (challenge as usize).min(rewards.last_kill);
        let kill = rewards.kills.get(row).and_then(|row| row.get(column)).copied().unwrap_or(0);
        share(share(kill, rewards.everyone), 100 + rewards.per_member * u32::from(party))
    }

    /// What one member of the party gets out of `amount`: a companion by its row in `npc.2da`, or the player. K1
    /// 0x004ef930.
    pub fn experience_share(&self, amount: u32, companion: Option<u8>) -> u32 {
        let own = companion.map_or(100, |companion| self.companion_percentage(companion));
        share(share(amount, own), self.rewards.everyone)
    }

    /// What a companion receives who comes along again after missing something. The party has got `party` so far, and the
    /// companion `gained` since it joined. That can be less than nothing: a companion with less experience than its level
    /// takes reaches that in this way. Like all experience this is shared out by [`Rules::experience_share`]. K1 0x00565130.
    pub fn missed_experience(&self, companion: u8, party: u32, gained: i32) -> u32 {
        let percent = f64::from(self.companion_percentage(companion));
        if percent == 0.0 || i64::from(gained) >= (f64::from(party) * percent * f64::from(0.01_f32)) as i64 {
            return 0;
        }
        (i64::from(party) - (f64::from(gained) / percent * 100.0) as i64) as u32
    }

    /// What happens to the experience of a companion of this level when it is met. The party has got `party` so far. K1
    /// 0x00564300, K2 0x005f9ff0.
    pub fn joining(&self, companion: u8, level: u8, party: u32) -> Joining {
        // The original adds up a thousand more for each level instead of reading the table, which says the same.
        let needed = 500 * u32::from(level) * u32::from(level).saturating_sub(1);
        let percent = f64::from(self.companion_percentage(companion));
        if self.profile.joining_is_rewarded {
            let share = (f64::from(party) * f64::from((percent / 100.0) as f32)) as u32;
            Joining { received: if share < needed { needed - share } else { share }, brought: 0 }
        } else {
            let share = (f64::from(party) * (percent * f64::from(0.01_f32))) as u32;
            Joining { received: 0, brought: needed.saturating_sub(share) }
        }
    }

    fn companion_percentage(&self, companion: u8) -> u32 {
        self.rewards.companions.get(usize::from(companion)).copied().unwrap_or(100)
    }
}

#[cfg(test)]
mod tests {
    use super::{Joining, mentored_experience};
    use crate::testing::{k2_rules, rules};

    #[test]
    fn a_mentor_teaches_more_with_every_few_levels() {
        assert_eq!([0, 1, 6, 7, 12, 13].map(|level| mentored_experience(100, level)), [100, 103, 103, 106, 106, 108]);
        assert_eq!([mentored_experience(0, 13), mentored_experience(10, 1)], [0, 11], "always at least one more");
    }

    #[test]
    fn a_kill_is_worth_less_to_a_higher_level() {
        let rules = rules();
        let kill = |experience, challenge| rules.kill_experience(experience, challenge, 3);
        assert_eq!([kill(0, 1.0), kill(999, 1.9), kill(1000, 1.0), kill(5999, 1.0)], [75, 75, 60, 50]);
        assert_eq!([kill(0, 0.25), kill(0, 3.0)], [50, 0], "there is no column for 3");
    }

    #[test]
    fn companions_get_a_part_rounded_up() {
        let rules = rules();
        let share = |amount, companion| rules.experience_share(amount, companion);
        assert_eq!([share(100, None), share(100, Some(0)), share(101, Some(0))], [100, 80, 81]);
        assert_eq!([share(100, Some(1)), share(1, Some(0))], [0, 1]);
    }

    #[test]
    fn a_companion_who_comes_along_catches_up() {
        let rules = rules();
        assert_eq!(rules.missed_experience(0, 1000, 400), 500, "400 came from 500");
        assert_eq!(rules.experience_share(500, Some(0)) + 400, 800, "which is 80 percent of 1000");
        assert_eq!([rules.missed_experience(0, 1000, 800), rules.missed_experience(1, 1000, 0)], [0, 0]);
    }

    #[test]
    fn a_companion_of_the_first_game_reaches_what_its_level_takes() {
        let rules = rules();
        let Joining { received, brought } = rules.joining(0, 4, 0);
        assert_eq!((received, brought), (0, 6000), "the experience of level 4");
        let missed = rules.missed_experience(0, 0, 500 - brought as i32);
        assert_eq!(500 + rules.experience_share(missed, Some(0)), 6000, "although its template has only 500");
        assert_eq!(rules.joining(0, 4, 5000).brought, 2001, "the party's 5000 are 3999 for it");
        assert_eq!(rules.joining(0, 4, 50_000).brought, 0);
    }

    #[test]
    fn a_companion_of_the_second_game_receives_everything_at_once() {
        let joining = |party| k2_rules().joining(0, 4, party);
        assert_eq!(joining(5000), Joining { received: 2000, brought: 0 }, "what is missing to level 4");
        assert_eq!(joining(10_000).received, 8000, "or its share, when that is more");
    }
}
