use crate::PowerId;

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
