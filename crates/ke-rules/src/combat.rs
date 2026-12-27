use crate::damage::{Cut, Damage, EffectDamage, Protection, Weighting};
use crate::{
    Ability, AttackBonus, Change, ClassId, Creature, DamageTypes, Danger, Defence, Dice, EffectKind, FeatId, Form,
    Immunity, Opponent, PartyAid, PowerId, Property, Rules, Save, Sight, Slot, Strike, Wield,
};
use ke_reflect::Reflect;

/// A way to attack that a feat gives. It changes the attacks of one round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CombatMove {
    /// What it adds to the attack roll. K1 0x005a4ec0, K2 0x006acec0.
    pub attack: i32,
    /// What it adds to the damage, which a critical hit multiplies. K1 0x005a4fb0, K2 0x006ad1a0.
    pub damage: i32,
    /// How many times more numbers than usual threaten a critical hit. K1 0x005a5130.
    pub threat: i32,
    /// Attacks on top of the usual ones. K1 0x004d2a10.
    pub extra_attacks: u8,
    /// What the attacker's own defence loses for three seconds. K1 0x005ba540 and 0x005ba8e0.
    pub defence_penalty: i32,
    /// The ability that makes it hard to resist being stunned by a hit, if it stuns at all. The stun lasts six seconds.
    pub stun: Option<Ability>,
    /// K2: what an upgrade of the weapon for this way of attacking adds to the attack roll.
    pub upgrade: i32,
    /// K2: how many times more a critical hit counts. K2 0x006afcd0.
    pub multiplier: i32,
    /// K2: the ability that makes it hard to stay on one's feet after a critical hit. The target has to reach the
    /// attacker's level and twice the modifier with its fortitude. K2 0x006db4a0 and 0x006df2a0.
    pub knockdown: Option<Ability>,
    /// K2: whether it uses energy shields up faster. K2 0x00541fd0.
    pub breaks_shields: bool,
    /// K2: whether a hit takes all energy shields away. K2 0x006df2a0.
    pub drops_shields: bool,
}

impl CombatMove {
    /// An ordinary attack.
    pub const NONE: Self = Self {
        attack: 0,
        damage: 0,
        threat: 0,
        extra_attacks: 0,
        defence_penalty: 0,
        stun: None,
        upgrade: 0,
        multiplier: 0,
        knockdown: None,
        breaks_shields: false,
        drops_shields: false,
    };
}

impl Rules {
    /// The way of attacking that `feat` gives. `None` for any other feat.
    pub fn combat_move(&self, feat: FeatId) -> Option<CombatMove> {
        self.profile.moves.iter().find(|(known, _)| *known == feat).map(|(_, combat_move)| *combat_move)
    }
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
    /// K2: whether the target attacks the attacker itself, which matters to its form.
    pub is_answered: bool,
    pub aid: PartyAid,
}

/// Whether the target gets to deflect a bolt. See also [`Creature::can_deflect`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Deflection {
    /// It looks away.
    #[default]
    Impossible,
    /// It faces the attacker, so that a roll decides if it can deflect bolts at all.
    Possible,
    /// An effect makes sure of it.
    Certain {
        /// Whether the bolt goes back to the attacker.
        returned: bool,
    },
}

/// The two ways in which somebody tries to touch somebody else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Touch {
    /// From near by.
    Melee,
    /// From afar.
    Ranged,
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
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct AttackRoll {
    /// 1 to 20.
    pub roll: i32,
    pub bonus: AttackBonus,
    /// The defence it had to reach, if the target has one.
    pub defence: Option<Defence>,
    /// The target's roll to deflect the bolt, if there was one.
    pub deflection: Option<DeflectionRoll>,
    /// The lowest roll that threatens a critical hit.
    pub threat: i32,
    /// The second roll after a threat.
    pub confirmation: Option<i32>,
    pub result: AttackResult,
}

impl AttackRoll {
    /// The roll with everything that is added to it.
    pub fn total(&self) -> i32 {
        self.roll + self.bonus.total()
    }
}

/// A target's roll to deflect a bolt, with every part it is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct DeflectionRoll {
    /// 1 to 20.
    pub roll: i32,
    pub base_attack: i32,
    pub effects: i32,
    /// What feats add, in the order in which the combat log names them: the best one for deflecting bolts, and in K2 Deflect
    /// and the shooter's Precise Shot, which takes away.
    pub feats: [Option<(FeatId, i32)>; 3],
    /// K2: what the power Force Redirection adds, and what the form does.
    pub powers: [Option<(PowerId, i32)>; 2],
}

impl DeflectionRoll {
    /// The roll with everything that is added to it. It has to reach the total of the attack.
    pub fn total(&self) -> i32 {
        let feats = self.feats.iter().flatten().map(|(_, amount)| amount);
        let powers = self.powers.iter().flatten().map(|(_, amount)| amount);
        self.roll + self.base_attack + self.effects + feats.chain(powers).sum::<i32>()
    }
}

/// How an attack ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Reflect)]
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

/// The damage of a hit, with the parts that the combat log names. K1 0x005b8050, K2 0x006dcbe0.
///
/// A critical hit has multiplied `strength`, `specialization` and `bonus`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct DamageRoll {
    pub damage: Damage,
    /// How often a critical hit counts. 0 for any other hit.
    pub multiplier: i32,
    pub strength: i32,
    pub specialization: i32,
    /// From the way of attacking and from properties for critical hits. In K2 also from feats, the form and fury.
    pub bonus: i32,
    /// K2: from effects for all weapons, such as those that scripts make. K1 rolls them for nothing.
    pub effects: i32,
    pub sneak_attack: i32,
    /// What the target's feat Improved Toughness takes from the damage of the weapon itself.
    pub improved_toughness: i32,
    /// What the target's best feat of a Wookiee takes after that.
    pub wookiee_toughness: i32,
}

