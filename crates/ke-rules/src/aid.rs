use crate::{AlignmentGroup, Creature, PowerId};
use ke_reflect::Reflect;

/// What the members of a party do for each other in an attack. Only K2 has it. K2 0x006a93a0.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct PartyAid {
    /// Whether somebody else in the party has the same target. It helps those with the feats for it.
    pub shares_target: bool,
    /// The player's charisma modifier, when a companion attacks.
    pub charisma: i32,
    /// The largest [`Creature::inspiration`] among the companions of the attacker and himself.
    pub inspiration: i32,
    /// The largest [`Creature::dread`] among the companions of the target and himself.
    pub dread: i32,
}

impl Creature<'_> {
    /// What it adds to the attacks of its whole party when it is a companion. The player adds it only to his own attacks.
    pub fn inspiration(&self) -> i32 {
        self.presence(AlignmentGroup::Light, [PowerId::INSPIRE_FOLLOWERS_3, PowerId::INSPIRE_FOLLOWERS_6])
    }

    /// What it takes from all attacks on its party when it is a companion. The player takes it only from attacks on himself.
    pub fn dread(&self) -> i32 {
        self.presence(AlignmentGroup::Dark, [PowerId::CRUSH_OPPOSITION_3, PowerId::CRUSH_OPPOSITION_6])
    }

    /// The last of these powers that it knows, from 1, as long as it is on this side. The ranks between them do nothing here.
    fn presence(&self, side: AlignmentGroup, powers: [PowerId; 2]) -> i32 {
        let known = powers.iter().rposition(|power| self.sheet.knows(*power));
        known.filter(|_| self.sheet.alignment.group() == side).map_or(0, |rank| rank as i32 + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, k2_rules, sheet};
    use crate::{Alignment, Equipment};

    #[test]
    fn only_a_true_believer_leads() {
        let (rules, equipment) = (k2_rules(), Equipment::default());
        let presence = |alignment, powers: &[u16]| {
            let mut jedi = sheet(3, 1);
            jedi.alignment = Alignment::new(alignment);
            jedi.classes[0].powers = powers.iter().copied().map(PowerId).collect();
            let jedi = creature(&rules, &jedi, &equipment, &[]);
            (jedi.inspiration(), jedi.dread())
        };
        let (inspiring, dreadful) = ([167, 168, 169, 170, 171, 172], [144, 145, 146, 147, 148, 149]);
        assert_eq!([2, 3, 5, 6].map(|count| presence(60, &inspiring[..count])), [(0, 0), (1, 0), (1, 0), (2, 0)]);
        assert_eq!([2, 3, 5, 6].map(|count| presence(40, &dreadful[..count])), [(0, 0), (0, 1), (0, 1), (0, 2)]);
        assert_eq!([presence(59, &inspiring), presence(41, &dreadful)], [(0, 0); 2]);
        assert_eq!([presence(20, &inspiring), presence(80, &dreadful)], [(0, 0); 2], "nor on the wrong side");
    }
}
