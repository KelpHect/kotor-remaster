use crate::damage::{Damage, EffectDamage, Protection, Weighting};
use crate::{
    Ability, AttackBonus, Creature, DamageTypes, Danger, Defence, Dice, FeatId, Immunity, Opponent, Property, Rules,
    Save, Sight, Slot, Strike, Wield,
};

/// A way to attack that a feat gives. It changes the attacks of one round.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CombatMove {
    /// What it adds to the attack roll. K1 0x005a4ec0.
    pub attack: i32,
    /// What it adds to the damage, which a critical hit multiplies. K1 0x005a4fb0.
    pub damage: i32,
    /// How many times more numbers than usual threaten a critical hit. K1 0x005a5130.
    pub threat: i32,
    /// Attacks on top of the usual ones. K1 0x004d2a10.
    pub extra_attacks: u8,
    /// What the attacker's own defence loses for three seconds. K1 0x005ba540 and 0x005ba8e0.
    pub defence_penalty: i32,
    /// The ability that makes it hard to resist being stunned by a hit, if it stuns at all. The stun lasts six seconds.
    pub stun: Option<Ability>,
}

impl Rules {
    /// The way of attacking that `feat` gives. `None` for any other feat.
    pub fn combat_move(&self, feat: FeatId) -> Option<CombatMove> {
        let none = CombatMove::default();
        Some(match feat {
            FeatId::POWER_ATTACK | FeatId::POWER_BLAST => CombatMove { attack: -3, damage: 5, ..none },
            FeatId::IMPROVED_POWER_ATTACK | FeatId::IMPROVED_POWER_BLAST => {
                CombatMove { attack: -3, damage: 8, ..none }
            }
            FeatId::MASTER_POWER_ATTACK | FeatId::MASTER_POWER_BLAST => CombatMove { attack: -3, damage: 10, ..none },
            FeatId::FLURRY | FeatId::RAPID_SHOT => {
                CombatMove { attack: -4, extra_attacks: 1, defence_penalty: 4, ..none }
            }
            FeatId::IMPROVED_FLURRY | FeatId::IMPROVED_RAPID_SHOT => {
                CombatMove { attack: -2, extra_attacks: 1, defence_penalty: 2, ..none }
            }
            FeatId::MASTER_FLURRY | FeatId::MASTER_RAPID_SHOT => {
                CombatMove { attack: -1, extra_attacks: 1, defence_penalty: 1, ..none }
            }
            FeatId::CRITICAL_STRIKE => critical(1, Ability::Strength),
            FeatId::IMPROVED_CRITICAL_STRIKE => critical(2, Ability::Strength),
            FeatId::MASTER_CRITICAL_STRIKE => critical(3, Ability::Strength),
            FeatId::SNIPER_SHOT => critical(1, Ability::Intelligence),
            FeatId::IMPROVED_SNIPER_SHOT => critical(2, Ability::Intelligence),
            FeatId::MASTER_SNIPER_SHOT => critical(3, Ability::Intelligence),
            FeatId::FORCE_JUMP => none,
            FeatId::ADVANCED_FORCE_JUMP => CombatMove { attack: 2, damage: 2, ..none },
            FeatId::MASTER_FORCE_JUMP => CombatMove { attack: 4, damage: 4, ..none },
            _ => return None,
        })
    }
}

fn critical(threat: i32, stun: Ability) -> CombatMove {
    CombatMove { threat, defence_penalty: 5, stun: Some(stun), ..CombatMove::default() }
}

/// One attack before any die is rolled.
#[derive(Clone, Copy, Debug)]
pub struct Attack {
    pub strike: Strike,
    pub combat_move: Option<CombatMove>,
    /// How far away the target is, in metres.
    pub distance: f32,
    /// How well the target sees the attacker.
    pub sight: Sight,
    /// What is certain about the attack before the roll.
    pub certainty: Certainty,
    pub deflection: Deflection,
}

/// Whether the target can stop a bolt with a lightsaber. It needs the feats for it in any case.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Deflection {
    /// It has no lightsaber in its hands or looks away.
    #[default]
    Impossible,
    /// It holds one and faces the attacker, so that a roll decides.
    Possible,
    /// An effect makes sure of it.
    Certain {
        /// Whether the bolt goes back to the attacker.
        returned: bool,
    },
}

/// Attacks whose result doesn't depend on the roll.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Certainty {
    #[default]
    None,
    /// Effects make the attacker hit, but not critically.
    Hit,
    /// The target can't defend itself and has few levels. See [`Creature::is_at_mercy`].
    Kill,
}

/// How an attack went, with everything that was rolled for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttackRoll {
    /// 1 to 20.
    pub roll: i32,
    pub bonus: AttackBonus,
    /// What the way of attacking and the situation add.
    pub extra: i32,
    /// The defence it had to reach, if the target has one.
    pub defence: Option<Defence>,
    /// The target's roll to deflect the bolt, if there was one.
    pub deflection: Option<i32>,
    /// The second roll after a threat.
    pub confirmation: Option<i32>,
    pub result: AttackResult,
}

impl AttackRoll {
    /// The roll with everything that is added to it.
    pub fn total(&self) -> i32 {
        self.roll + self.bonus.total() + self.extra
    }
}

