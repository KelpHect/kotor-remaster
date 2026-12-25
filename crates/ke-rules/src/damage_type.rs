use std::ops::BitOr;

use ke_reflect::Reflect;

/// A set of kinds of damage. The numbers are those of scripts and of `baseitems.2da`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
pub struct DamageTypes(u16);

impl DamageTypes {
    pub const NONE: Self = Self(0);
    pub const BLUDGEONING: Self = Self(1);
    pub const PIERCING: Self = Self(1 << 1);
    pub const SLASHING: Self = Self(1 << 2);
    /// Damage that nothing is made against. A weapon without a kind of its own has it.
    pub const UNIVERSAL: Self = Self(1 << 3);
    pub const ACID: Self = Self(1 << 4);
    pub const COLD: Self = Self(1 << 5);
    pub const LIGHT_SIDE: Self = Self(1 << 6);
    pub const ELECTRICAL: Self = Self(1 << 7);
    pub const FIRE: Self = Self(1 << 8);
    pub const DARK_SIDE: Self = Self(1 << 9);
    pub const SONIC: Self = Self(1 << 10);
    pub const ION: Self = Self(1 << 11);
    pub const BLASTER: Self = Self(1 << 12);
    /// The three kinds that a blow by hand or blade does.
    pub const PHYSICAL: Self = Self(0b111);

    /// How many kinds the original has room for.
    pub const COUNT: usize = 15;

    /// The set with these bits.
    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    /// The set as the original stores it.
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// The kind with this number, which is also its row in `iprp_damagetype.2da`. `None` when there is no such kind.
    pub fn from_index(index: usize) -> Option<Self> {
        (index < Self::COUNT).then(|| Self(1 << index))
    }

    /// Whether the set is empty.
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Whether the two sets have a kind in common.
    pub const fn intersects(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }

    /// The kinds of the set, from the lowest number.
    pub fn iter(self) -> impl Iterator<Item = usize> {
        (0..Self::COUNT).filter(move |index| self.0 >> index & 1 != 0)
    }

    /// The one place where the damage of this set is booked. The original rounds the logarithm of the number, so damage of
    /// several kinds goes to the highest, or to the kind above it. K1 0x004d20d0.
    pub fn place(self) -> Option<usize> {
        let floor = u32::from(self.0).checked_ilog2()?;
        let above = u64::from(self.0).pow(2) > 1 << (2 * floor + 1);
        Some(floor as usize + usize::from(above))
    }
}

impl BitOr for DamageTypes {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn damage_of_one_kind_is_booked_under_its_number() {
        for index in 0..DamageTypes::COUNT {
            assert_eq!(DamageTypes::from_index(index).and_then(DamageTypes::place), Some(index));
        }
        assert_eq!(DamageTypes::NONE.place(), None);
        assert_eq!(DamageTypes::from_index(DamageTypes::COUNT), None);
    }

    #[test]
    fn mixed_damage_is_booked_where_the_rounded_logarithm_points() {
        // log2 of 3, 5, 6 and 7 is 1.58, 2.32, 2.58 and 2.81.
        let place = |bits| DamageTypes::from_bits(bits).place();
        assert_eq!([place(3), place(5), place(6), place(7)], [Some(2), Some(2), Some(3), Some(3)]);
    }

    #[test]
    fn a_set_lists_its_kinds() {
        let types = DamageTypes::PIERCING | DamageTypes::FIRE;
        assert_eq!(types.iter().collect::<Vec<_>>(), [1, 8]);
        assert!(types.intersects(DamageTypes::PHYSICAL) && !types.intersects(DamageTypes::COLD));
    }
}
