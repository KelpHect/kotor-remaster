use ke_reflect::Reflect;

use crate::{Creature, Dice, Skill};

/// What a creature has rolled for hiding and for noticing others. The rolls hold for 20 seconds.
///
/// Everybody minds what is around him. The original also has creatures that don't, who roll worse and lose half of their
/// awareness, but nothing ever makes one of them (K1 0x004f7a10, K2 0x00561f30).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct SenseRolls {
    /// Against being seen.
    pub hide: u8,
    /// Against being heard.
    pub sneak: u8,
    pub spot: u8,
    pub listen: u8,
}

impl SenseRolls {
    /// How long rolls hold, in milliseconds.
    pub const DURATION: u32 = 20_000;

    /// The rolls of a creature that has just appeared. K1 0x004f7a10.
    pub fn first(dice: &mut impl Dice) -> Self {
        let mut roll = || dice.roll(1, 10) as u8;
        let (sneak, hide) = (roll(), roll());
        Self { hide, sneak, spot: roll(), listen: roll() }
    }

    /// Rolls again. Who hides rolls between 11 and 20; who doesn't keeps the old rolls for it. K1 0x00502ac0.
    pub fn renew(&mut self, is_hiding: bool, dice: &mut impl Dice) {
        if is_hiding {
            self.hide = dice.roll(1, 10) as u8 + 10;
            self.sneak = dice.roll(1, 10) as u8 + 10;
        }
        self.spot = dice.roll(1, 20) as u8;
        self.listen = dice.roll(1, 20) as u8;
    }
}

/// Someone who hides, seen from someone who might notice it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hiding {
    /// How far apart they are, in metres.
    pub distance: f32,
    pub is_still: bool,
    /// It is the player and stands behind the other, in the part that is out of its view: a quarter in K1, and in K2 what
    /// the template of the creature says.
    pub is_behind: bool,
    pub rolls: SenseRolls,
}

/// Someone who might notice a creature that hides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Watching {
    pub is_still: bool,
    pub is_fighting: bool,
    pub rolls: SenseRolls,
}

impl Creature<'_> {
    /// Whether it sees `other` although that one hides. The caller knows that nothing is between them, that they are near
    /// enough and that it isn't blind. K1 0x004f1fd0, K2 0x00578850.
    pub fn spots(&self, watching: &Watching, other: &Creature, hiding: &Hiding) -> bool {
        let Some(mut margin) = self.margin(watching, other, hiding, watching.rolls.spot, hiding.rolls.hide) else {
            return true;
        };
        let profile = self.rules.profile;
        if hiding.is_behind {
            margin -= profile.unseen_behind;
        }
        let far = hiding.distance * (1.0 / 3.0);
        if far > 2.0 {
            margin += profile.sight_by_distance * (far - 2.0) as i32;
        }
        margin > 0
    }

    /// Whether it hears `other` although that one hides. `surroundings` is what the area adds to listening and what walls
    /// take away; see [`muffled_by_wall`]. K1 0x004fb4b0, K2 0x00577fa0.
    pub fn hears(&self, watching: &Watching, other: &Creature, hiding: &Hiding, surroundings: i32) -> bool {
        let Some(margin) = self.margin(watching, other, hiding, watching.rolls.listen, hiding.rolls.sneak) else {
            return true;
        };
        let size = match other.size {
            1 => -8,
            2 => -4,
            4 => 4,
            5 => 8,
            _ => 0,
        };
        margin + surroundings + size - (hiding.distance * (1.0 / 3.0)) as i32 > 0
    }

    /// How much better its awareness is than the other's stealth. `None` when the other can't hide at all.
    fn margin(&self, watching: &Watching, other: &Creature, hiding: &Hiding, notice: u8, hide: u8) -> Option<i32> {
        let stealth = other.skill(Skill::Stealth, Some(self.as_opponent()));
        if stealth == 0 {
            return None;
        }
        let awareness = self.skill(Skill::Awareness, Some(other.as_opponent()));
        let mut margin = i32::from(notice) + awareness - stealth - i32::from(hide);
        for (is_so, change) in [(watching.is_fighting, -10), (hiding.is_still, -5), (watching.is_still, 5)] {
            if is_so {
                margin += change;
            }
        }
        Some(margin)
    }
}