/// How an attack ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AttackResult {
    Miss,
    Hit,
    Critical,
    /// The target dies of it, if it can.
    Kill,
    /// The target's lightsaber stops the bolt.
    Deflected,
    /// The target sends the bolt back.
    Returned,
}

impl AttackResult {
    /// Whether the target takes damage.
    pub fn is_hit(self) -> bool {
        matches!(self, Self::Hit | Self::Critical | Self::Kill)
    }
}

/// A saving throw and what came of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveRoll {
    pub save: Save,
    /// 1 to 20. Neither end decides anything by itself.
    pub roll: i32,
    pub bonus: i32,
    pub difficulty: i32,
    pub result: SaveResult,
}

/// What came of a saving throw.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SaveResult {
    Failed,
    Saved,
    /// The throw failed, but the creature is immune to the danger.
    Immune,
}

impl SaveResult {
    /// Whether nothing happens to the creature.
    pub fn is_safe(self) -> bool {
        self != Self::Failed
    }
}

impl Creature<'_> {
    /// What it attacks with, for the main hand or for the other one. `None` when it can't, because the weapon that grows on
    /// it isn't on the left. K1 0x004d3da0.
    pub fn strike(&self, hand: Hand, is_extra: bool) -> Option<Strike> {
        let holds = |slot| self.equipment.get(slot).is_some();
        let armed = holds(Slot::RightWeapon);
        let natural = [Slot::CreatureLeft, Slot::CreatureRight, Slot::CreatureBite].into_iter().any(holds);
        if !armed && !holds(Slot::LeftWeapon) && natural {
            return holds(Slot::CreatureLeft).then_some(Strike::Creature);
        }
        Some(match (hand, armed, is_extra) {
            (Hand::Off, ..) => Strike::OffHand,
            (Hand::Main, true, true) => Strike::ExtraMainHand,
            (Hand::Main, true, false) => Strike::MainHand,
            (Hand::Main, false, true) => Strike::ExtraUnarmed,
            (Hand::Main, false, false) => Strike::Unarmed,
        })
    }

    /// How many attacks the other hand has in a round: one with a second weapon or with a staff. K1 0x004d2a70.
    pub fn off_hand_attacks(&self) -> u8 {
        let base = |slot| self.equipment.get(slot).and_then(|item| self.rules.base_item(item.base));
        let Some(right) = base(Slot::RightWeapon) else { return 0 };
        if right.size > self.size {
            return (right.wield == Some(Wield::TwoHanded)).into();
        }
        base(Slot::LeftWeapon).is_some_and(|left| left.is_weapon && left.wield.is_some()).into()
    }

    /// Whether an attack with bare hands or a blade kills it at once: it can't defend itself, has at most four levels and
    /// isn't in the party. K1 0x005bb890.
    pub fn is_at_mercy(&self, is_in_party: bool) -> bool {
        self.is_helpless && self.sheet.level() <= 4 && !is_in_party
    }

    /// What the situation and the way of attacking add to the roll. K1 0x005a7ea0.
    fn attack_extra(&self, attack: &Attack, target: Option<&Creature>) -> i32 {
        let combat_move = attack.combat_move.map_or(0, |combat_move| combat_move.attack);
        let is_ranged = self.is_shooting();
        let situation = match target {
            // Close targets are easy to shoot, and so is someone with a blaster to hit with a blade.
            Some(_) if is_ranged && attack.distance * attack.distance <= 25.0 => 10,
            Some(target) if !is_ranged && target.is_shooting() => 10,
            _ => 0,
        };
        combat_move + situation
    }

    /// Whether the weapon in its right hand shoots.
    pub fn is_shooting(&self) -> bool {
        self.weapon(Strike::MainHand).is_some_and(|(_, base)| base.is_ranged)
    }

    /// The kinds of damage of an attack: those of the weapon, or bludgeoning for bare hands. K1 0x004ed5e0.
    pub fn attack_types(&self, strike: Strike) -> DamageTypes {
        self.weapon(strike).map_or(DamageTypes::BLUDGEONING, |(_, base)| base.damage)
    }

    /// Rolls one attack on `target`, or on something that isn't a creature. K1 0x005baca0.
    ///
    /// Draws the attack, then the deflection if the target can try one, then the confirmation of a threat.
    pub fn roll_attack(&self, attack: &Attack, target: Option<&Creature>, dice: &mut impl Dice) -> AttackRoll {
        let roll = dice.roll(1, 20);
        let opponent = target.map(Creature::as_opponent);
        let bonus = self.attack_bonus(attack.strike, opponent);
        let extra = self.attack_extra(attack, target);
        let types = self.attack_types(attack.strike);
        let defence = target.map(|target| target.defence_against(self.as_opponent(), types, attack.sight));
        let mut this = AttackRoll {
            roll,
            bonus,
            extra,
            defence,
            deflection: None,
            confirmation: None,
            result: AttackResult::Miss,
        };
        match attack.certainty {
            Certainty::None => {}
            Certainty::Hit => return AttackRoll { result: AttackResult::Hit, ..this },
            Certainty::Kill => return AttackRoll { roll: 20, result: AttackResult::Kill, ..this },
        }
        // Something that isn't a creature has a defence of 0.
        let needed = defence.map_or(0, Defence::total);
        if let Some(target) = target.filter(|target| self.is_shooting() && target.can_deflect()) {
            let returned = match attack.deflection {
                Deflection::Impossible => None,
                Deflection::Certain { returned } => Some(returned),
                Deflection::Possible => {
                    let deflection = dice.roll(1, 20) + target.deflection_bonus();
                    this.deflection = Some(deflection);
                    (deflection >= this.total()).then_some(deflection >= this.total() + 6)
                }
            };
            if let Some(returned) = returned {
                this.result = if returned { AttackResult::Returned } else { AttackResult::Deflected };
                return this;
            }
        }
        if roll == 1 || roll != 20 && this.total() < needed {
            return this;
        }
        this.result = AttackResult::Hit;
        if roll >= self.critical_threat(attack) {
            let confirmation = dice.roll(1, 20);
            this.confirmation = Some(confirmation);
            let confirmed = confirmation + bonus.total() + extra >= needed;
            let immune = target.is_some_and(|target| target.is_immune(Immunity::CriticalHit, Some(self.as_opponent())));
            if confirmed && !immune {
                this.result = AttackResult::Critical;
            }
        }
        this
    }

    /// Whether it has the feats to deflect a bolt and can move. K1 0x005b78e0.
    fn can_deflect(&self) -> bool {
        let feats = [FeatId::JEDI_DEFENSE, FeatId::ADVANCED_JEDI_DEFENSE, FeatId::MASTER_JEDI_DEFENSE];
        !self.is_helpless && feats.into_iter().any(|feat| self.has_feat(feat))
    }

    /// The lowest roll that threatens a critical hit. K1 0x005a5130.
    ///
    /// Without a weapon in the hand, the original looks at gloves and never at the weapon that grows on a creature.
    pub fn critical_threat(&self, attack: &Attack) -> i32 {
        let factor = 1 + attack.combat_move.map_or(0, |combat_move| combat_move.threat);
        let held = match attack.strike {
            Strike::MainHand | Strike::ExtraMainHand | Strike::OffHand => self.weapon(attack.strike),
            _ => None,
        };
        let Some((item, base)) = held.or_else(|| self.weapon(Strike::Unarmed)) else { return 21 - factor };
        let threat = i32::from(base.critical_threat);
        let keen = if item.has(|property| *property == Property::Keen) { threat } else { 0 };
        21 - (threat * factor + keen)
    }

    /// How often a critical hit counts. K1 0x005a52b0.
    pub fn critical_multiplier(&self, strike: Strike) -> i32 {
        let weapon = match strike {
            Strike::OffHand => self.weapon(Strike::MainHand).and_then(|_| self.weapon(Strike::OffHand)),
            _ => self.weapon(Strike::MainHand),
        };
        weapon.map_or(2, |(_, base)| base.critical_multiplier.into())
    }

    /// Rolls the damage of a hit. `target` is what protects the target, and what the target is if it is a creature. K1
    /// 0x005a9050.
    ///
    /// Draws the dice of the weapon with their weighting, then those of a sneak attack, those of a property for critical
    /// hits, and those of the effects.
    pub fn roll_damage(&self, hit: &Hit, target: &mut Protection, dice: &mut impl Dice) -> Damage {
        let mut damage = Damage::default();
        let types = self.attack_types(hit.strike);
        let weapon = self.weapon(hit.strike).filter(|(_, base)| !base.is_worn_on_hands());
        let times = if hit.is_critical { self.critical_multiplier(hit.strike) } else { 1 };

        let own_dice = match weapon {
            // Such a weapon has its dice in a property. Without it, it does nothing by itself.
            Some((item, _)) if hit.strike == Strike::Creature => item.active().find_map(|property| match property {
                Property::CreatureDamage { dice, die } => Some((*dice, *die)),
                _ => None,
            }),
            Some((_, base)) => Some((base.damage_dice, base.damage_die)),
            None => Some((1, self.unarmed_die())),
        };
        let mut physical = own_dice.map_or(0, |(count, die)| {
            let most = i32::from(count) * i32::from(die);
            (0..times)
                .map(|_| {
                    let roll = dice.roll(count, die);
                    hit.weighting.apply(roll, most, dice)
                })
                .sum()
        });
        if weapon.is_some_and(|(item, _)| item.has(|property| *property == Property::NoDamage)) {
            physical = 0;
        }
        if physical > 0 {
            damage.add_kind(types, physical);
        }
        if hit.is_sneak_attack {
            physical += dice.roll(self.sneak_attack_dice(), 6);
        }
        let strength = if self.is_shooting() { 0 } else { self.modifier(Ability::Strength) };
        let specialization = self.weapon(hit.strike).map_or(0, |(_, base)| self.specialization(base));
        let combat_move = hit.combat_move.map_or(0, |combat_move| combat_move.damage);
        physical += times * (strength + specialization + combat_move);
        if hit.is_critical
            && let Some((item, _)) = self.weapon(hit.strike)
        {
            let massive = item.active().find_map(|property| match property {
                Property::MassiveCritical(bonus) => Some(bonus),
                _ => None,
            });
            physical += massive.map_or(0, |bonus| bonus.roll(dice));
        }

        // The dice of effects count as often as the main weapon says, also for the other hand.
        let rolls = if hit.is_critical { self.critical_multiplier(Strike::MainHand) } else { 1 };
        let effects = EffectDamage { effects: self.effects, strike: hit.strike, opponent: hit.opponent, rolls };
        effects.book(&mut damage, target, dice);

        if physical < 1 {
            physical = 1;
            damage.add_kind(types, physical);
        }
        let power = crate::attack_bonus(self.effects, hit.strike, hit.opponent);
        let physical = target.resist(physical, types);
        let physical = target.immune(physical, types);
        damage.add_total(target.reduce(physical, power).max(0));
        damage
    }

    /// Rolls a saving throw. K1 0x005b92b0.
    pub fn roll_save(
        &self,
        save: Save,
        difficulty: i32,
        danger: Option<Danger>,
        opponent: Option<Opponent>,
        dice: &mut impl Dice,
    ) -> SaveRoll {
        let bonus = self.save(save, danger, opponent);
        let roll = dice.roll(1, 20);
        let immunity = match danger {
            Some(Danger::MindAffecting) => Some(Immunity::MindAffecting),
            Some(Danger::Poison) => Some(Immunity::Poison),
            Some(Danger::Disease) => Some(Immunity::Disease),
            Some(Danger::Fear) => Some(Immunity::Fear),
            Some(Danger::Trap) => Some(Immunity::Trap),
            // The original also asks whether a power or an ability is behind it, which it always is.
            Some(Danger::Death) => Some(Immunity::Death),
            _ => None,
        };
        let result = if bonus + roll >= difficulty {
            SaveResult::Saved
        } else if immunity.is_some_and(|immunity| self.is_immune(immunity, opponent)) {
            SaveResult::Immune
        } else {
            SaveResult::Failed
        };
        SaveRoll { save, roll, bonus, difficulty, result }
    }

    /// The protection it has from damage.
    pub fn protection(&self) -> Protection {
        let has = |feat| if self.has_feat(feat) { 2 } else { 0 };
        Protection::new(self.effects, has(FeatId::IMPROVED_TOUGHNESS) + has(FeatId::WOOKIEE_TOUGHNESS))
    }

    /// Whether an attack of this creature is a sneak attack. K1 0x005b8820.
    pub fn is_sneak_attack(&self, target: &Creature, view: &SneakView) -> bool {
        if self.sneak_attack_dice() == 0 {
            return false;
        }
        let is_near = !self.is_shooting() || view.distance <= 10.0;
        if target.is_helpless || !view.is_seen && is_near {
            let opponent = Some(self.as_opponent());
            return !target.is_immune(Immunity::SneakAttack, opponent)
                && !target.is_immune(Immunity::CriticalHit, opponent);
        }
        // From behind, or from the side, the original doesn't ask for immunities.
        is_near && view.facing < 0.707
    }
}

