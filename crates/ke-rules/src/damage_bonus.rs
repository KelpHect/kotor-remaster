use crate::Dice;

/// Extra damage: a row of `iprp_damagecost.2da`. The rows up to 5 are that many points, the others are dice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct DamageBonus {
    dice: u8,
    /// The sides of the dice, or the points when there are no dice.
    size: u8,
    /// How good the row is compared to the others.
    pub(crate) rank: i32,
}

impl DamageBonus {
    /// The bonus of the row `number`, which has these dice in its columns.
    pub(crate) fn new(number: i32, dice: u8, die: u8, rank: i32) -> Self {
        match dice {
            0 => Self { dice, size: number.clamp(0, 5) as u8, rank },
            _ => Self { dice, size: die, rank },
        }
    }

    /// The least it can add.
    pub fn min(self) -> i32 {
        if self.dice == 0 { self.size.into() } else { self.dice.into() }
    }

    /// The most it can add.
    pub fn max(self) -> i32 {
        i32::from(self.size) * i32::from(self.dice.max(1))
    }

    /// Whether it is the same every time, so that no die is rolled for it.
    pub fn is_fixed(self) -> bool {
        self.dice == 0
    }

    /// What it adds this time.
    pub fn roll(self, dice: &mut impl Dice) -> i32 {
        if self.dice == 0 { self.size.into() } else { dice.roll(self.dice, self.size) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_are_fixed_and_dice_are_rolled() {
        let mut draws = 0;
        let mut dice = || {
            draws += 1;
            3
        };
        let points = DamageBonus::new(4, 0, 0, 6);
        assert_eq!((points.min(), points.max(), points.roll(&mut dice)), (4, 4, 4));
        let two_d6 = DamageBonus::new(10, 2, 6, 10);
        assert_eq!((two_d6.min(), two_d6.max(), two_d6.roll(&mut dice)), (2, 12, 8));
        assert_eq!(draws, 2);
    }
}
