use crate::table::{Source, TableError};
use crate::{DamageTypes, EffectKind, Rules};
use ke_formats::TwoDa;

/// A row of `forceshields.2da`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct EnergyShield {
    types: DamageTypes,
    weak_to: DamageTypes,
    amount: i32,
    left: i32,
}

pub(crate) fn read_shields<F: FnMut(&str) -> Option<TwoDa>>(
    source: &mut Source<F>,
) -> Result<Vec<EnergyShield>, TableError> {
    let table = source.table("forceshields")?;
    let (types, weak_to) = (table.column("damageflags")?, table.column("vulnerflags")?);
    let (amount, left) = (table.column("resistance")?, table.column("amount")?);
    let read = |row| EnergyShield {
        types: DamageTypes::from_bits(types.int(row) as u16),
        weak_to: DamageTypes::from_bits(weak_to.int(row) as u16),
        amount: amount.int(row),
        left: left.int(row),
    };
    Ok((0..table.rows()).map(read).collect())
}

impl Rules {
    /// What the energy shield of this row of `forceshields.2da` does for its wearer. Someone has only one at a time: a new
    /// one takes the place of the old one. K1 0x004df540, K2 0x00594810.
    pub fn energy_shield(&self, row: u16) -> Option<EffectKind> {
        let EnergyShield { types, weak_to, amount, left } = *self.shields.get(usize::from(row))?;
        Some(EffectKind::DamageResistance { types, amount, left: Some(left), weak_to, is_shield: true })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shield_takes_the_kinds_of_its_row() {
        let rules = crate::testing::rules();
        let expected = EffectKind::DamageResistance {
            types: DamageTypes::FIRE | DamageTypes::BLASTER,
            amount: 300,
            left: Some(20),
            weak_to: DamageTypes::ION,
            is_shield: true,
        };
        assert_eq!([rules.energy_shield(1), rules.energy_shield(2)], [Some(expected), None]);
    }
}