/// Which hand attacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Hand {
    Main,
    Off,
}

/// How attacker and target stand to each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SneakView {
    /// How far apart they are, in metres.
    pub distance: f32,
    /// Whether the target has noticed the attacker.
    pub is_seen: bool,
    /// The cosine of the angle between where the target looks and where the attacker is.
    pub facing: f32,
}

/// A hit, before its damage is rolled.
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub strike: Strike,
    pub is_critical: bool,
    pub is_sneak_attack: bool,
    pub combat_move: Option<CombatMove>,
    pub weighting: Weighting,
    /// The target, if it is a creature.
    pub opponent: Option<Opponent>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{dice, item, rules, sheet};
    use crate::{Change, Effect, EffectKind, Equipment, Item, Pool, Sheet, Source, Versus, WeaponPlace};

    const SWORD: u16 = 0;
    const PISTOL: u16 = 4;

    /// Someone with the weapon `weapon` in the right hand, and that weapon's effects.
    struct Fighter {
        rules: Rules,
        sheet: Sheet,
        equipment: Equipment,
        effects: Vec<Effect>,
    }

    impl Fighter {
        fn new(sheet: Sheet, weapon: Option<Item>) -> Self {
            let rules = rules();
            let mut equipment = Equipment::default();
            let effects = weapon.iter().flat_map(|item| rules.worn_effects(item, Slot::RightWeapon)).collect();
            weapon.map(|weapon| equipment.put(Slot::RightWeapon, weapon));
            Self { rules, sheet, equipment, effects }
        }

        fn as_creature(&self) -> Creature<'_> {
            Creature {
                rules: &self.rules,
                sheet: &self.sheet,
                equipment: &self.equipment,
                effects: &self.effects,
                size: 3,
                is_helpless: false,
                is_blind: false,
            }
        }
    }

    /// Third level, so 3 to attack, with a sword that threatens at 19 and 20 and counts twice, or with a pistol.
    fn fighter(weapon: u16, properties: &[Property]) -> Fighter {
        Fighter::new(sheet(0, 3), Some(item(1, weapon, properties)))
    }

    /// Someone with a defence of 10.
    fn target() -> Fighter {
        Fighter::new(sheet(0, 1), None)
    }

    fn attack() -> Attack {
        Attack {
            strike: Strike::MainHand,
            combat_move: None,
            distance: 20.0,
            sight: Sight::Seen,
            certainty: Certainty::None,
            deflection: Deflection::Impossible,
        }
    }

    fn hit() -> Hit {
        Hit {
            strike: Strike::MainHand,
            is_critical: false,
            is_sneak_attack: false,
            combat_move: None,
            weighting: Weighting::None,
            opponent: Some(target().as_creature().as_opponent()),
        }
    }

    /// The result of an attack with these dice.
    fn result(attacker: &Fighter, target: &Fighter, attack: &Attack, shown: &[u16]) -> AttackResult {
        let mut left = shown.len();
        let mut roll = dice(shown.iter().copied());
        let mut counted = || {
            left -= 1;
            roll()
        };
        let result = attacker.as_creature().roll_attack(attack, Some(&target.as_creature()), &mut counted).result;
        assert_eq!(left, 0, "every die of {shown:?} is rolled");
        result
    }

    #[test]
    fn an_attack_has_to_reach_the_defence() {
        let (attacker, target) = (fighter(SWORD, &[]), target());
        let result = |shown: &[u16]| result(&attacker, &target, &attack(), shown);
        assert_eq!([result(&[6]), result(&[7])], [AttackResult::Miss, AttackResult::Hit]);
        assert_eq!(result(&[1]), AttackResult::Miss);
    }

    #[test]
    fn a_one_misses_and_a_twenty_hits_whatever_the_defence() {
        let strong = fighter(SWORD, &[Property::Attack { amount: 6, versus: Versus::default() }]);
        assert_eq!(result(&strong, &target(), &attack(), &[1]), AttackResult::Miss, "even with 10");
        let mut nimble = target();
        nimble.sheet.natural_defence = 40;
        let attacker = fighter(SWORD, &[]);
        assert_eq!(result(&attacker, &nimble, &attack(), &[19]), AttackResult::Miss);
        assert_eq!(result(&attacker, &nimble, &attack(), &[20, 19]), AttackResult::Hit, "but not critically");
    }

    #[test]
    fn a_threat_is_confirmed_by_a_second_roll() {
        let (attacker, mut target) = (fighter(SWORD, &[]), target());
        assert_eq!(result(&attacker, &target, &attack(), &[18]), AttackResult::Hit, "no threat, no second roll");
        assert_eq!(result(&attacker, &target, &attack(), &[19, 7]), AttackResult::Critical);
        assert_eq!(result(&attacker, &target, &attack(), &[19, 6]), AttackResult::Hit);
        let kind = EffectKind::Immunity { to: Immunity::CriticalHit, versus: Versus::default() };
        target.effects.push(Effect { kind, source: Source::default() });
        assert_eq!(result(&attacker, &target, &attack(), &[20, 20]), AttackResult::Hit);
    }

    #[test]
    fn keen_weapons_and_critical_strikes_threaten_more_often() {
        let threat = |properties: &[Property], feat: Option<FeatId>| {
            let attacker = fighter(SWORD, properties);
            let combat_move = feat.and_then(|feat| attacker.rules.combat_move(feat));
            attacker.as_creature().critical_threat(&Attack { combat_move, ..attack() })
        };
        assert_eq!([threat(&[], None), threat(&[Property::Keen], None)], [19, 17]);
        assert_eq!(threat(&[], Some(FeatId::CRITICAL_STRIKE)), 17);
        assert_eq!(threat(&[], Some(FeatId::MASTER_CRITICAL_STRIKE)), 13);
        assert_eq!(threat(&[Property::Keen], Some(FeatId::CRITICAL_STRIKE)), 15, "keen counts once");
        let unarmed = Attack { strike: Strike::Unarmed, ..attack() };
        assert_eq!(target().as_creature().critical_threat(&unarmed), 20);
    }

    #[test]
    fn a_way_of_attacking_changes_the_roll() {
        let attacker = fighter(SWORD, &[]);
        let bonus = |feat| {
            let combat_move = attacker.rules.combat_move(feat);
            let attack = Attack { combat_move, ..attack() };
            attacker.as_creature().roll_attack(&attack, Some(&target().as_creature()), &mut dice([10])).total() - 10
        };
        assert_eq!([bonus(FeatId::POWER_ATTACK), bonus(FeatId::MASTER_POWER_ATTACK)], [0, 0]);
        assert_eq!([bonus(FeatId::FLURRY), bonus(FeatId::MASTER_FLURRY)], [-1, 2]);
        assert_eq!([bonus(FeatId::FORCE_JUMP), bonus(FeatId::MASTER_FORCE_JUMP)], [3, 7]);
        assert_eq!(attacker.rules.combat_move(FeatId::TOUGHNESS), None);
    }

    #[test]
    fn it_is_easy_to_shoot_at_five_metres_and_to_strike_someone_who_shoots() {
        let extra = |attacker: &Fighter, target: &Fighter, distance| {
            let attack = Attack { distance, ..attack() };
            attacker.as_creature().roll_attack(&attack, Some(&target.as_creature()), &mut dice([2])).extra
        };
        let (blade, blaster) = (fighter(SWORD, &[]), fighter(PISTOL, &[]));
        assert_eq!([extra(&blaster, &blade, 5.0), extra(&blaster, &blade, 5.1)], [10, 0]);
        assert_eq!([extra(&blade, &blaster, 1.0), extra(&blade, &blade, 1.0)], [10, 0]);
    }

    #[test]
    fn a_jedi_can_send_a_bolt_back() {
        // Third level: 2 to attack, which also counts for deflecting, and a defence of 14.
        let mut jedi = Fighter::new(sheet(3, 3), None);
        jedi.sheet.feats = vec![FeatId::JEDI_DEFENSE];
        let shot = Attack { deflection: Deflection::Possible, ..attack() };
        let blaster = fighter(PISTOL, &[]);
        assert_eq!(result(&blaster, &jedi, &shot, &[10, 11]), AttackResult::Deflected, "13 against 13");
        assert_eq!(result(&blaster, &jedi, &shot, &[10, 17]), AttackResult::Returned, "6 more send it back");
        assert_eq!(result(&blaster, &jedi, &shot, &[10, 10]), AttackResult::Miss, "13 doesn't reach 14 either");
        assert_eq!(result(&blaster, &jedi, &attack(), &[10]), AttackResult::Miss, "looks away");
        assert_eq!(result(&fighter(SWORD, &[]), &jedi, &shot, &[11]), AttackResult::Hit, "a blade is no bolt");
        jedi.sheet.feats = vec![FeatId::JEDI_DEFENSE, FeatId::ADVANCED_JEDI_DEFENSE];
        assert_eq!(result(&blaster, &jedi, &shot, &[10, 8]), AttackResult::Deflected, "3 more with the next feat");
        jedi.sheet.feats.clear();
        assert_eq!(result(&blaster, &jedi, &shot, &[11]), AttackResult::Hit, "it takes the feat");
        jedi.sheet.feats = vec![FeatId::JEDI_DEFENSE];
        let sure = Attack { deflection: Deflection::Certain { returned: true }, ..attack() };
        assert_eq!(result(&blaster, &jedi, &sure, &[20]), AttackResult::Returned);
    }

    #[test]
    fn some_attacks_are_decided_before_the_roll() {
        let attacker = fighter(SWORD, &[]);
        let sure = |certainty| result(&attacker, &target(), &Attack { certainty, ..attack() }, &[1]);
        assert_eq!([sure(Certainty::Hit), sure(Certainty::Kill)], [AttackResult::Hit, AttackResult::Kill]);
        let victim = Fighter::new(sheet(0, 4), None);
        let helpless = Creature { is_helpless: true, ..victim.as_creature() };
        assert!(helpless.is_at_mercy(false) && !helpless.is_at_mercy(true) && !victim.as_creature().is_at_mercy(false));
    }

    /// The total damage of a hit with these dice.
    fn total(attacker: &Fighter, hit: &Hit, shown: &[u16]) -> i32 {
        let mut left = shown.len();
        let mut roll = dice(shown.iter().copied());
        let mut counted = || {
            left -= 1;
            roll()
        };
        let total = attacker.as_creature().roll_damage(hit, &mut Protection::default(), &mut counted).total;
        assert_eq!(left, 0, "every die of {shown:?} is rolled");
        total
    }

    #[test]
    fn a_critical_hit_rolls_the_dice_again_and_multiplies_the_rest() {
        let mut attacker = fighter(SWORD, &[]);
        attacker.sheet.abilities[Ability::Strength] = 14;
        attacker.sheet.feats = vec![FeatId(3)];
        assert_eq!(total(&attacker, &hit(), &[5]), 9, "5, 2 for strength and 2 for the feat");
        let critical = Hit { is_critical: true, ..hit() };
        assert_eq!(total(&attacker, &critical, &[5, 6]), 19);
        let combat_move = attacker.rules.combat_move(FeatId::POWER_ATTACK);
        assert_eq!(total(&attacker, &Hit { combat_move, ..critical }, &[5, 6]), 29);
        let mut shooter = fighter(PISTOL, &[]);
        shooter.sheet.abilities[Ability::Strength] = 18;
        assert_eq!(total(&shooter, &hit(), &[5]), 5, "strength doesn't help a shot");
    }

    #[test]
    fn the_target_is_protected_by_its_feats_and_effects() {
        let mut wookiee = target();
        wookiee.sheet.feats = vec![FeatId::WOOKIEE_TOUGHNESS, FeatId::IMPROVED_TOUGHNESS];
        let left = |attacker: &Fighter, target: &Fighter, rolled| {
            let mut protection = target.as_creature().protection();
            attacker.as_creature().roll_damage(&hit(), &mut protection, &mut dice([rolled])).total
        };
        assert_eq!(left(&fighter(SWORD, &[]), &wookiee, 8), 4, "2 for each of the feats");
        let mut shielded = target();
        let kind = EffectKind::DamageReduction { amount: 5, power: 2, left: None };
        shielded.effects.push(Effect { kind, source: Source::default() });
        let bonus = |amount| fighter(SWORD, &[Property::Attack { amount, versus: Versus::default() }]);
        assert_eq!([left(&bonus(1), &shielded, 8), left(&bonus(2), &shielded, 8)], [3, 8]);
    }

    #[test]
    fn a_sneak_attack_is_not_multiplied() {
        let mut attacker = fighter(SWORD, &[]);
        attacker.sheet.feats = vec![FeatId(61)];
        let critical = Hit { is_critical: true, is_sneak_attack: true, ..hit() };
        assert_eq!(total(&attacker, &critical, &[1, 1, 4, 5]), 11);
    }

    #[test]
    fn massive_criticals_only_add_to_critical_hits() {
        let bonus = rules().damage_bonus(7);
        let attacker = fighter(SWORD, &[Property::MassiveCritical(bonus)]);
        assert_eq!(total(&attacker, &hit(), &[3]), 3);
        assert_eq!(total(&attacker, &Hit { is_critical: true, ..hit() }, &[1, 1, 6, 5]), 13);
    }

    #[test]
    fn extra_damage_of_the_weapon_is_rolled_last_and_only_dice_count_twice() {
        let rules = rules();
        let extra = |row| Property::Damage {
            bonus: rules.damage_bonus(row),
            types: DamageTypes::FIRE,
            versus: Versus::default(),
        };
        let critical = Hit { is_critical: true, ..hit() };
        let points = fighter(SWORD, &[extra(3)]);
        assert_eq!([total(&points, &hit(), &[4]), total(&points, &critical, &[4, 4])], [7, 11]);
        let dice = fighter(SWORD, &[extra(6)]);
        assert_eq!([total(&dice, &hit(), &[4, 2]), total(&dice, &critical, &[4, 4, 2, 3])], [6, 13]);
    }

    #[test]
    fn effects_for_all_weapons_are_rolled_and_forgotten() {
        let mut attacker = fighter(SWORD, &[]);
        let bonus = attacker.rules.damage_bonus(6);
        let kind = EffectKind::Damage {
            change: Change::Increase,
            bonus,
            types: DamageTypes::FIRE,
            weapon: None,
            versus: Versus::default(),
        };
        attacker.effects.push(Effect { kind, source: Source { item: None, spell: Some(5) } });
        assert_eq!(total(&attacker, &hit(), &[4, 3]), 4);
        assert_eq!(attacker.as_creature().damage_range(Strike::MainHand), (5, 12), "the screens do show them");
    }

    #[test]
    fn a_damage_penalty_only_takes_from_bonuses() {
        let rules = rules();
        let penalty = Property::DamagePenalty { bonus: rules.damage_bonus(2) };
        let bonus =
            Property::Damage { bonus: rules.damage_bonus(5), types: DamageTypes::SLASHING, versus: Versus::default() };
        assert_eq!(total(&fighter(SWORD, &[penalty]), &hit(), &[4]), 4);
        assert_eq!(total(&fighter(SWORD, &[bonus, penalty]), &hit(), &[4]), 7);
        let points = |row| rules.damage_bonus(row);
        let types = DamageTypes::SLASHING;
        let last = Property::Damage { bonus: points(1), types, versus: Versus::default() };
        let worse = Property::DamagePenalty { bonus: points(3) };
        // The last bonus has the rank 1, which is enough for the first penalty and not for the worse one.
        assert_eq!(total(&fighter(SWORD, &[bonus, last, penalty, worse]), &hit(), &[4]), 8);
    }

    #[test]
    fn extra_damage_meets_the_protection_against_its_own_kind() {
        let rules = rules();
        let against = |race| Property::Damage {
            bonus: rules.damage_bonus(5),
            types: DamageTypes::FIRE,
            versus: Versus { race, alignment: None },
        };
        let shield = |amount| {
            let kind = EffectKind::DamageResistance {
                types: DamageTypes::FIRE,
                amount,
                left: None,
                weak_to: DamageTypes::NONE,
            };
            Protection::new(&[Effect { kind, source: Source::default() }], 0)
        };
        let roll = |race, mut target: Protection| {
            let attacker = fighter(SWORD, &[against(race)]);
            let damage = attacker.as_creature().roll_damage(&hit(), &mut target, &mut dice([4]));
            (damage.total, damage.of_kind(8), damage.of_kind(2))
        };
        assert_eq!(roll(None, Protection::default()), (9, 5, 4));
        assert_eq!(roll(None, shield(3)), (6, 2, 4));
        assert_eq!(roll(Some(crate::Race::Droid), Protection::default()), (4, 0, 4), "the target is no droid");
    }

    #[test]
    fn a_hit_does_at_least_one_point() {
        let mut attacker = fighter(SWORD, &[]);
        attacker.sheet.abilities[Ability::Strength] = 3;
        assert_eq!(total(&attacker, &hit(), &[1]), 1);
        assert_eq!(total(&fighter(SWORD, &[Property::NoDamage]), &hit(), &[8]), 1, "its dice are still rolled");
    }

    #[test]
    fn a_natural_weapon_has_its_dice_in_a_property() {
        let claws = |properties: &[Property]| {
            let mut beast = Fighter::new(sheet(0, 1), None);
            beast.equipment.put(Slot::CreatureLeft, item(1, SWORD, properties));
            beast
        };
        let beast = claws(&[Property::CreatureDamage { dice: 2, die: 6 }]);
        assert_eq!(beast.as_creature().strike(Hand::Main, false), Some(Strike::Creature));
        let bite = Hit { strike: Strike::Creature, ..hit() };
        assert_eq!(total(&beast, &bite, &[3, 4]), 7);
        assert_eq!(total(&claws(&[]), &bite, &[]), 1);
    }

    #[test]
    fn what_is_in_the_hands_decides_what_strikes() {
        let mut fighter = fighter(SWORD, &[]);
        let strikes = |fighter: &Fighter| {
            let creature = fighter.as_creature();
            [(Hand::Main, false), (Hand::Main, true), (Hand::Off, false)]
                .map(|(hand, extra)| creature.strike(hand, extra))
        };
        let expected = [Strike::MainHand, Strike::ExtraMainHand, Strike::OffHand].map(Some);
        assert_eq!((strikes(&fighter), fighter.as_creature().off_hand_attacks()), (expected, 0));
        fighter.equipment.put(Slot::LeftWeapon, item(2, SWORD, &[]));
        assert_eq!(fighter.as_creature().off_hand_attacks(), 1);
        fighter.equipment.take(Slot::RightWeapon);
        fighter.equipment.take(Slot::LeftWeapon);
        assert_eq!(strikes(&fighter)[..2], [Some(Strike::Unarmed), Some(Strike::ExtraUnarmed)]);
        fighter.equipment.put(Slot::CreatureBite, item(3, SWORD, &[]));
        assert_eq!(strikes(&fighter), [None; 3], "only the left claw attacks");
        fighter.equipment.put(Slot::RightWeapon, item(4, 5, &[]));
        assert_eq!(fighter.as_creature().off_hand_attacks(), 1, "a staff has two ends");
    }

    #[test]
    fn a_failed_save_can_still_find_the_creature_immune() {
        let mut creature = target();
        let roll = |creature: &Fighter, danger, shown| {
            creature.as_creature().roll_save(Save::Will, 12, danger, None, &mut dice([shown])).result
        };
        assert_eq!(roll(&creature, Some(Danger::Fear), 12), SaveResult::Saved);
        assert_eq!(roll(&creature, Some(Danger::Fear), 11), SaveResult::Failed);
        let kind = EffectKind::Immunity { to: Immunity::Fear, versus: Versus::default() };
        creature.effects.push(Effect { kind, source: Source::default() });
        assert_eq!(roll(&creature, Some(Danger::Fear), 11), SaveResult::Immune);
        assert_eq!(roll(&creature, Some(Danger::Poison), 11), SaveResult::Failed);
        assert_eq!(roll(&creature, None, 1), SaveResult::Failed);
    }

    #[test]
    fn sneak_attacks_come_from_behind_or_unseen() {
        let mut rogue = fighter(SWORD, &[]);
        rogue.sheet.feats = vec![FeatId(60)];
        let mut victim = target();
        let front = SneakView { distance: 1.0, is_seen: true, facing: 1.0 };
        let sneaks =
            |rogue: &Fighter, victim: &Fighter, view| rogue.as_creature().is_sneak_attack(&victim.as_creature(), &view);
        let behind = SneakView { facing: -1.0, ..front };
        let unseen = SneakView { is_seen: false, ..front };
        assert_eq!([front, behind, unseen].map(|view| sneaks(&rogue, &victim, view)), [false, true, true]);
        let far = SneakView { distance: 11.0, ..behind };
        assert!(!sneaks(&fighter(PISTOL, &[]), &victim, behind), "it takes the feat");
        let mut sniper = fighter(PISTOL, &[]);
        sniper.sheet.feats = vec![FeatId(60)];
        assert_eq!([sneaks(&sniper, &victim, far), sneaks(&sniper, &victim, behind)], [false, true]);
        let helpless = Creature { is_helpless: true, ..victim.as_creature() };
        assert!(sniper.as_creature().is_sneak_attack(&helpless, &SneakView { distance: 11.0, ..front }));
        let kind = EffectKind::Immunity { to: Immunity::SneakAttack, versus: Versus::default() };
        victim.effects.push(Effect { kind, source: Source::default() });
        assert_eq!(
            [behind, unseen].map(|view| sneaks(&rogue, &victim, view)),
            [true, false],
            "immune to the unseen only"
        );
    }

    #[test]
    fn a_weapon_bonus_is_for_its_own_hand() {
        let mut fighter = fighter(SWORD, &[Property::Attack { amount: 3, versus: Versus::default() }]);
        fighter.equipment.put(Slot::LeftWeapon, item(2, SWORD, &[]));
        let effects = |strike| fighter.as_creature().attack_bonus(strike, None).effects;
        assert_eq!([effects(Strike::MainHand), effects(Strike::OffHand)], [3, 0]);
        let regeneration = EffectKind::Regeneration { pool: Pool::HitPoints, amount: 1, interval: 6000 };
        assert!(!regeneration.is_refused(true, |_| true));
        assert!(Strike::MainHand.uses(WeaponPlace::MainHand));
    }
}