/// A saving throw and what came of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SaveRoll {
    pub save: Save,
    /// 1 to 20. Neither end decides anything by itself.
    pub roll: i32,
    /// Everything that is added to it.
    pub bonus: i32,
    /// What of that belongs to the creature itself and doesn't come from effects.
    pub base: i32,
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
    /// What it attacks with, for the main hand or for the other one. K1 0x004d3da0.
    pub fn strike(&self, hand: Hand, is_extra: bool) -> Strike {
        let holds = |slot| self.equipment.get(slot).is_some();
        let armed = holds(Slot::RightWeapon);
        let natural = [Slot::CreatureLeft, Slot::CreatureRight, Slot::CreatureBite].into_iter().any(holds);
        if !armed && !holds(Slot::LeftWeapon) && natural {
            // A weapon that grows elsewhere is never used, as if its owner had bare hands.
            return if holds(Slot::CreatureLeft) { Strike::Creature } else { Strike::Unarmed };
        }
        match (hand, armed, is_extra) {
            (Hand::Off, ..) => Strike::OffHand,
            (Hand::Main, true, true) => Strike::ExtraMainHand,
            (Hand::Main, true, false) => Strike::MainHand,
            (Hand::Main, false, true) => Strike::ExtraUnarmed,
            (Hand::Main, false, false) => Strike::Unarmed,
        }
    }

    /// How many attacks the main hand has in a round. K1 0x004d2a10, K2 0x005905f0.
    pub fn main_hand_attacks(&self, combat_move: Option<&CombatMove>) -> u8 {
        let of_effects = self.effects.iter().map(|effect| match effect.kind {
            EffectKind::ExtraAttacks(attacks) => attacks,
            _ => 0,
        });
        let of_effects = of_effects.sum::<i32>().min(self.rules.profile.most_extra_attacks);
        let of_move = combat_move.map_or(0, |combat_move| combat_move.extra_attacks);
        let of_form = u8::from(self.active_form() == Some(Form::Juyo));
        1 + of_effects as u8 + of_move + of_form
    }

    /// How many attacks the other hand has in a round: one with a second weapon or with a staff. K1 0x004d2a70, K2
    /// 0x00590700.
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
        self.is_helpless && self.level() <= 4 && !is_in_party
    }

    /// What it adds to the roll of an attack on `target`. K1 0x005a7ea0, K2 0x006a93a0.
    pub fn attack_bonus_against(&self, attack: &Attack, target: Option<&Creature>) -> AttackBonus {
        let is_near = attack.distance * attack.distance <= 25.0;
        let profile = self.rules.profile;
        let close_combat = |of: &Creature| of.count_feats([FeatId::CLOSE_COMBAT, FeatId::IMPROVED_CLOSE_COMBAT]);
        let distance = match target {
            // Close targets are easy to shoot, and so is someone with a blaster to hit with a blade.
            Some(_) if self.is_shooting() && is_near => profile.close_shot + close_combat(self),
            Some(target) if !self.is_shooting() && target.is_shooting() => {
                profile.blow_at_shooter - 2 * close_combat(target)
            }
            _ => 0,
        };
        let dual_strike = [0, 1, 2].map(|rank| FeatId(FeatId::DUAL_STRIKE_1.0 + rank));
        AttackBonus {
            combat_move: attack.combat_move.map_or(0, |combat_move| self.move_bonus(&combat_move, attack.strike)),
            distance,
            form: self.form_attack(target),
            shared_target: if attack.aid.shares_target { 2 * self.count_feats(dual_strike) } else { 0 },
            charisma: attack.aid.charisma,
            inspiration: attack.aid.inspiration,
            dread: attack.aid.dread,
            ..self.attack_bonus(attack.strike, target.map(Creature::as_opponent))
        }
    }

    /// How many of these feats it has.
    fn count_feats<const N: usize>(&self, feats: [FeatId; N]) -> i32 {
        feats.into_iter().filter(|feat| self.has_feat(*feat)).count() as i32
    }

    /// What a way of attacking adds to the roll, with the upgrade of the weapon for it.
    fn move_bonus(&self, combat_move: &CombatMove, strike: Strike) -> i32 {
        let upgrade = if combat_move.stun.is_some() { Property::SniperUpgrade } else { Property::RapidShotUpgrade };
        let has_upgrade = self.weapon(strike).is_some_and(|(item, _)| item.has(|property| *property == upgrade));
        combat_move.attack + if has_upgrade { combat_move.upgrade } else { 0 }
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
        let bonus = self.attack_bonus_against(attack, target);
        let defence = target.map(|target| target.defence_against(self, attack));
        let threat = self.critical_threat(attack);
        let mut this = AttackRoll {
            roll,
            bonus,
            defence,
            deflection: None,
            threat,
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
        if let Some(target) = target.filter(|target| target.can_deflect(self, attack.strike)) {
            let returned = match attack.deflection {
                Deflection::Impossible => None,
                Deflection::Certain { returned } => Some(returned),
                Deflection::Possible => {
                    let deflection = target.roll_deflection(self, dice);
                    this.deflection = Some(deflection);
                    let lead = deflection.total() - this.total();
                    (lead >= 0).then(|| lead >= 6 && target.can_return(self, attack.strike))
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
        if roll >= threat {
            let form = if self.active_form() == Some(Form::Juyo) { 4 } else { 0 };
            let confirmation = dice.roll(1, 20) + form;
            this.confirmation = Some(confirmation);
            let confirmed = confirmation + bonus.total() >= needed;
            let immune = target.is_some_and(|target| target.is_immune(Immunity::CriticalHit, Some(self.as_opponent())));
            if confirmed && !immune {
                this.result = AttackResult::Critical;
            }
        }
        this
    }

    /// Rolls whether it can touch `target`, with a hand or a weapon or from afar: what the target wears or has grown doesn't
    /// help it. A 20 hits, and a second roll as good as the first has to be makes it a critical hit. Whoever holds a weapon
    /// of the other kind has nothing but his luck. K1 0x00548ca0, K2 0x006710d0.
    pub fn roll_touch(
        &self,
        target: &Creature,
        reach: Touch,
        deflection: Deflection,
        dice: &mut impl Dice,
    ) -> AttackResult {
        let strike = self.strike(Hand::Main, false);
        let is_armed = self.equipment.get(Slot::RightWeapon).is_some();
        let fits = !is_armed || self.is_shooting() == (reach == Touch::Ranged);
        let bonus = if fits { self.attack_bonus(strike, None).total() } else { 0 };
        let attack = Attack {
            strike,
            combat_move: None,
            distance: 0.0,
            sight: Sight::Seen,
            certainty: Certainty::None,
            deflection,
            is_answered: false,
            aid: PartyAid::default(),
        };
        let defence = Defence { natural: 0, armor: 0, shield: 0, ..target.defence_against(self, &attack) }.total();
        let roll = dice.roll(1, 20);
        let is_stopped = target.can_deflect(self, strike)
            && match deflection {
                Deflection::Impossible => false,
                Deflection::Certain { .. } => true,
                Deflection::Possible => target.roll_deflection(self, dice).total() >= roll + bonus,
            };
        match roll {
            _ if is_stopped => AttackResult::Miss,
            20 if dice.roll(1, 20) + bonus >= defence => AttackResult::Critical,
            20 => AttackResult::Hit,
            2.. if roll + bonus >= defence => AttackResult::Hit,
            _ => AttackResult::Miss,
        }
    }

    /// Whether it can stop a bolt of `shooter`, if it faces him. K1 0x005b78e0, K2 0x006e24b0.
    pub fn can_deflect(&self, shooter: &Creature, strike: Strike) -> bool {
        shooter.is_shooting()
            && !self.is_helpless
            && (self.parries(shooter, strike)
                || self.sheet.knows(PowerId::FORCE_REPULSION)
                || self.sheet.knows(PowerId::FORCE_REDIRECTION))
    }

    /// Whether it can also send the bolt back. The first of the two powers can't.
    fn can_return(&self, shooter: &Creature, strike: Strike) -> bool {
        self.parries(shooter, strike) || self.sheet.knows(PowerId::FORCE_REDIRECTION)
    }

    /// Whether a lightsaber in its hands stops the bolt.
    fn parries(&self, shooter: &Creature, strike: Strike) -> bool {
        let feats = [FeatId::JEDI_DEFENSE, FeatId::ADVANCED_JEDI_DEFENSE, FeatId::MASTER_JEDI_DEFENSE];
        let armed = [Slot::RightWeapon, Slot::LeftWeapon]
            .into_iter()
            .any(|slot| self.equipment.get(slot).is_some_and(|item| item.base.is_lightsaber()));
        let is_bolt = !self.rules.profile.deflects_only_blasters
            || matches!(strike, Strike::MainHand | Strike::OffHand)
                && shooter.attack_types(strike).intersects(DamageTypes::BLASTER);
        armed && is_bolt && feats.into_iter().any(|feat| self.has_feat(feat))
    }

    /// Rolls to deflect a bolt of `shooter`. K1 0x005b8e50, K2 0x006e1c60.
    ///
    /// In K1 both kinds of effects add, also the one that is meant to take away. The log of the original has a part for
    /// armor, too, which is 0 for everybody: only constructors write its two bytes (K1 0x005aca80, K2 0x006a4260).
    pub(crate) fn roll_deflection(&self, shooter: &Creature, dice: &mut impl Dice) -> DeflectionRoll {
        let sign = if self.rules.profile.deflection_can_fall { -1 } else { 1 };
        let effects = self.effects.iter().map(|effect| match effect.kind {
            EffectKind::BoltDeflection { change: Change::Increase, amount } => amount,
            EffectKind::BoltDeflection { change: Change::Decrease, amount } => sign * amount,
            _ => 0,
        });
        let defense = [(FeatId::MASTER_JEDI_DEFENSE, 6), (FeatId::ADVANCED_JEDI_DEFENSE, 3)];
        let defense = defense.into_iter().find(|(feat, _)| self.has_feat(*feat));
        let master = self.sheet.classes.iter().take(2).find(|entry| entry.class == ClassId::WEAPON_MASTER);
        let master = master.filter(|_| self.wields_lightsaber() && self.has_feat(FeatId::DEFLECT));
        let deflect = master.map(|master| (FeatId::DEFLECT, (i32::from(master.level) + 1) / 2));
        let precision = shooter.rank_from(FeatId::PRECISE_SHOT_1, 5);
        let precise_shot =
            (precision > 0).then(|| (FeatId(FeatId::PRECISE_SHOT_1.0 + precision as u16 - 1), -2 * precision));
        let redirection = self.sheet.knows(PowerId::FORCE_REDIRECTION).then_some((PowerId::FORCE_REDIRECTION, 3));
        DeflectionRoll {
            roll: dice.roll(1, 20),
            base_attack: self.base_attack(),
            effects: effects.sum(),
            feats: [defense, deflect, precise_shot],
            powers: [redirection, self.form_deflection()],
        }
    }

    /// The lowest roll that threatens a critical hit. K1 0x005a5130, K2 0x006afa60 and 0x006e0b10.
    ///
    /// Without a weapon in the hand, the original looks at gloves and never at the weapon that grows on a creature.
    pub fn critical_threat(&self, attack: &Attack) -> i32 {
        let factor = 1 + attack.combat_move.map_or(0, |combat_move| combat_move.threat);
        let held = match attack.strike {
            Strike::MainHand | Strike::ExtraMainHand | Strike::OffHand => self.weapon(attack.strike),
            _ => None,
        };
        let numbers = held.or_else(|| self.weapon(Strike::Unarmed)).map_or(factor, |(item, base)| {
            let threat = i32::from(base.critical_threat);
            let keen = if item.has(|property| *property == Property::Keen) { threat } else { 0 };
            threat * factor + keen
        });
        let lowest = 21 - numbers;
        match self.active_form() {
            Some(Form::Soresu) if lowest < 20 => lowest + 1,
            Some(Form::Ataru) if lowest > 1 => lowest - 1,
            _ => lowest,
        }
    }

    /// How often a critical hit counts. K1 0x005a52b0, K2 0x006afcd0.
    pub fn critical_multiplier(&self, strike: Strike, combat_move: Option<&CombatMove>) -> i32 {
        let weapon = match strike {
            Strike::OffHand => self.weapon(Strike::MainHand).and_then(|_| self.weapon(Strike::OffHand)),
            _ => self.weapon(Strike::MainHand),
        };
        let of_move = combat_move.map_or(0, |combat_move| combat_move.multiplier);
        let of_form = i32::from(self.active_form() == Some(Form::Shien));
        weapon.map_or(2, |(_, base)| i32::from(base.critical_multiplier)) + of_move + of_form
    }

    /// Rolls the damage of a hit. `target` is what protects the target. K1 0x005a9050, K2 0x006adec0.
    ///
    /// Draws the dice of the weapon with their weighting, then those of a sneak attack, those of K2's feats for bare hands,
    /// those of properties for critical hits, and those of the effects.
    pub fn roll_damage(&self, hit: &Hit, target: &mut Protection, dice: &mut impl Dice) -> DamageRoll {
        let profile = self.rules.profile;
        target.meets_smash = hit.combat_move.is_some_and(|combat_move| combat_move.breaks_shields);
        let mut damage = Damage::default();
        let types = self.attack_types(hit.strike);
        let weapon = self.weapon(hit.strike).filter(|(_, base)| !base.is_worn_on_hands());
        let critical =
            |strike| if hit.is_critical { self.critical_multiplier(strike, hit.combat_move.as_ref()) } else { 1 };
        let times = critical(hit.strike);

        let own_dice = match weapon {
            // Such a weapon has its dice in a property. Without it, it does nothing by itself.
            Some((item, _)) if hit.strike == Strike::Creature => item.active().find_map(|property| match property {
                Property::CreatureDamage { dice, die } => Some((*dice, *die)),
                _ => None,
            }),
            Some((_, base)) => Some((base.damage_dice, base.damage_die)),
            None => Some((1, self.unarmed_die())),
        };
        let mut own = own_dice.map_or(0, |(count, die)| {
            let most = i32::from(count) * i32::from(die);
            // K2 forgets that bare hands can do more, too, when a creature grows with the player.
            let most = if weapon.is_some() { most * self.scaling.damage } else { most };
            (0..times)
                .map(|_| {
                    let roll = dice.roll(count, die) * self.scaling.damage;
                    hit.weighting.apply(roll, most, dice)
                })
                .sum()
        });
        if weapon.is_some_and(|(item, _)| item.has(|property| *property == Property::NoDamage)) {
            own = 0;
        }
        if own > 0 {
            damage.add_kind(types, own);
        }
        let sneak_attack = if hit.is_sneak_attack { dice.roll(self.sneak_attack_dice(), 6) } else { 0 };
        let strength = times * self.damage_strength(hit.strike);
        let specialization = times * self.weapon(hit.strike).map_or(0, |(_, base)| self.specialization(base));
        let mut bonus = self.damage_feats(self.is_shooting()) + self.fury;
        bonus += hit.combat_move.map_or(0, |combat_move| combat_move.damage);
        if self.active_form() == Some(Form::Makashi) {
            bonus += 3;
        }
        if matches!(hit.strike, Strike::Unarmed | Strike::ExtraUnarmed) {
            bonus += self.unarmed_feats().into_iter().map(|count| dice.roll(count as u8, 4)).sum::<i32>();
        }
        bonus *= times;
        if hit.is_critical
            && let Some((item, _)) = self.weapon(hit.strike)
        {
            let massive = item.active().filter_map(|property| match property {
                Property::MassiveCritical(bonus) => Some(bonus),
                _ => None,
            });
            let count = if profile.counts_all_massive_criticals { usize::MAX } else { 1 };
            bonus += massive.take(count).map(|bonus| bonus.roll(dice)).sum::<i32>();
        }

        // The dice of effects count as often as the main weapon says, also for the other hand.
        let rolls = critical(Strike::MainHand);
        let effects = EffectDamage {
            effects: self.effects,
            strike: hit.strike,
            opponent: hit.opponent,
            rolls,
            shared_rolls: if profile.counts_shared_damage { 1 } else { rolls },
        };
        let shared = effects.book(&mut damage, target, dice);
        let effects = if profile.counts_shared_damage { shared } else { 0 };

        let mut physical = own + sneak_attack + strength + specialization + bonus + effects;
        if physical < 1 {
            physical = 1;
            damage.add_kind(types, physical);
        }
        let power = self.attack_effects(hit.strike, hit.opponent);
        let physical = target.immune(physical, types);
        let [_, improved_toughness, wookiee_toughness] = target.toughness(physical);
        let physical = target.resist(physical, types);
        damage.add_total(target.reduce(physical, power).max(0));
        DamageRoll {
            damage,
            multiplier: if hit.is_critical { times } else { 0 },
            strength,
            specialization,
            bonus,
            effects,
            sneak_attack,
            improved_toughness,
            wookiee_toughness,
        }
    }

    /// Whether a hit destroys a door or a container at once, whatever its damage. K2 0x006adec0.
    pub fn cuts_doors(&self, strike: Strike) -> bool {
        self.weapon(strike).is_some_and(|(item, _)| item.has(|property| *property == Property::CutsDoors))
    }

    /// Rolls a saving throw. K1 0x005b92b0, K2 0x006e4630.
    pub fn roll_save(
        &self,
        save: Save,
        difficulty: i32,
        danger: Option<Danger>,
        opponent: Option<Opponent>,
        dice: &mut impl Dice,
    ) -> SaveRoll {
        let bonus = self.rolled_save(save, danger, opponent);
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
        SaveRoll { save, roll, bonus, base: self.base_save(save), difficulty, result }
    }

    /// The protection it has from damage. K1 0x004d0e40, K2 0x00541fd0.
    pub fn protection(&self) -> Protection {
        let pain = self.rank_from(FeatId::IGNORE_PAIN_1, 3).max(self.rank_from(FeatId::INNER_STRENGTH_1, 3));
        let pain = Cut { fixed: 0, percent: 5 * pain, least: 0 };
        let improved = self.has_feat(FeatId::IMPROVED_TOUGHNESS).then_some(self.rules.profile.improved_toughness);
        let wookiee = [FeatId::WOOKIEE_TOUGHNESS, FeatId::WOOKIEE_TOUGHNESS_2, FeatId::WOOKIEE_TOUGHNESS_3];
        let (fixed, percent) = [(0, 0), (2, 0), (5, 5), (8, 10)][self.feat_rank(wookiee) as usize];
        Protection::new(self.effects, [pain, improved.unwrap_or_default(), Cut { fixed, percent, least: 0 }])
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
    use crate::testing::{creature, dice, item, k2_rules, rules, sheet};
    use crate::{ClassLevels, Effect, Equipment, Item, Pool, Scaling, Sheet, Source, Versus, WeaponPlace};

    const SWORD: u16 = 0;
    const PISTOL: u16 = 4;
    const STAFF: u16 = 5;
    const SABER: u16 = 8;

    /// Someone with the weapon `weapon` in the right hand, and that weapon's effects.
    struct Fighter {
        rules: Rules,
        sheet: Sheet,
        equipment: Equipment,
        effects: Vec<Effect>,
    }

    impl Fighter {
        fn new(sheet: Sheet, weapon: Option<Item>) -> Self {
            Self::by(rules(), sheet, weapon)
        }

        fn by(rules: Rules, sheet: Sheet, weapon: Option<Item>) -> Self {
            let mut equipment = Equipment::default();
            let effects = weapon.iter().flat_map(|item| rules.worn_effects(item, Slot::RightWeapon)).collect();
            weapon.map(|weapon| equipment.put(Slot::RightWeapon, weapon));
            Self { rules, sheet, equipment, effects }
        }

        fn as_creature(&self) -> Creature<'_> {
            creature(&self.rules, &self.sheet, &self.equipment, &self.effects)
        }
    }

    /// Third level, so 3 to attack, with a sword that threatens at 19 and 20 and counts twice, or with a pistol.
    fn fighter(weapon: u16, properties: &[Property]) -> Fighter {
        Fighter::new(sheet(0, 3), Some(item(1, weapon, properties)))
    }

    /// The same by the rules of K2, with these feats.
    fn k2_fighter(weapon: u16, properties: &[Property], feats: &[FeatId]) -> Fighter {
        let sheet = Sheet { feats: feats.to_vec(), ..sheet(0, 3) };
        Fighter::by(k2_rules(), sheet, Some(item(1, weapon, properties)))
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
            is_answered: false,
            aid: PartyAid::default(),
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
    fn a_touch_goes_through_armor_and_needs_the_right_weapon() {
        let hide = Fighter::new(Sheet { natural_defence: 5, ..sheet(0, 1) }, None);
        let touch = |weapon: u16, reach: Touch, shown: &[u16]| {
            let mut roll = dice(shown.iter().copied());
            let toucher = fighter(weapon, &[]);
            toucher.as_creature().roll_touch(&hide.as_creature(), reach, Deflection::Possible, &mut roll)
        };
        let results = [&[6][..], &[7], &[1], &[20, 6], &[20, 7]].map(|shown| touch(SWORD, Touch::Melee, shown));
        let [miss, hit, critical] = [AttackResult::Miss, AttackResult::Hit, AttackResult::Critical];
        assert_eq!(results, [miss, hit, miss, hit, critical]);
        assert_eq!([9, 10].map(|roll| touch(SWORD, Touch::Ranged, &[roll])), [miss, hit], "nothing is added");
        assert_eq!([9, 10].map(|roll| touch(PISTOL, Touch::Melee, &[roll])), [miss, hit]);
        assert_eq!(touch(PISTOL, Touch::Ranged, &[7]), hit);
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
    fn a_seed_of_the_original_gives_its_fight() {
        // The numbers that the original's generator gives for the seed 1. Twice they come to a miss, and the last attack
        // threatens, is confirmed and rolls two dice.
        let numbers = [41, 18467, 6334, 26500, 19169, 15724, 11478, 29358, 26962, 24464];
        let mut numbers = numbers.into_iter();
        let mut random = || numbers.next().expect("a fight of ten numbers");
        let (attacker, target) = (fighter(SWORD, &[]), target());
        let mut blows = Vec::new();
        for _ in 0..5 {
            let roll = attacker.as_creature().roll_attack(&attack(), Some(&target.as_creature()), &mut random);
            let hit = Hit { is_critical: roll.result == AttackResult::Critical, ..hit() };
            let damage = roll.result.is_hit().then(|| {
                attacker
                    .as_creature()
                    .roll_damage(&hit, &mut target.as_creature().protection(), &mut random)
                    .damage
                    .total
            });
            blows.push((roll.roll, damage));
        }
        assert_eq!(blows, [(2, None), (8, Some(7)), (1, None), (10, Some(5)), (19, Some(4))]);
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
            attacker.as_creature().attack_bonus_against(&attack, Some(&target.as_creature())).distance
        };
        let (blade, blaster) = (fighter(SWORD, &[]), fighter(PISTOL, &[]));
        assert_eq!([extra(&blaster, &blade, 5.0), extra(&blaster, &blade, 5.1)], [10, 0]);
        assert_eq!([extra(&blade, &blaster, 1.0), extra(&blade, &blade, 1.0)], [10, 0]);
        let trained = |weapon, count: usize| {
            k2_fighter(weapon, &[], &[FeatId::CLOSE_COMBAT, FeatId::IMPROVED_CLOSE_COMBAT][..count])
        };
        let shots = [0, 1, 2].map(|feats| extra(&trained(PISTOL, feats), &blade, 5.0));
        let blows = [0, 1, 2].map(|feats| extra(&trained(SWORD, 0), &trained(PISTOL, feats), 5.0));
        assert_eq!([shots, blows], [[0, 1, 2], [6, 4, 2]], "in K2 it takes feats, on both sides");
        assert_eq!(extra(&trained(PISTOL, 2), &blade, 5.1), 0);
    }

    #[test]
    fn in_k2_a_party_helps_its_members() {
        let attacker = k2_fighter(SWORD, &[], &[FeatId(190), FeatId(191)]);
        let total = |aid| {
            attacker.as_creature().attack_bonus_against(&Attack { aid, ..attack() }, None).total()
                - attacker.as_creature().attack_bonus(Strike::MainHand, None).total()
        };
        assert_eq!(total(PartyAid::default()), 0);
        assert_eq!(total(PartyAid { shares_target: true, ..PartyAid::default() }), 4, "2 for each of the feats");
        assert_eq!(total(PartyAid { charisma: -1, inspiration: 2, dread: 3, ..PartyAid::default() }), -2);
    }

    #[test]
    fn an_upgrade_of_a_weapon_helps_one_way_of_attacking() {
        let bonus = |properties: &[Property], feat| {
            let attacker = k2_fighter(PISTOL, properties, &[]);
            let combat_move = attacker.rules.combat_move(feat);
            attacker.as_creature().attack_bonus_against(&Attack { combat_move, ..attack() }, None).combat_move
        };
        let (scope, trigger) = ([Property::SniperUpgrade], [Property::RapidShotUpgrade]);
        assert_eq!([&[][..], &scope, &trigger].map(|with| bonus(with, FeatId::SNIPER_SHOT)), [0, 4, 0]);
        assert_eq!([&[][..], &scope, &trigger].map(|with| bonus(with, FeatId::RAPID_SHOT)), [-4, -4, -3]);
        assert_eq!(bonus(&trigger, FeatId::MASTER_RAPID_SHOT), 0);
        assert_eq!([&scope, &trigger].map(|with| bonus(with, FeatId::POWER_BLAST)), [-3, -3]);
    }

    #[test]
    fn forms_change_what_is_critical() {
        let saber = |properties: &[Property]| k2_fighter(SABER, properties, &[]);
        let in_form = |fighter: &Fighter, form| {
            let creature = Creature { form, ..fighter.as_creature() };
            (creature.critical_threat(&attack()), creature.critical_multiplier(Strike::MainHand, None))
        };
        let keen = saber(&[Property::Keen]);
        assert_eq!([None, Some(Form::Soresu), Some(Form::Ataru)].map(|form| in_form(&keen, form).0), [19, 20, 18]);
        assert_eq!(in_form(&saber(&[]), Some(Form::Soresu)).0, 20, "a twenty always threatens");
        assert_eq!([None, Some(Form::Shien)].map(|form| in_form(&keen, form).1), [2, 3]);
        let confirmed = |form| {
            let fighter = saber(&[]);
            let attacker = Creature { form, ..fighter.as_creature() };
            attacker.roll_attack(&attack(), Some(&target().as_creature()), &mut dice([20, 4])).result
        };
        assert_eq!([confirmed(None), confirmed(Some(Form::Juyo))], [AttackResult::Hit, AttackResult::Critical]);
    }

    #[test]
    fn a_round_of_k2_has_at_most_two_extra_attacks_from_effects() {
        let attacks = |rules: Rules, extra: &[i32], feat, form| {
            let mut fighter = Fighter::by(rules, sheet(0, 1), Some(item(1, SABER, &[])));
            let effect = |attacks: &i32| Effect { kind: EffectKind::ExtraAttacks(*attacks), source: Source::default() };
            fighter.effects.extend(extra.iter().map(effect));
            let combat_move = fighter.rules.combat_move(feat);
            Creature { form, ..fighter.as_creature() }.main_hand_attacks(combat_move.as_ref())
        };
        assert_eq!(attacks(rules(), &[1, 2], FeatId::FLURRY, None), 5);
        assert_eq!(attacks(k2_rules(), &[1, 2], FeatId::FLURRY, None), 4);
        assert_eq!(attacks(k2_rules(), &[], FeatId::POWER_ATTACK, Some(Form::Juyo)), 2);
    }

    #[test]
    fn a_jedi_can_send_a_bolt_back() {
        // Third level: 2 to attack, which also counts for deflecting, and a defence of 14.
        let mut jedi = Fighter::new(sheet(3, 3), Some(item(1, SABER, &[])));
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
        jedi.equipment.put(Slot::RightWeapon, item(1, SWORD, &[]));
        assert_eq!(result(&blaster, &jedi, &shot, &[10]), AttackResult::Miss, "it takes a lightsaber");
        jedi.equipment.put(Slot::LeftWeapon, item(2, SABER, &[]));
        assert_eq!(result(&blaster, &jedi, &shot, &[10, 11]), AttackResult::Deflected, "in either hand");
    }

    #[test]
    fn an_attack_keeps_the_roll_that_was_to_deflect_it() {
        let mut jedi = Fighter::new(sheet(3, 3), Some(item(1, SABER, &[])));
        jedi.sheet.feats = [FeatId::JEDI_DEFENSE, FeatId::ADVANCED_JEDI_DEFENSE, FeatId::MASTER_JEDI_DEFENSE].to_vec();
        let shot = Attack { deflection: Deflection::Possible, ..attack() };
        let blaster = fighter(PISTOL, &[]);
        let roll = blaster.as_creature().roll_attack(&shot, Some(&jedi.as_creature()), &mut dice([10, 4]));
        let deflection = DeflectionRoll {
            roll: 4,
            base_attack: 2,
            effects: 0,
            feats: [Some((FeatId::MASTER_JEDI_DEFENSE, 6)), None, None],
            powers: [None; 2],
        };
        assert_eq!((roll.deflection, roll.result), (Some(deflection), AttackResult::Miss), "12 against 13");
    }

    #[test]
    fn in_k2_the_force_can_stop_a_bolt_without_a_lightsaber() {
        let shooter = k2_fighter(PISTOL, &[], &[]);
        let shot = Attack { deflection: Deflection::Possible, ..attack() };
        let mut jedi = Fighter::by(k2_rules(), sheet(3, 3), None);
        jedi.sheet.classes[0].powers = vec![PowerId::FORCE_REPULSION];
        assert_eq!(result(&shooter, &jedi, &shot, &[10, 17]), AttackResult::Deflected, "it only stops the bolt");
        jedi.sheet.classes[0].powers.push(PowerId::FORCE_REDIRECTION);
        assert_eq!(result(&shooter, &jedi, &shot, &[10, 13]), AttackResult::Deflected, "this one adds 3");
        assert_eq!(result(&shooter, &jedi, &shot, &[10, 14]), AttackResult::Returned);
    }

    #[test]
    fn in_k2_a_lightsaber_stops_only_the_usual_bolts_of_blasters() {
        let mut jedi = Fighter::by(k2_rules(), sheet(3, 3), Some(item(1, SABER, &[])));
        jedi.sheet.feats = vec![FeatId::JEDI_DEFENSE];
        let mut shooter = k2_fighter(PISTOL, &[], &[]);
        let stops = |shooter: &Fighter, strike| jedi.as_creature().can_deflect(&shooter.as_creature(), strike);
        assert_eq!([Strike::MainHand, Strike::ExtraMainHand].map(|strike| stops(&shooter, strike)), [true, false]);
        shooter.equipment.put(Slot::LeftWeapon, item(2, SWORD, &[]));
        assert!(!stops(&shooter, Strike::OffHand), "that is no blaster");
        let helpless = Creature { is_helpless: true, ..jedi.as_creature() };
        assert!(!helpless.can_deflect(&shooter.as_creature(), Strike::MainHand));
    }

    #[test]
    fn a_roll_to_deflect_has_many_parts_in_k2() {
        let mut jedi = Fighter::by(k2_rules(), sheet(3, 3), Some(item(1, SABER, &[])));
        let mut shooter = k2_fighter(PISTOL, &[], &[]);
        let roll = |jedi: &Fighter, shooter: &Fighter, form| {
            Creature { form, ..jedi.as_creature() }.roll_deflection(&shooter.as_creature(), &mut dice([10]))
        };
        let bonus = |jedi: &Fighter, shooter: &Fighter, form| roll(jedi, shooter, form).total() - 10;
        assert_eq!([bonus(&jedi, &shooter, None), bonus(&jedi, &shooter, Some(Form::Soresu))], [2, 6]);
        let change =
            |change, amount| Effect { kind: EffectKind::BoltDeflection { change, amount }, source: Source::default() };
        jedi.effects.extend([change(Change::Increase, 7), change(Change::Decrease, 3)]);
        assert_eq!(bonus(&jedi, &shooter, None), 6);
        let master = ClassLevels { class: ClassId::WEAPON_MASTER, level: 6, drained: 0, powers: vec![] };
        jedi.sheet.classes.push(master);
        assert_eq!(bonus(&jedi, &shooter, None), 6);
        jedi.sheet.feats = vec![FeatId::DEFLECT];
        assert_eq!(bonus(&jedi, &shooter, None), 9);
        shooter.sheet.feats = vec![FeatId(240), FeatId(241)];
        assert_eq!(bonus(&jedi, &shooter, None), 5, "2 less for each rank of the shooter's feat");
        jedi.sheet.classes[0].powers = vec![PowerId::FORCE_REDIRECTION];
        jedi.sheet.feats.push(FeatId::ADVANCED_JEDI_DEFENSE);
        let whole = DeflectionRoll {
            roll: 10,
            base_attack: 2,
            effects: 4,
            feats: [(FeatId::ADVANCED_JEDI_DEFENSE, 3), (FeatId::DEFLECT, 3), (FeatId(241), -4)].map(Some),
            powers: [(PowerId::FORCE_REDIRECTION, 3), (PowerId(260), 4)].map(Some),
        };
        assert_eq!((roll(&jedi, &shooter, Some(Form::Soresu)), whole.total()), (whole, 25));
        jedi.sheet.classes[0].powers.clear();
        jedi.sheet.feats.pop();
        jedi.equipment.take(Slot::RightWeapon);
        assert_eq!(bonus(&jedi, &shooter, None), 2, "the feat is for lightsabers");
    }

    #[test]
    fn some_attacks_are_decided_before_the_roll() {
        let attacker = fighter(SWORD, &[]);
        let sure = |certainty| result(&attacker, &target(), &Attack { certainty, ..attack() }, &[1]);
        assert_eq!([sure(Certainty::Hit), sure(Certainty::Kill)], [AttackResult::Hit, AttackResult::Kill]);
        let victim = Fighter::new(sheet(0, 4), None);
        let helpless = Creature { is_helpless: true, ..victim.as_creature() };
        assert!(helpless.is_at_mercy(false) && !helpless.is_at_mercy(true) && !victim.as_creature().is_at_mercy(false));
        let grown = Creature { scaling: Scaling { level: 1, ..Scaling::NONE }, ..helpless };
        assert!(!grown.is_at_mercy(false));
    }

    /// The total damage of a hit with these dice.
    fn total(attacker: &Fighter, hit: &Hit, shown: &[u16]) -> i32 {
        let mut left = shown.len();
        let mut roll = dice(shown.iter().copied());
        let mut counted = || {
            left -= 1;
            roll()
        };
        let total = attacker.as_creature().roll_damage(hit, &mut Protection::default(), &mut counted).damage.total;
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
            attacker.as_creature().roll_damage(&hit(), &mut protection, &mut dice([rolled])).damage.total
        };
        assert_eq!(left(&fighter(SWORD, &[]), &wookiee, 8), 4, "2 for each of the feats");
        let hard = |feats: &[u16]| {
            let feats = feats.iter().copied().map(FeatId).collect();
            Fighter::by(k2_rules(), Sheet { feats, ..sheet(0, 1) }, None).as_creature().protection()
        };
        let resist = |feats: &[u16]| hard(feats).resist(100, DamageTypes::ION);
        assert_eq!([resist(&[123]), resist(&[95]), resist(&[95, 224]), resist(&[95, 224, 225])], [90, 98, 91, 83]);
        assert_eq!([resist(&[150]), resist(&[150, 151]), resist(&[150, 169, 170, 171])], [95, 90, 85]);
        assert_eq!(resist(&[95, 123, 150]), 84, "5 percent, then 9 of 95, then 2");
        let mut shielded = target();
        let kind = EffectKind::DamageReduction { amount: 5, power: 2, left: None };
        shielded.effects.push(Effect { kind, source: Source::default() });
        let bonus = |amount| fighter(SWORD, &[Property::Attack { amount, versus: Versus::default() }]);
        assert_eq!([left(&bonus(1), &shielded, 8), left(&bonus(2), &shielded, 8)], [3, 8]);
    }

    #[test]
    fn damage_meets_immunity_before_resistance() {
        let attacker = fighter(
            SWORD,
            &[Property::Damage { bonus: rules().damage_bonus(5), types: DamageTypes::FIRE, versus: Versus::default() }],
        );
        let mut target = target();
        for types in [DamageTypes::SLASHING, DamageTypes::FIRE] {
            let resistance = EffectKind::DamageResistance {
                types,
                amount: 2,
                left: None,
                weak_to: DamageTypes::NONE,
                is_shield: false,
            };
            let immunity = EffectKind::DamageImmunity { change: Change::Increase, types, percent: 50 };
            target.effects.extend([resistance, immunity].map(|kind| Effect { kind, source: Source::default() }));
        }
        let mut protection = target.as_creature().protection();
        let damage = attacker.as_creature().roll_damage(&hit(), &mut protection, &mut dice([8])).damage;
        assert_eq!((damage.of_kind(8), damage.total), (1, 3), "3 of 5 and 4 of 8, each less 2");
    }

    #[test]
    fn damage_tells_its_parts() {
        let mut attacker = fighter(SWORD, &[Property::MassiveCritical(rules().damage_bonus(7))]);
        attacker.sheet.abilities[Ability::Strength] = 14;
        attacker.sheet.feats = vec![FeatId(3), FeatId(60)];
        let mut wookiee = target();
        wookiee.sheet.feats = vec![FeatId::WOOKIEE_TOUGHNESS, FeatId::IMPROVED_TOUGHNESS];
        let combat_move = attacker.rules.combat_move(FeatId::POWER_ATTACK);
        let sneak = Hit { combat_move, is_sneak_attack: true, ..hit() };
        let roll = |hit: &Hit, shown: &[u16]| {
            let mut protection = wookiee.as_creature().protection();
            attacker.as_creature().roll_damage(hit, &mut protection, &mut dice(shown.iter().copied()))
        };
        let usual = roll(&sneak, &[8, 3]);
        let parts = DamageRoll {
            damage: usual.damage,
            multiplier: 0,
            strength: 2,
            specialization: 2,
            bonus: 5,
            effects: 0,
            sneak_attack: 3,
            improved_toughness: 2,
            wookiee_toughness: 2,
        };
        assert_eq!((usual, usual.damage.total), (parts, 8 + 12 - 4));
        let critical = roll(&Hit { is_critical: true, ..sneak }, &[8, 7, 3, 6, 4]);
        let damage = critical.damage;
        let parts = DamageRoll { damage, multiplier: 2, strength: 4, specialization: 4, bonus: 20, ..parts };
        assert_eq!((critical, damage.total), (parts, 15 + 31 - 4), "the last two dice are for critical hits");
    }

    #[test]
    fn in_k2_toughness_takes_a_share_of_what_immunity_leaves() {
        let mut attacker = k2_fighter(SWORD, &[], &[]);
        let kind = EffectKind::Damage {
            change: Change::Increase,
            bonus: attacker.rules.damage_bonus(6),
            types: DamageTypes::FIRE,
            weapon: None,
            versus: Versus::default(),
        };
        attacker.effects.push(Effect { kind, source: Source::default() });
        let feats = [123, 95, 224, 225].map(FeatId).to_vec();
        let mut target = Fighter::by(k2_rules(), Sheet { feats, ..sheet(0, 1) }, None);
        let immunity =
            EffectKind::DamageImmunity { change: Change::Increase, types: DamageTypes::SLASHING, percent: 50 };
        target.effects.push(Effect { kind: immunity, source: Source::default() });
        let grown = Creature { scaling: Scaling { damage: 10, ..Scaling::NONE }, ..attacker.as_creature() };
        let roll = grown.roll_damage(&hit(), &mut target.as_creature().protection(), &mut dice([8, 4]));
        assert_eq!((roll.effects, roll.improved_toughness, roll.wookiee_toughness), (4, 4, 11), "of 84, 42 and 38");
        assert_eq!(roll.damage.total, 27);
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
        let critical = Hit { is_critical: true, ..hit() };
        assert_eq!(total(&attacker, &critical, &[1, 1, 6, 5]), 13);
        let two = [Property::MassiveCritical(bonus); 2];
        assert_eq!(total(&fighter(SWORD, &two), &critical, &[1, 1, 6, 5]), 13, "only the first");
        assert_eq!(total(&k2_fighter(SWORD, &two, &[]), &critical, &[1, 1, 6, 5, 6, 6]), 25);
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
        let critical = Hit { is_critical: true, ..hit() };
        assert_eq!(total(&attacker, &critical, &[4, 5, 3, 2]), 9);
        attacker.rules = k2_rules();
        assert_eq!(total(&attacker, &hit(), &[4, 3]), 7, "in K2 they count");
        assert_eq!(total(&attacker, &critical, &[4, 5, 3]), 12, "and are rolled once");
    }

    #[test]
    fn in_k2_a_loss_of_damage_counts_too() {
        let mut attacker = k2_fighter(SWORD, &[], &[]);
        let bonus = attacker.rules.damage_bonus(2);
        let kind = EffectKind::Damage {
            change: Change::Decrease,
            bonus,
            types: DamageTypes::SLASHING,
            weapon: None,
            versus: Versus::default(),
        };
        attacker.effects.push(Effect { kind, source: Source::default() });
        assert_eq!([total(&attacker, &hit(), &[5]), total(&attacker, &hit(), &[1])], [3, 1]);
    }

    #[test]
    fn in_k2_the_grip_decides_what_strength_does() {
        let blow = |weapon, other: Option<u16>, strength, strike| {
            let mut attacker = k2_fighter(weapon, &[], &[]);
            attacker.sheet.abilities[Ability::Strength] = strength;
            other.map(|base| attacker.equipment.put(Slot::LeftWeapon, item(2, base, &[])));
            total(&attacker, &Hit { strike, ..hit() }, if weapon == STAFF { &[5, 5] } else { &[6] }) - 6
        };
        let main = Strike::MainHand;
        assert_eq!(
            [blow(SWORD, None, 16, main), blow(SWORD, Some(SWORD), 16, main)],
            [4, 3],
            "3, or half as much again"
        );
        assert_eq!(blow(STAFF, None, 16, main), 8, "one die more, and 4");
        assert_eq!(blow(SWORD, Some(SWORD), 16, Strike::OffHand), 1);
        assert_eq!([blow(SWORD, None, 6, main), blow(SWORD, Some(SWORD), 6, Strike::OffHand)], [-2, -2]);
        assert_eq!([blow(PISTOL, None, 16, main), blow(PISTOL, Some(PISTOL), 16, Strike::OffHand)], [0, 1]);
        let mut fighter = k2_fighter(SWORD, &[], &[]);
        fighter.sheet.abilities[Ability::Strength] = 16;
        assert_eq!(fighter.as_creature().damage_range(main), (5, 12));
        fighter.sheet.abilities[Ability::Strength] = 5;
        fighter.equipment.put(Slot::LeftWeapon, item(2, SWORD, &[]));
        assert_eq!(fighter.as_creature().damage_range(Strike::OffHand), (1, 7), "3 less, shown as 1 less");
    }

    #[test]
    fn feats_of_k2_add_damage() {
        let feats = |numbers: &[u16]| numbers.iter().copied().map(FeatId).collect::<Vec<_>>();
        let blow = |weapon, numbers: &[u16]| {
            let attacker = k2_fighter(weapon, &[], &feats(numbers));
            assert_eq!(attacker.as_creature().damage_range(Strike::MainHand).0, total(&attacker, &hit(), &[1]));
            total(&attacker, &hit(), &[5]) - 5
        };
        assert_eq!([blow(SWORD, &[153, 154]), blow(PISTOL, &[153, 154])], [4, 4]);
        assert_eq!([blow(SWORD, &[153, 172, 173, 174]), blow(PISTOL, &[153, 172, 173, 174])], [6, 2]);
        assert_eq!([blow(PISTOL, &[240]), blow(PISTOL, &[240, 241, 242]), blow(SWORD, &[240])], [1, 4, 0]);
    }

    #[test]
    fn who_fights_with_bare_hands_in_k2_can_learn_to_hit_hard() {
        let mut fighter = Fighter::by(k2_rules(), sheet(0, 1), None);
        let bare = Hit { strike: Strike::Unarmed, ..hit() };
        assert_eq!(total(&fighter, &bare, &[4]), 4, "one die of four");
        fighter.sheet.feats = [209, 210, 212].map(FeatId).to_vec();
        assert_eq!(total(&fighter, &bare, &[4, 1, 2, 3]), 10, "two dice and one more");
        assert_eq!(total(&fighter, &Hit { is_critical: true, ..bare }, &[4, 4, 1, 2, 3]), 20);
        assert_eq!(fighter.as_creature().damage_range(Strike::Unarmed), (4, 16));
        fighter.sheet.abilities[Ability::Strength] = 16;
        assert_eq!(total(&fighter, &bare, &[4, 1, 2, 3]), 13, "a fist has no grip");
        assert_eq!(total(&k2_fighter(SWORD, &[], &[FeatId(209)]), &hit(), &[4]), 4);
    }

    #[test]
    fn a_creature_that_grew_rolls_more_damage() {
        let fighter = k2_fighter(SWORD, &[], &[]);
        let grown = Creature { scaling: Scaling { damage: 3, ..Scaling::NONE }, ..fighter.as_creature() };
        let total = |creature: &Creature, weighting, strike, shown: &[u16]| {
            let hit = Hit { weighting, strike, ..hit() };
            creature.roll_damage(&hit, &mut Protection::default(), &mut dice(shown.iter().copied())).damage.total
        };
        assert_eq!(total(&grown, Weighting::None, Strike::MainHand, &[5]), 15);
        assert_eq!(total(&grown, Weighting::Foe(50), Strike::MainHand, &[7]), 9, "21 less half of 24");
        assert_eq!(total(&grown, Weighting::Foe(50), Strike::Unarmed, &[3]), 7, "9 less half of 4, not of 12");
    }

    #[test]
    fn a_power_attack_of_k2_is_strongest_when_it_is_critical() {
        let attacker = k2_fighter(SWORD, &[], &[]);
        let combat_move = attacker.rules.combat_move(FeatId::POWER_ATTACK);
        let power = Hit { combat_move, ..hit() };
        assert_eq!(total(&attacker, &power, &[5]), 8);
        assert_eq!(total(&attacker, &Hit { is_critical: true, ..power }, &[5, 5, 5]), 24, "three times, not twice");
        let kind = attacker.rules.energy_shield(1).expect("a made-up shield");
        let left = |combat_move| {
            let mut shield =
                Protection::new(&[Effect { kind: kind.clone(), source: Source::default() }], Default::default());
            let shooter = k2_fighter(PISTOL, &[], &[]);
            shooter.as_creature().roll_damage(&Hit { combat_move, ..hit() }, &mut shield, &mut dice([6]));
            shield.wear()[0].left
        };
        assert_eq!([left(None), left(attacker.rules.combat_move(FeatId::POWER_BLAST))], [14, 11]);
        assert_eq!(left(combat_move), 2, "9 points, twice");
    }

    #[test]
    fn a_fury_grows_with_every_kill() {
        let fighter = k2_fighter(SWORD, &[], &[]);
        let furious = Creature { fury: 4, ..fighter.as_creature() };
        let total = |hit: &Hit, shown: &[u16]| {
            furious.roll_damage(hit, &mut Protection::default(), &mut dice(shown.iter().copied())).damage.total
        };
        assert_eq!([total(&hit(), &[5]), total(&Hit { is_critical: true, ..hit() }, &[5, 5])], [9, 18]);
    }

    #[test]
    fn makashi_adds_damage_to_every_blow() {
        let duelist = k2_fighter(SABER, &[], &[]);
        let blow = |form| {
            let creature = Creature { form, ..duelist.as_creature() };
            creature.roll_damage(&hit(), &mut Protection::default(), &mut dice([4, 5])).damage.total
        };
        assert_eq!([blow(None), blow(Some(Form::Makashi))], [9, 12]);
    }

    #[test]
    fn some_weapons_of_k2_cut_doors() {
        let cuts =
            |properties: &[Property]| k2_fighter(SABER, properties, &[]).as_creature().cuts_doors(Strike::MainHand);
        assert_eq!([cuts(&[]), cuts(&[Property::CutsDoors])], [false, true]);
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
                is_shield: false,
            };
            Protection::new(&[Effect { kind, source: Source::default() }], Default::default())
        };
        let roll = |race, mut target: Protection| {
            let attacker = fighter(SWORD, &[against(race)]);
            let damage = attacker.as_creature().roll_damage(&hit(), &mut target, &mut dice([4])).damage;
            (damage.total, damage.of_kind(8), damage.of_kind(2))
        };
        assert_eq!(roll(None, Protection::default()), (9, 5, 4));
        assert_eq!(roll(None, shield(3)), (6, 2, 4));
        assert_eq!(roll(Some(crate::Race::DROID), Protection::default()), (4, 0, 4), "the target is no droid");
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
        assert_eq!(beast.as_creature().strike(Hand::Main, false), Strike::Creature);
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
        let expected = [Strike::MainHand, Strike::ExtraMainHand, Strike::OffHand];
        assert_eq!((strikes(&fighter), fighter.as_creature().off_hand_attacks()), (expected, 0));
        fighter.equipment.put(Slot::LeftWeapon, item(2, SWORD, &[]));
        assert_eq!(fighter.as_creature().off_hand_attacks(), 1);
        fighter.equipment.take(Slot::RightWeapon);
        fighter.equipment.take(Slot::LeftWeapon);
        assert_eq!(strikes(&fighter)[..2], [Strike::Unarmed, Strike::ExtraUnarmed]);
        fighter.equipment.put(Slot::CreatureBite, item(3, SWORD, &[]));
        assert_eq!(strikes(&fighter), [Strike::Unarmed; 3], "only the left claw attacks");
        fighter.equipment.put(Slot::RightWeapon, item(4, STAFF, &[]));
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
    fn a_saving_throw_of_k2_minds_the_room_and_wounds() {
        let bonus = |alignment, room_force, hit_points| {
            let feats = vec![FeatId::SURVIVAL];
            let sheet = Sheet { alignment: crate::Alignment::new(alignment), feats, ..sheet(0, 1) };
            let fighter = Fighter::by(k2_rules(), sheet, None);
            let creature = Creature { room_force, hit_points, ..fighter.as_creature() };
            creature.roll_save(Save::Will, 10, None, None, &mut dice([1])).bonus
        };
        assert_eq!([bonus(80, 4, None), bonus(50, 4, None), bonus(20, 4, None)], [4, 0, -4]);
        assert_eq!(bonus(50, 0, Some(3)), 4, "2, and once more because it is rolled");
        assert_eq!(bonus(80, 90, None), 60);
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
