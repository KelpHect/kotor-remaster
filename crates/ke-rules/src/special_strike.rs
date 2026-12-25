use crate::{AttackResult, Creature, FeatId, Slot, Strike, Wield};

/// What a feat of K2 does to whom an attack hits. Only the first attack of an action has it.
///
/// The target resists with its fortitude and against no special danger. The original doesn't roll for one that is immune to
/// the effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpecialStrike {
    pub kind: SpecialStrikeKind,
    /// How likely it is, in percent.
    pub chance: i32,
    /// What the target has to reach.
    pub difficulty: i32,
}

/// The feats that do so, each with its own order of rolls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpecialStrikeKind {
    /// Repulsor, Electrical and Gravitonic Strike. This many dice of six come first, which are electrical damage in any
    /// case. After the chance and the save the target moves at half its speed for six seconds.
    Repulsor { dice: u8 },
    /// Echani Strike. The save comes before the chance. Then the target falls, unless the way of attacking has already done
    /// something to it.
    Echani,
    /// Assassin Protocol. After the chance and the save the target loses one of this many parts of its hit points, as
    /// damage by acid.
    Assassin { parts: i32 },
}

impl Creature<'_> {
    /// What its feats do besides, in the order in which it happens. K2 0x006db4a0, 0x006df2a0 and 0x006dea90.
    pub fn special_strikes(&self, strike: Strike, result: AttackResult) -> Vec<SpecialStrike> {
        let mut strikes = Vec::new();
        if !result.is_hit() {
            return strikes;
        }
        if matches!(strike, Strike::Unarmed | Strike::ExtraUnarmed) {
            let difficulty = self.level() + 15;
            let chance = |rank: i32| 5 + 5 * rank;
            let repulsor = self.rank_from(FeatId::REPULSOR_STRIKE_1, 3);
            if repulsor > 0 {
                let kind = SpecialStrikeKind::Repulsor { dice: repulsor as u8 };
                strikes.push(SpecialStrike { kind, chance: chance(repulsor), difficulty });
            }
            let echani = self.rank_from(FeatId::ECHANI_STRIKE_1, 3);
            if echani > 0 {
                strikes.push(SpecialStrike { kind: SpecialStrikeKind::Echani, chance: chance(echani), difficulty });
            }
        }
        let protocol = self.rank_from(FeatId::ASSASSIN_PROTOCOL_1, 3);
        if protocol > 0 && result == AttackResult::Critical && self.aims() {
            let kind = SpecialStrikeKind::Assassin { parts: 5 - protocol };
            strikes.push(SpecialStrike { kind, chance: 20, difficulty: self.level() + 10 });
        }
        strikes
    }

    /// Whether it holds a pistol or a rifle. Heavy weapons don't aim.
    fn aims(&self) -> bool {
        let base = self.equipment.get(Slot::RightWeapon).and_then(|item| self.rules.base_item(item.base));
        base.is_some_and(|base| matches!(base.wield, Some(Wield::Pistol | Wield::Rifle)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, item, k2_rules, sheet};
    use crate::{Equipment, Sheet};

    fn strikes(feats: &[u16], weapon: Option<u16>, strike: Strike, result: AttackResult) -> Vec<SpecialStrike> {
        let sheet = Sheet { feats: feats.iter().copied().map(FeatId).collect(), ..sheet(0, 4) };
        let mut equipment = Equipment::default();
        weapon.map(|base| equipment.put(Slot::RightWeapon, item(1, base, &[])));
        creature(&k2_rules(), &sheet, &equipment, &[]).special_strikes(strike, result)
    }

    #[test]
    fn droids_and_echani_strike_with_bare_hands() {
        let feats = [221, 222, 209, 210, 211];
        let expected = [
            SpecialStrike { kind: SpecialStrikeKind::Repulsor { dice: 2 }, chance: 15, difficulty: 19 },
            SpecialStrike { kind: SpecialStrikeKind::Echani, chance: 20, difficulty: 19 },
        ];
        assert_eq!(strikes(&feats, None, Strike::Unarmed, AttackResult::Hit), expected);
        assert_eq!(strikes(&feats, None, Strike::Unarmed, AttackResult::Miss), []);
        assert_eq!(strikes(&feats, Some(0), Strike::MainHand, AttackResult::Hit), []);
    }

    #[test]
    fn an_assassin_needs_a_critical_shot() {
        let kinds = |feats: &[u16], weapon, result| {
            strikes(feats, Some(weapon), Strike::MainHand, result).iter().map(|it| it.kind).collect::<Vec<_>>()
        };
        let (pistol, sword) = (4, 0);
        assert_eq!(kinds(&[228], pistol, AttackResult::Critical), [SpecialStrikeKind::Assassin { parts: 4 }]);
        assert_eq!(kinds(&[228, 229, 230], pistol, AttackResult::Critical), [SpecialStrikeKind::Assassin { parts: 2 }]);
        assert_eq!(kinds(&[228], pistol, AttackResult::Hit), []);
        assert_eq!(kinds(&[228], sword, AttackResult::Critical), []);
        let strike = strikes(&[228], Some(pistol), Strike::MainHand, AttackResult::Critical)[0];
        assert_eq!((strike.chance, strike.difficulty), (20, 14));
    }
}