/// What a wall takes from listening, for its thickness in metres. Inside, where a way leads around it, it takes 2 instead,
/// and without a way nothing is heard. K1 0x004fb4b0.
pub fn muffled_by_wall(thickness: f32) -> i32 {
    -5 * thickness as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, dice, k2_rules, rules, sheet};
    use crate::{Equipment, Rules, Sheet, SkillRanks};

    const ROLLS: SenseRolls = SenseRolls { hide: 11, sneak: 11, spot: 11, listen: 11 };

    fn skilled(awareness: i8, stealth: i8) -> Sheet {
        Sheet { skills: SkillRanks::new([0, 0, stealth, awareness, 0, 0, 0, 0]), ..sheet(0, 1) }
    }

    /// Whether someone with this awareness sees and hears someone with this stealth.
    fn notices(awareness: i8, stealth: i8, watching: Watching, hiding: Hiding, size: u8) -> (bool, bool) {
        notices_in(rules(), awareness, stealth, watching, hiding, size)
    }

    fn notices_in(
        rules: Rules,
        awareness: i8,
        stealth: i8,
        watching: Watching,
        hiding: Hiding,
        size: u8,
    ) -> (bool, bool) {
        let equipment = Equipment::default();
        let (watcher, hider) = (skilled(awareness, 0), skilled(0, stealth));
        let watcher = creature(&rules, &watcher, &equipment, &[]);
        let hider = Creature { size, ..creature(&rules, &hider, &equipment, &[]) };
        (watcher.spots(&watching, &hider, &hiding), watcher.hears(&watching, &hider, &hiding, 0))
    }

    fn watching() -> Watching {
        Watching { is_still: false, is_fighting: false, rolls: ROLLS }
    }

    fn near() -> Hiding {
        Hiding { distance: 1.0, is_still: false, is_behind: false, rolls: ROLLS }
    }

    #[test]
    fn awareness_has_to_beat_stealth() {
        let notices = |awareness, stealth| notices(awareness, stealth, watching(), near(), 3);
        assert_eq!([notices(5, 5), notices(6, 5)], [(false, false), (true, true)]);
        assert_eq!(notices(0, 0), (true, true), "nobody hides without the skill");
    }

    #[test]
    fn the_situation_counts_for_both_senses() {
        let notices = |awareness, watching, hiding| notices(awareness, 5, watching, hiding, 3);
        let fighting = Watching { is_fighting: true, ..watching() };
        assert_eq!([notices(15, fighting, near()), notices(16, fighting, near())], [(false, false), (true, true)]);
        let still = Hiding { is_still: true, ..near() };
        assert_eq!([notices(10, watching(), still), notices(11, watching(), still)], [(false, false), (true, true)]);
        let waiting = Watching { is_still: true, ..watching() };
        assert_eq!([notices(0, waiting, near()), notices(1, waiting, near())], [(false, false), (true, true)]);
    }

    #[test]
    fn only_eyes_care_about_the_back_and_only_ears_about_the_size() {
        let behind = Hiding { is_behind: true, ..near() };
        assert_eq!(notices(10, 5, watching(), behind, 3), (false, true));
        assert_eq!(
            [notices(9, 5, watching(), near(), 2), notices(0, 3, watching(), near(), 4)],
            [(true, false), (false, true)]
        );
    }

    #[test]
    fn distance_helps_against_eyes_from_nine_metres_on_and_against_ears_from_three() {
        let at = |distance| notices(6, 5, watching(), Hiding { distance, ..near() }, 3);
        assert_eq!([at(2.9), at(3.1), at(8.9), at(9.1)], [(true, true), (true, false), (true, false), (false, false)]);
    }

    #[test]
    fn in_the_second_game_distance_helps_the_eyes_and_the_back_counts_twice() {
        let sees = |awareness, hiding| notices_in(k2_rules(), awareness, 5, watching(), hiding, 3).0;
        let at = |distance| Hiding { distance, ..near() };
        assert_eq!([sees(5, at(8.9)), sees(5, at(9.1))], [false, true]);
        let behind = Hiding { is_behind: true, ..near() };
        assert_eq!([sees(15, behind), sees(16, behind)], [false, true]);
    }

    #[test]
    fn walls_muffle_by_whole_metres() {
        assert_eq!([0.4, 1.0, 2.9].map(muffled_by_wall), [0, -5, -10]);
    }

    #[test]
    fn who_hides_rolls_high_and_who_does_not_keeps_the_old_rolls_for_it() {
        let first = SenseRolls::first(&mut dice([1, 2, 3, 4]));
        assert_eq!(first, SenseRolls { sneak: 1, hide: 2, spot: 3, listen: 4 });
        let mut rolls = first;
        rolls.renew(true, &mut dice([5, 6, 20, 19]));
        assert_eq!(rolls, SenseRolls { hide: 15, sneak: 16, spot: 20, listen: 19 });
        rolls.renew(false, &mut dice([12, 7]));
        assert_eq!(rolls, SenseRolls { hide: 15, sneak: 16, spot: 12, listen: 7 });
    }
}
