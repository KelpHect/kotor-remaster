use crate::{BaseItemId, Creature, PowerId, Slot};

/// A way of fighting or of using the Force that a Jedi can take on in K2. The numbers are the rows in `spells.2da`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Form {
    ShiiCho = 258,
    Makashi = 259,
    Soresu = 260,
    Ataru = 261,
    Shien = 262,
    Niman = 263,
    Juyo = 264,
    ForceFocus = 265,
    ForcePotency = 266,
    ForceAffinity = 267,
    ForceMastery = 268,
}

impl Form {
    const ALL: [Self; 11] = [
        Self::ShiiCho,
        Self::Makashi,
        Self::Soresu,
        Self::Ataru,
        Self::Shien,
        Self::Niman,
        Self::Juyo,
        Self::ForceFocus,
        Self::ForcePotency,
        Self::ForceAffinity,
        Self::ForceMastery,
    ];

    /// The form behind a row of `spells.2da`.
    pub fn from_power(power: PowerId) -> Option<Self> {
        Self::ALL.into_iter().find(|form| *form as u16 == power.0)
    }

    /// Whether it is for lightsabers. Without one in the right hand such a form does nothing. K2 0x005763e0.
    pub fn needs_lightsaber(self) -> bool {
        (self as u16) < Self::ForceFocus as u16
    }
}

impl Creature<'_> {
    /// The form that works: one for lightsabers needs one in the right hand. K2 0x005763e0.
    pub fn active_form(&self) -> Option<Form> {
        self.form.filter(|form| self.wields_lightsaber() || !form.needs_lightsaber())
    }

    pub(crate) fn wields_lightsaber(&self) -> bool {
        self.equipment.get(Slot::RightWeapon).map(|item| item.base).is_some_and(BaseItemId::is_lightsaber)
    }

    /// What its form adds to an attack on `target`. K2 0x006a93a0.
    pub(crate) fn form_attack(&self, target: Option<&Creature>) -> i32 {
        match self.active_form() {
            Some(Form::ShiiCho | Form::Niman) => 1,
            Some(Form::Shien) => 2,
            Some(Form::Makashi) if target.is_some_and(Creature::wields_lightsaber) => 3,
            _ => 0,
        }
    }

    /// What its form adds to its defence. Most forms make a difference between the one it fights itself and all others. K2
    /// 0x006a5110.
    pub(crate) fn form_defence(&self, is_answered: bool) -> i32 {
        match (self.active_form(), is_answered) {
            (Some(Form::ShiiCho), false) => 3,
            (Some(Form::Soresu), true) => 2,
            (Some(Form::Ataru), false) => -2,
            (Some(Form::Ataru), true) => 3,
            (Some(Form::Shien), true) => -5,
            (Some(Form::Niman), _) => 1,
            (Some(Form::Juyo), false) => -4,
            (Some(Form::Juyo), true) => -2,
            _ => 0,
        }
    }

    /// What its form adds to a roll to deflect a bolt, with the row of the form. `None` for forms that add nothing. K2
    /// 0x006e1c60.
    pub(crate) fn form_deflection(&self) -> Option<(PowerId, i32)> {
        let form = self.active_form()?;
        let amount = match form {
            Form::Makashi => -5,
            Form::Soresu => 4,
            Form::Ataru => -4,
            Form::Shien => 2,
            Form::Niman => 1,
            _ => return None,
        };
        Some((PowerId(form as u16), amount))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, dice, item, k2_rules, sheet};
    use crate::{Attack, Certainty, Deflection, Equipment, PartyAid, Sight, Strike};

    #[test]
    fn each_form_is_good_for_something_else() {
        let (rules, sheet) = (k2_rules(), sheet(3, 1));
        let armed = |base| {
            let mut equipment = Equipment::default();
            equipment.put(Slot::RightWeapon, item(1, base, &[]));
            equipment
        };
        let (blade, saber) = (armed(0), armed(8));
        let (blade, saber) = ([&blade, &saber]).map(|equipment| creature(&rules, &sheet, equipment, &[])).into();
        let attack = |is_answered| Attack {
            strike: Strike::MainHand,
            combat_move: None,
            distance: 20.0,
            sight: Sight::Seen,
            certainty: Certainty::None,
            deflection: Deflection::Impossible,
            is_answered,
            aid: PartyAid::default(),
        };
        let deflects = |jedi: &Creature| jedi.roll_deflection(&blade, &mut dice([10])).total();
        // Attacks on a blade and on a lightsaber, defence against its own opponent and against others, and deflection.
        let look = |form, equipped: Creature| {
            let jedi = Creature { form: Some(form), ..equipped };
            let attacks = [blade, saber].map(|target| jedi.attack_bonus_against(&attack(false), Some(&target)).form);
            let defence = [true, false].map(|answered| jedi.defence_against(&blade, &attack(answered)).form);
            (attacks, defence, deflects(&jedi) - deflects(&equipped))
        };
        assert_eq!(look(Form::ShiiCho, saber), ([1, 1], [0, 3], 0));
        assert_eq!(look(Form::Makashi, saber), ([0, 3], [0, 0], -5));
        assert_eq!(look(Form::Soresu, saber), ([0, 0], [2, 0], 4));
        assert_eq!(look(Form::Ataru, saber), ([0, 0], [3, -2], -4));
        assert_eq!(look(Form::Shien, saber), ([2, 2], [-5, 0], 2));
        assert_eq!(look(Form::Niman, saber), ([1, 1], [1, 1], 1));
        assert_eq!(look(Form::Juyo, saber), ([0, 0], [-2, -4], 0));
        assert_eq!(look(Form::Shien, blade), ([0, 0], [0, 0], 0), "all of them need a lightsaber");
    }
}
