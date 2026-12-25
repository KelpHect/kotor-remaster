use crate::bonus::{ability_bonus, attack_bonus, save_changes, skill_bonus};
use crate::damage::shown_damage;
use crate::{
    Ability, AlignmentGroup, Attack, BaseItem, ClassId, Danger, DefenceBonus, Effect, EffectKind, Equipment, FeatId,
    Form, Growth, Immunity, Item, LevelDice, Opponent, PowerId, Property, Race, Rules, Save, Scaling, Sheet, Skill,
    Slot, Strike, Wield, is_immune, modifier,
};
use ke_reflect::Reflect;

/// A creature as the rules see it at one moment: what it is, what it wears and what works on it.
#[derive(Clone, Copy, Debug)]
pub struct Creature<'a> {
    pub rules: &'a Rules,
    pub sheet: &'a Sheet,
    pub equipment: &'a Equipment,
    /// Everything that works on it, in the order in which it came, with the effects of what it wears.
    pub effects: &'a [Effect],
    /// From 1, tiny, to 5, huge. A human is 3.
    pub size: u8,
    /// Whether it can't defend itself, because it is stunned, paralysed, asleep or dying. In K2 also while it meditates
    /// (0x006daa00).
    pub is_helpless: bool,
    pub is_blind: bool,
    /// Whether it belongs to the party, for which powers cost more or less by alignment.
    pub is_in_party: bool,
    /// The hit points it has now. Without a number it counts as unhurt. Only K2's feat Survival asks for them.
    pub hit_points: Option<i32>,
    /// K2: the form it has taken on.
    pub form: Option<Form>,
    /// K2: what its fury adds to damage: 1 for every enemy that it has killed since the fury began, up to 6. K2 0x006dea90.
    pub fury: i32,
    /// K2: whether it only defends itself.
    pub is_in_total_defence: bool,
    /// K2: how strong the Force is in the room, from the area's list of rooms. It helps the light side and hinders the
    /// dark one.
    pub room_force: i32,
    /// K2: how the level of the player changes it. Members of the party don't change.
    pub scaling: Scaling,
}

/// Whether a creature sees who attacks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sight {
    Seen,
    /// It could, but it hasn't noticed the attacker.
    Unnoticed,
    /// The attacker is invisible to it.
    Invisible,
}

/// A creature's defence, with every part it is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Defence {
    /// From its classes and, in K2, from the level of the player.
    pub class: i32,
    pub natural: i32,
    pub armor: i32,
    pub shield: i32,
    pub dexterity: i32,
    pub dodge: i32,
    pub deflection: i32,
    /// From dueling.
    pub feat: i32,
    /// What it loses while it can't defend itself.
    pub helpless: i32,
    /// K2: from its form.
    pub form: i32,
    /// K2: from only defending itself.
    pub total_defence: i32,
    /// K2: from the power Battle Precognition.
    pub precognition: i32,
}

impl Defence {
    /// What an attack has to reach.
    pub fn total(self) -> i32 {
        let worn = self.natural + self.armor + self.shield + self.deflection;
        let own = self.class + self.dexterity + self.dodge + self.feat + self.helpless;
        10 + worn + own + self.form + self.total_defence + self.precognition
    }
}

/// What a creature adds to an attack roll, with every part it is made of. The screens show only the first six and the feats
/// for shooting; the others belong to one attack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct AttackBonus {
    /// From its classes and, in K2, from the level of the player.
    pub base: i32,
    /// The penalty for fighting with two weapons, after what feats give back.
    pub two_weapons: i32,
    /// What it gets back of that because the other weapon is small, or the other end of a staff.
    pub small_weapon: i32,
    /// Strength, or dexterity for ranged weapons and light hands on lightsabers.
    pub ability: i32,
    /// Whether that is dexterity.
    pub uses_dexterity: bool,
    pub focus: i32,
    pub dueling: i32,
    pub effects: i32,
    /// K2: from the feats for shooting.
    pub targeting: i32,
    /// From the way of attacking.
    pub combat_move: i32,
    /// From a target that is close to a blaster, or that holds one while it is struck.
    pub distance: i32,
    /// K2: from its form.
    pub form: i32,
    /// K2: from feats that count when others in the party have the same target.
    pub shared_target: i32,
    /// K2: from the player's charisma, for his companions.
    pub charisma: i32,
    /// K2: from what the attacker's party inspires.
    pub inspiration: i32,
    /// K2: what the target's party takes away.
    pub dread: i32,
}

impl AttackBonus {
    /// What comes to the roll.
    pub fn total(self) -> i32 {
        let own = self.base + self.two_weapons + self.small_weapon + self.ability + self.focus + self.dueling;
        let situation = self.effects + self.targeting + self.combat_move + self.distance + self.form;
        own + situation + self.shared_target + self.charisma + self.inspiration - self.dread
    }
}

impl<'a> Creature<'a> {
    /// A creature of human size that can see and move, and nothing else that is special.
    pub fn new(rules: &'a Rules, sheet: &'a Sheet, equipment: &'a Equipment, effects: &'a [Effect]) -> Self {
        Self {
            rules,
            sheet,
            equipment,
            effects,
            size: 3,
            is_helpless: false,
            is_blind: false,
            is_in_party: false,
            hit_points: None,
            form: None,
            fury: 0,
            is_in_total_defence: false,
            room_force: 0,
            scaling: Scaling::NONE,
        }
    }

    /// Its level, which K2 raises for creatures outside the party. K1 0x005a5fd0, K2 0x006a4e00.
    pub fn level(&self) -> i32 {
        self.scaled(self.sheet.level())
    }

    fn scaled(&self, level: u8) -> i32 {
        let level = i32::from(level) + self.scaling.level;
        if level < 0 { 1 } else { level }
    }

    /// Whether it has `feat`, learned or from an item. K1 0x005a6630.
    pub fn has_feat(&self, feat: FeatId) -> bool {
        self.sheet.feats.contains(&feat) || self.effects.iter().any(|effect| effect.kind == EffectKind::BonusFeat(feat))
    }

    /// The best of three feats that build on each other: 3, 2, 1 or 0 for none.
    pub(crate) fn feat_rank(&self, line: [FeatId; 3]) -> i32 {
        (1..=3).rev().find(|rank| self.has_feat(line[rank - 1])).unwrap_or(0) as i32
    }

    /// The same for feats with numbers in a row, from `first`.
    pub(crate) fn rank_from(&self, first: FeatId, count: u16) -> i32 {
        (1..=count).rev().find(|rank| self.has_feat(FeatId(first.0 + rank - 1))).map_or(0, i32::from)
    }

    /// The score of an ability, which is never below 3. K1 0x005a6190.
    pub fn score(&self, ability: Ability) -> i32 {
        let race = self.rules.race_adjustment(self.sheet.race, ability);
        let effects = ability_bonus(self.effects, ability, self.rules.profile.limits.ability);
        (i32::from(self.sheet.abilities[ability]) + race + effects).max(3)
    }

    /// What an ability adds to rolls.
    pub fn modifier(&self, ability: Ability) -> i32 {
        modifier(self.score(ability))
    }

    /// What dexterity adds to attacks and reflexes: nothing good while it can't defend itself. K1 0x005a5330.
    pub fn dexterity(&self) -> i32 {
        let dexterity = self.modifier(Ability::Dexterity);
        if self.is_helpless { dexterity.min(0) } else { dexterity }
    }

    /// The bonus to attack rolls from its classes. K1 0x005a60d0, K2 0x006a6f80.
    pub fn base_attack(&self) -> i32 {
        self.rules.base_attack(self.sheet) + self.scaling.attack
    }

    /// The item in `slot` and its kind.
    fn worn(&self, slot: Slot) -> Option<(&'a Item, &'a BaseItem)> {
        let item = self.equipment.get(slot)?;
        Some((item, self.rules.base_item(item.base)?))
    }

    /// The most hit points it can have. K1 0x004ed310, K2 0x0057e8c0.
    pub fn max_hit_points(&self) -> i32 {
        let constitution = self.modifier(Ability::Constitution);
        let level = self.level();
        let veteran = if self.has_feat(FeatId::WAR_VETERAN) { 25 } else { 0 };
        // Improved toughness, between the two, takes damage off instead.
        let toughness =
            if self.has_feat(FeatId::MASTER_TOUGHNESS) { 2 } else { i32::from(self.has_feat(FeatId::TOUGHNESS)) };
        match &self.sheet.growth {
            Growth::Levels(levels) => {
                let of_level = |dice: &LevelDice| (i32::from(dice.hit_die) + constitution).max(1) + toughness;
                levels.iter().map(of_level).sum::<i32>() + veteran
            }
            Growth::Total { hit_points, .. } => {
                let wookiee = [FeatId::WOOKIEE_TOUGHNESS, FeatId::WOOKIEE_TOUGHNESS_2, FeatId::WOOKIEE_TOUGHNESS_3];
                let wookiee = [0, 2, 3, 4][self.feat_rank(wookiee) as usize];
                // The player gets the veteran's points once, everyone else for each level.
                (hit_points + constitution * level).max(level) + (toughness + wookiee + veteran) * level
            }
        }
    }

    /// What its abilities add to its Force points for each level.
    fn force_modifier(&self) -> i32 {
        self.rules.profile.force_abilities.iter().map(|ability| self.modifier(*ability)).sum()
    }

    /// The most Force points it can have. K1 0x004fd490, K2 0x0057eca0.
    pub fn max_force_points(&self) -> i32 {
        if self.sheet.race == Race::DROID {
            return 0;
        }
        let uses_force = |class| self.rules.class(class).is_some_and(|class| class.uses_force);
        let abilities = self.force_modifier();
        let mut extra = self.sheet.bonus_force_points;
        if self.has_feat(FeatId::FORCE_SENSITIVE) {
            extra += 40;
        }
        for effect in self.effects {
            if let EffectKind::MaxForcePoints(amount) = effect.kind {
                extra += amount;
            }
        }
        match &self.sheet.growth {
            Growth::Levels(levels) => {
                if !self.sheet.current_class().is_some_and(|entry| uses_force(entry.class)) {
                    return 0;
                }
                // The levels of a class without the Force give nothing, whatever the abilities say.
                let levels = levels.iter().filter(|dice| dice.force_die != 0);
                (levels.map(|dice| (i32::from(dice.force_die) + abilities).max(1)).sum::<i32>() + extra).max(0)
            }
            Growth::Total { force_points, .. } => {
                if !self.sheet.classes.iter().any(|entry| uses_force(entry.class)) {
                    return 0;
                }
                let level = self.level();
                (force_points + abilities * level + extra).max(level)
            }
        }
    }

    /// The hit points and Force points that it has when it is made, from those that its template or a saved game names.
    /// These leave out what abilities and feats give. K1 0x005afce0.
    pub fn starting_points(&self, hit_points: i32, force_points: i32) -> (i32, i32) {
        let level = self.level();
        let hit_bonus = self.modifier(Ability::Constitution) * level;
        let force_bonus = self.force_modifier() * level;
        let (most_hits, most_force) = (self.max_hit_points(), self.max_force_points());
        match &self.sheet.growth {
            Growth::Levels(levels) => {
                let dice = |die: fn(&LevelDice) -> u8| levels.iter().map(|level| i32::from(die(level))).sum::<i32>();
                (
                    hit_points + most_hits - dice(|level| level.hit_die),
                    force_points + most_force - dice(|level| level.force_die),
                )
            }
            Growth::Total { hit_points: whole_hits, force_points: whole_force } => {
                // Low abilities can't take more than leaves one for each level.
                let start = |now: i32, whole: i32, bonus: i32| {
                    if whole + bonus > level { now + bonus } else { level + (now - whole).min(0) }
                };
                let hits_of_feats = most_hits - (whole_hits + hit_bonus).max(level);
                let force_of_feats =
                    if most_force == 0 { 0 } else { most_force - (whole_force + force_bonus).max(level) };
                (
                    start(hit_points, *whole_hits, hit_bonus) + hits_of_feats,
                    start(force_points, *whole_force, force_bonus) + force_of_feats,
                )
            }
        }
    }

    /// Its defence as the character sheet shows it. K1 0x004ed1d0, K2 0x0057e530.
    pub fn defence(&self) -> Defence {
        self.defence_with(DefenceBonus::new(self.effects), Sight::Seen)
    }

    /// Its defence against one attack. K1 0x005ad0e0, K2 0x006a5110.
    pub fn defence_against(&self, attacker: &Creature, attack: &Attack) -> Defence {
        let types = attacker.attack_types(attack.strike);
        let mut bonus = DefenceBonus::versus(self.effects, attacker.as_opponent(), types);
        if attack.sight != Sight::Seen {
            // Effects against some opponents still count for a creature that doesn't see them.
            bonus.dodge -= DefenceBonus::new(self.effects).dodge;
        }
        Defence {
            form: self.form_defence(attack.is_answered),
            total_defence: if self.is_in_total_defence { self.total_defence() } else { 0 },
            precognition: self.precognition(),
            ..self.defence_with(bonus, attack.sight)
        }
    }

    /// What it gains when it only defends itself: more with four levels of a class that lives by not being hit. The
    /// original looks at the first two classes only. K2 0x006a5110.
    fn total_defence(&self) -> i32 {
        let nimble = [ClassId::SCOUNDREL, ClassId::JEDI_SENTINEL, ClassId::WATCHMAN, ClassId::ASSASSIN];
        let mut classes = self.sheet.classes.iter().take(2);
        let is_nimble = classes.any(|it| nimble.contains(&it.class) && it.level.saturating_sub(it.drained) >= 4);
        if is_nimble { 6 } else { 4 }
    }

    /// K2 0x006a5110.
    fn precognition(&self) -> i32 {
        let has_armor = self.worn(Slot::Body).is_some_and(|(_, base)| base.defence > 0);
        if has_armor || !self.sheet.knows(PowerId::BATTLE_PRECOGNITION) {
            return 0;
        }
        self.modifier(Ability::Wisdom).max(0)
    }

    fn defence_with(&self, bonus: DefenceBonus, sight: Sight) -> Defence {
        let body = self.worn(Slot::Body);
        let limit = body.and_then(|(item, base)| Some(i32::from(base.max_dexterity?) + more_dexterity(item)));
        let dexterity = limit.map_or(self.dexterity(), |limit| self.dexterity().min(limit));
        let body = body.map(|(_, base)| base);
        Defence {
            class: self.rules.by_class(self.sheet, |class, level| class.defence_bonus(level)) + self.scaling.defence,
            natural: i32::from(self.sheet.natural_defence) + bonus.natural,
            armor: body.map_or(0, |body| body.defence.into()) + bonus.armor,
            shield: bonus.shield,
            dexterity: match sight {
                Sight::Seen => dexterity,
                Sight::Unnoticed => 0,
                Sight::Invisible => dexterity.min(0),
            },
            dodge: bonus.dodge,
            deflection: bonus.deflection,
            feat: self.dueling(),
            helpless: if self.is_helpless { -4 } else { 0 },
            ..Defence::default()
        }
    }

    /// The bonus for fighting with one weapon and an empty left hand, which counts for attack and defence. K1 0x005a9f50,
    /// K2 0x006b6600.
    fn dueling(&self) -> i32 {
        let is_duelist = match self.equipment.get(Slot::RightWeapon) {
            Some(_) => self
                .worn(Slot::RightWeapon)
                .is_some_and(|(_, base)| matches!(base.wield, Some(Wield::OneHanded | Wield::Pistol))),
            None => self.rules.profile.duels_with_bare_hands,
        };
        if is_duelist && self.equipment.get(Slot::LeftWeapon).is_none() {
            self.feat_rank([FeatId::DUELING, FeatId::ADVANCED_DUELING, FeatId::MASTER_DUELING])
        } else {
            0
        }
    }

    /// The weapon behind an attack. `None` for bare hands. K1 0x004d4ff0.
    pub fn weapon(&self, strike: Strike) -> Option<(&'a Item, &'a BaseItem)> {
        match strike {
            Strike::MainHand | Strike::ExtraMainHand => self.worn(Slot::RightWeapon),
            Strike::OffHand => match self.worn(Slot::RightWeapon) {
                Some(right) if right.1.wield == Some(Wield::TwoHanded) => Some(right),
                _ => self.worn(Slot::LeftWeapon),
            },
            Strike::Creature => self.worn(Slot::CreatureLeft),
            Strike::Unarmed | Strike::ExtraUnarmed => self.worn(Slot::Hands),
        }
    }

    /// What it adds to an attack roll, without what belongs to one attack only. Without an `opponent` effects against some
    /// opponents are left out. K1 0x005a7ea0 and K2 0x006a93a0, for the screens K1 0x005a7770 and K2 0x006a7db0.
    pub fn attack_bonus(&self, strike: Strike, opponent: Option<Opponent>) -> AttackBonus {
        let weapon = self.weapon(strike);
        let mut focus = i32::from(weapon.and_then(|(_, base)| base.focus_feat).is_some_and(|feat| self.has_feat(feat)));
        if weapon.is_some_and(|(item, _)| item.base.is_lightsaber()) {
            focus += self.rank_from(FeatId::SUPERIOR_FOCUS_LIGHTSABER_1, 3);
        }
        let (two_weapons, small_weapon) = self.two_weapon_penalty(strike);
        let (ability, uses_dexterity) = self.attack_ability(weapon);
        AttackBonus {
            base: self.base_attack(),
            two_weapons,
            small_weapon,
            ability,
            uses_dexterity,
            focus,
            dueling: self.dueling(),
            effects: self.attack_effects(strike, opponent),
            targeting: if self.is_shooting() { self.rank_from(FeatId::TARGETING_1, 10) } else { 0 },
            ..AttackBonus::default()
        }
    }

    pub(crate) fn attack_effects(&self, strike: Strike, opponent: Option<Opponent>) -> i32 {
        attack_bonus(self.effects, strike, opponent, self.rules.profile.limits.attack)
    }

    /// The modifier for an attack, and whether it is that of dexterity.
    fn attack_ability(&self, weapon: Option<(&Item, &BaseItem)>) -> (i32, bool) {
        let (strength, dexterity) = (self.modifier(Ability::Strength), self.dexterity());
        let uses_dexterity =
            weapon.is_some_and(|(item, base)| base.is_ranged || dexterity > strength && self.has_finesse(item, base));
        (if uses_dexterity { dexterity } else { strength }, uses_dexterity)
    }

    /// Whether its dexterity can take the place of its strength with this weapon. K1 0x005a54f0, K2 0x006b8da0.
    fn has_finesse(&self, item: &Item, base: &BaseItem) -> bool {
        let saber = self.rules.profile.saber_finesse.is_none_or(|feat| self.has_feat(feat));
        let melee = matches!(base.wield, Some(Wield::StunBaton | Wield::OneHanded | Wield::TwoHanded));
        saber && item.base.is_lightsaber() || melee && self.has_feat(FeatId::FINESSE_MELEE_WEAPONS)
    }

    /// The penalty for two weapons, and what a small one in the other hand gives back. K1 0x005a7ea0, K2 0x006a93a0.
    fn two_weapon_penalty(&self, strike: Strike) -> (i32, i32) {
        let other = self.worn(Slot::LeftWeapon).or_else(|| {
            // The other end of a staff is a weapon of its own.
            self.worn(Slot::RightWeapon).filter(|(_, base)| base.wield == Some(Wield::TwoHanded))
        });
        let Some((_, other)) = other else { return (0, 0) };
        let rank = self.feat_rank([
            FeatId::TWO_WEAPON_FIGHTING,
            FeatId::ADVANCED_TWO_WEAPON_FIGHTING,
            FeatId::MASTER_TWO_WEAPON_FIGHTING,
        ]);
        let superior = self.rank_from(FeatId::SUPERIOR_FOCUS_TWO_WEAPONS_1, 3);
        match strike {
            Strike::MainHand if other.is_weapon => {
                // Only a weapon one size smaller is light. A stun baton is two sizes smaller. K1 0x004ed190.
                let is_light = other.size + 1 == self.size || other.wield == Some(Wield::TwoHanded);
                // The first of the feats does nothing for the main hand.
                (-6 + [0, 0, 2, 4][rank as usize] + superior.min(2), if is_light { 2 } else { 0 })
            }
            Strike::OffHand => ([-10, -6, -4, -2][rank as usize] + superior / 3, 0),
            _ => (0, 0),
        }
    }

    /// The least and the most damage of a weapon, as the screens show them. K1 0x005a9e10, K2 0x006b5ee0.
    pub fn damage_range(&self, strike: Strike) -> (i32, i32) {
        let strength = self.modifier(Ability::Strength);
        let (mut low, mut high) = match self.weapon(strike).filter(|(_, base)| !base.is_worn_on_hands()) {
            Some((_, base)) => {
                let dice = i32::from(base.damage_dice);
                let strength = match strike {
                    _ if base.is_ranged => 0,
                    // The screens of K2 also halve a loss, which attacks don't.
                    Strike::OffHand if self.rules.profile.grip_counts_for_strength => strength / 2,
                    _ => self.damage_strength(strike),
                };
                let bonus = strength + self.specialization(base) + self.damage_feats(base.is_ranged);
                (dice + bonus, dice * i32::from(base.damage_die) + bonus)
            }
            None => {
                let extra = self.unarmed_feats().iter().sum::<i32>();
                (1 + strength + extra, i32::from(self.unarmed_die()) + strength + extra * 4)
            }
        };
        let effects = shown_damage(self.effects, strike, self.rules.profile.limits.damage);
        low += effects.0;
        high += effects.1;
        (low.max(1), high.max(1))
    }

    /// The die of a blow with bare hands. In K1 small creatures do more. K1 0x005a4d60, K2 0x006a8fe0.
    pub fn unarmed_die(&self) -> u8 {
        self.rules.profile.unarmed_dice[usize::from(self.size >= 3)]
    }

    /// The dice of four that feats of K2 add to a blow with bare hands, in the order in which they are rolled. K2 0x006abf70.
    pub(crate) fn unarmed_feats(&self) -> [i32; 2] {
        [self.rank_from(FeatId::ECHANI_STRIKE_1, 3), self.rank_from(FeatId::UNARMED_SPECIALIST_1, 8)]
    }

    /// What strength adds to the damage of an attack. In K2 the other hand has half of it, also with a blaster, and a blade
    /// that is held alone half as much again. K1 0x005a8be0, K2 0x006abf70.
    pub(crate) fn damage_strength(&self, strike: Strike) -> i32 {
        let strength = self.modifier(Ability::Strength);
        let grip = self.rules.profile.grip_counts_for_strength;
        if grip && strike == Strike::OffHand {
            return if strength > 0 { strength / 2 } else { strength };
        }
        if self.is_shooting() {
            return 0;
        }
        let blade = self
            .worn(Slot::RightWeapon)
            .is_some_and(|(_, base)| matches!(base.wield, Some(Wield::OneHanded | Wield::TwoHanded)));
        let is_alone = grip && blade && self.equipment.get(Slot::LeftWeapon).is_none();
        if is_alone && strength > 0 { strength * 3 / 2 } else { strength }
    }

    /// What feats of K2 add to the damage of blasters or blades. K2 0x006abf70.
    pub(crate) fn damage_feats(&self, is_ranged: bool) -> i32 {
        let combat = self.rank_from(FeatId::INCREASE_COMBAT_DAMAGE_1, 3);
        if is_ranged {
            return combat * 2 + [0, 1, 2, 4, 6, 8][self.rank_from(FeatId::PRECISE_SHOT_1, 5) as usize];
        }
        combat.max(self.rank_from(FeatId::INCREASE_MELEE_DAMAGE_1, 3)) * 2
    }

    /// What a feat for the kind of weapon adds to its damage. K1 0x005a67d0.
    pub(crate) fn specialization(&self, base: &BaseItem) -> i32 {
        if base.specialization_feat.is_some_and(|feat| self.has_feat(feat)) { 2 } else { 0 }
    }

    /// How many dice of six a sneak attack adds. K1 0x005a9050.
    pub fn sneak_attack_dice(&self) -> u8 {
        self.rank_from(FeatId::SNEAK_ATTACK_1, 10) as u8
    }

    /// What it adds to a saving throw without its effects. K1 0x005ab810 and 0x005aa1b0, K2 0x006ba620 and 0x006b73a0.
    pub fn base_save(&self, save: Save) -> i32 {
        let ability = match save {
            Save::Fortitude => self.modifier(Ability::Constitution),
            Save::Reflex => self.dexterity(),
            Save::Will => self.modifier(Ability::Wisdom),
        };
        let conditioning =
            self.feat_rank([FeatId::CONDITIONING, FeatId::IMPROVED_CONDITIONING, FeatId::MASTER_CONDITIONING]);
        let class = self.rules.by_class(self.sheet, |class, level| class.save_bonus(save, level));
        class + self.scaling.saves + conditioning + ability + self.sheet.save_bonuses.get(save)
    }

    /// What it adds to a saving throw against `danger` from `opponent`, as the screens show it.
    pub fn save(&self, save: Save, danger: Option<Danger>, opponent: Option<Opponent>) -> i32 {
        self.base_save(save) + self.save_effects(save, danger, opponent)
    }

    fn save_effects(&self, save: Save, danger: Option<Danger>, opponent: Option<Opponent>) -> i32 {
        let (gain, loss) = save_changes(self.effects, save, danger, opponent);
        self.rules.profile.limits.save.cut(gain + self.survival(), loss)
    }

    /// What it adds when it rolls a saving throw. In K2 the room has its part in that, and Survival counts once more. K2
    /// 0x006e4630.
    pub(crate) fn rolled_save(&self, save: Save, danger: Option<Danger>, opponent: Option<Opponent>) -> i32 {
        let effects = self.save_effects(save, danger, opponent) + self.force_of_room() + self.survival();
        self.base_save(save) + effects.min(self.rules.profile.limits.save.gain)
    }

    /// What the Force in the room does for it.
    pub(crate) fn force_of_room(&self) -> i32 {
        match self.sheet.alignment.group() {
            AlignmentGroup::Light => self.room_force,
            AlignmentGroup::Neutral => 0,
            AlignmentGroup::Dark => -self.room_force,
        }
    }

    /// What the feat Survival adds to saving throws below half of the hit points: 1, and 1 more for each tenth less. K2
    /// 0x00582010.
    fn survival(&self) -> i32 {
        match self.hit_points {
            Some(points) if points >= 0 && self.has_feat(FeatId::SURVIVAL) => {
                (5 - points * 10 / self.max_hit_points().max(1)).max(0)
            }
            _ => 0,
        }
    }

    /// Its value in a skill. Nothing without a rank in a skill that needs one. K1 0x005aa570, K2 0x006b7bb0.
    ///
    /// The computer that it uses can add to it in K2, which only the game knows.
    pub fn skill(&self, skill: Skill, opponent: Option<Opponent>) -> i32 {
        let rule = self.rules.skill(skill);
        let hides = |power| skill == Skill::Stealth && self.sheet.knows(power);
        let rank = match i32::from(self.sheet.skills.get(skill)) {
            0 if hides(PowerId::FORCE_CAMOUFLAGE) => 1,
            rank => rank,
        };
        let camouflage = match () {
            () if hides(PowerId::MASTER_FORCE_CAMOUFLAGE) => 8,
            () if hides(PowerId::IMPROVED_FORCE_CAMOUFLAGE) => 4,
            () => 0,
        };
        if rank == 0 && !rule.untrained {
            return 0;
        }
        let ability = match rule.ability {
            Ability::Dexterity => self.dexterity(),
            ability => self.modifier(ability),
        };
        let sees_badly = self.is_blind && matches!(rule.ability, Ability::Strength | Ability::Dexterity);
        let line = match skill {
            Skill::Demolitions | Skill::Stealth => [FeatId::CAUTION, FeatId::IMPROVED_CAUTION, FeatId::MASTER_CAUTION],
            Skill::Awareness | Skill::Persuade | Skill::TreatInjury => {
                [FeatId::EMPATHY, FeatId::IMPROVED_EMPATHY, FeatId::MASTER_EMPATHY]
            }
            Skill::ComputerUse | Skill::Repair | Skill::Security => {
                [FeatId::GEAR_HEAD, FeatId::IMPROVED_GEAR_HEAD, FeatId::MASTER_GEAR_HEAD]
            }
        };
        let blindness = if sees_badly { -4 } else { 0 };
        let effects = skill_bonus(self.effects, skill, opponent, self.rules.profile.limits.skill);
        (rank + effects + ability + blindness + self.feat_rank(line) + camouflage).clamp(-127, 127)
    }

    /// Whether it can use a skill at all. Some need a rank. K1 0x005af880, K2 0x006b7a00.
    pub fn can_use_skill(&self, skill: Skill) -> bool {
        let hides = skill == Skill::Stealth && self.hides_by_itself();
        self.rules.skill(skill).untrained || self.sheet.skills.get(skill) > 0 || hides
    }

    /// K2: whether it needs no stealth unit to hide. K2 0x0077fe50.
    pub fn hides_by_itself(&self) -> bool {
        let powers = [PowerId::FORCE_CAMOUFLAGE, PowerId::IMPROVED_FORCE_CAMOUFLAGE, PowerId::MASTER_FORCE_CAMOUFLAGE];
        self.has_feat(FeatId::PERSONAL_CLOAKING_SHIELD) || powers.into_iter().any(|power| self.sheet.knows(power))
    }

    /// What others have to reach to resist its Force powers, and `power` if it is one. K1 0x004ef6e0, K2 0x0058a1c0.
    pub fn power_difficulty(&self, power: Option<PowerId>) -> i32 {
        let focus = [FeatId::FORCE_FOCUS, FeatId::ADVANCED_FORCE_FOCUS, FeatId::MASTER_FORCE_FOCUS];
        let focus = self.rules.profile.force_focus[self.feat_rank(focus) as usize];
        let abilities = self.modifier(Ability::Wisdom) + self.modifier(Ability::Charisma);
        let screams = PowerId::FORCE_SCREAM..=PowerId::MASTER_FORCE_SCREAM;
        let scream = if power.is_some_and(|power| screams.contains(&power)) { 5 } else { 0 };
        self.scaled(self.sheet.level_after_drain()) + abilities + 5 + focus + scream
    }

    /// Whether it is immune to `danger` from `opponent`.
    pub fn is_immune(&self, danger: Immunity, opponent: Option<Opponent>) -> bool {
        is_immune(self.effects, danger, opponent)
    }

    /// What it is for the effects of others.
    pub fn as_opponent(&self) -> Opponent {
        Opponent { race: self.sheet.race, alignment: self.sheet.alignment.group() }
    }
}

/// What an armor of K2 adds to the dexterity that it leaves its wearer. K2 0x006b5db0.
fn more_dexterity(armor: &Item) -> i32 {
    let amounts = armor.active().map(|property| match property {
        Property::MoreDexterity(amount) => *amount,
        _ => 0,
    });
    amounts.sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, item, k2_rules, rules, sheet};
    use crate::{Certainty, Change, ClassLevels, Deflection, PartyAid, SaveBonuses, SkillRanks, Source, Versus};

    const FIGHTER: u8 = 0;
    const MYSTIC: u8 = 3;

    /// What the checks in here look at, for someone of human size who can move and see.
    fn check<T>(sheet: &Sheet, worn: &[(Slot, u16)], effects: &[Effect], look: impl FnOnce(Creature) -> T) -> T {
        look(creature(&rules(), sheet, &wearing(worn), effects))
    }

    /// The same by the rules of K2.
    fn check_k2<T>(sheet: &Sheet, worn: &[(Slot, u16)], effects: &[Effect], look: impl FnOnce(Creature) -> T) -> T {
        look(creature(&k2_rules(), sheet, &wearing(worn), effects))
    }

    fn wearing(worn: &[(Slot, u16)]) -> Equipment {
        let mut equipment = Equipment::default();
        for (slot, base) in worn {
            equipment.put(*slot, item(*slot as u32, *base, &[]));
        }
        equipment
    }

    fn attack(sight: Sight) -> Attack {
        Attack {
            strike: Strike::MainHand,
            combat_move: None,
            distance: 20.0,
            sight,
            certainty: Certainty::None,
            deflection: Deflection::Impossible,
            is_answered: false,
            aid: PartyAid::default(),
        }
    }

    fn with(mut sheet: Sheet, ability: Ability, score: u8) -> Sheet {
        sheet.abilities[ability] = score;
        sheet
    }

    #[test]
    fn hit_points_of_the_main_character_count_every_level() {
        let mut hero = with(sheet(FIGHTER, 3), Ability::Constitution, 14);
        let points = |hero: &Sheet| check(hero, &[], &[], |hero| hero.max_hit_points());
        assert_eq!(points(&hero), 36, "three times 10 and 2");
        hero.feats = vec![FeatId::TOUGHNESS, FeatId::IMPROVED_TOUGHNESS];
        assert_eq!(points(&hero), 39, "the second feat adds none");
        hero.feats.push(FeatId::MASTER_TOUGHNESS);
        assert_eq!(points(&hero), 42);
        hero.abilities[Ability::Constitution] = 3;
        hero.growth = Growth::Levels(vec![LevelDice { hit_die: 2, force_die: 0 }; 3]);
        assert_eq!(points(&hero), 9, "a level gives at least 1, and the feat comes on top");
    }

    #[test]
    fn hit_points_of_others_start_from_a_total() {
        let mut friend = with(sheet(FIGHTER, 3), Ability::Constitution, 14);
        friend.growth = Growth::Total { hit_points: 20, force_points: 0 };
        let points = |friend: &Sheet| check(friend, &[], &[], |friend| friend.max_hit_points());
        assert_eq!(points(&friend), 26);
        friend.feats = vec![FeatId::WOOKIEE_TOUGHNESS, FeatId::TOUGHNESS];
        assert_eq!(points(&friend), 35);
        friend.feats.clear();
        friend.growth = Growth::Total { hit_points: 5, force_points: 0 };
        friend.abilities[Ability::Constitution] = 3;
        assert_eq!(points(&friend), 3, "never below 1 for each level");
    }

    #[test]
    fn force_points_come_from_levels_with_the_force() {
        let mut jedi = with(with(sheet(MYSTIC, 2), Ability::Wisdom, 14), Ability::Charisma, 12);
        let points = |jedi: &Sheet| check(jedi, &[], &[], |jedi| jedi.max_force_points());
        assert_eq!(points(&jedi), 22, "twice 8, 2 and 1");
        jedi.feats = vec![FeatId::FORCE_SENSITIVE];
        assert_eq!(points(&jedi), 62);
        let dice = |force_die| LevelDice { hit_die: 6, force_die };
        jedi.growth = Growth::Levels(vec![dice(0), dice(0), dice(8)]);
        assert_eq!(points(&jedi), 51, "levels before the Force give nothing");
        jedi.classes.push(ClassLevels { class: ClassId(FIGHTER), level: 1, drained: 0, powers: vec![] });
        assert_eq!(points(&jedi), 0, "the class that gains levels decides");
        jedi.growth = Growth::Total { hit_points: 0, force_points: 10 };
        assert_eq!(points(&jedi), 59, "10, three levels of 3, and 40: for others any class will do");
        jedi.feats.clear();
        jedi.abilities[Ability::Wisdom] = 3;
        assert_eq!(points(&jedi), 3, "never below 1 for each level");
        let effect = Effect { kind: EffectKind::MaxForcePoints(20), source: Source::default() };
        assert_eq!(check(&jedi, &[], &[effect], |jedi| jedi.max_force_points()), 21, "10 less 9, and 20");
        jedi.race = Race::DROID;
        assert_eq!(points(&jedi), 0);
    }

    #[test]
    fn a_creature_starts_as_far_from_its_most_as_its_template_says() {
        let start = |sheet: &Sheet, hits, force| check(sheet, &[], &[], |it| it.starting_points(hits, force));
        let mut jedi = with(with(sheet(MYSTIC, 3), Ability::Constitution, 14), Ability::Wisdom, 12);
        jedi.growth = Growth::Total { hit_points: 20, force_points: 10 };
        assert_eq!([start(&jedi, 20, 10), start(&jedi, 15, 4)], [(26, 13), (21, 7)], "6 and 3 from the abilities");
        jedi.feats = vec![FeatId::TOUGHNESS, FeatId::FORCE_SENSITIVE];
        assert_eq!(start(&jedi, 15, 4), (24, 47), "and what the feats give");
        jedi.abilities[Ability::Constitution] = 3;
        assert_eq!([start(&jedi, 20, 0).0, start(&jedi, 12, 0).0], [11, 3], "a weak body takes 4 for each level");
        jedi.growth = Growth::Total { hit_points: 10, force_points: 0 };
        assert_eq!(
            [start(&jedi, 10, 0).0, start(&jedi, 9, 0).0, start(&jedi, 12, 0).0],
            [6, 5, 6],
            "1 a level is left"
        );
        let hero = with(sheet(FIGHTER, 2), Ability::Constitution, 14);
        assert_eq!(start(&hero, 20, 0), (24, 0), "the player counts from the dice");
        let mut soldier = with(sheet(FIGHTER, 2), Ability::Wisdom, 14);
        soldier.growth = Growth::Total { hit_points: 12, force_points: 0 };
        assert_eq!(start(&soldier, 12, 0), (12, 4), "Force points that nobody ever sees");
    }

    #[test]
    fn armor_limits_dexterity_and_plating_does_not() {
        let quick = with(sheet(FIGHTER, 1), Ability::Dexterity, 18);
        let defence = |base| check(&quick, &[(Slot::Body, base)], &[], |creature| creature.defence());
        assert_eq!((defence(1).armor, defence(1).dexterity, defence(1).total()), (5, 3, 18));
        assert_eq!((defence(2).armor, defence(2).dexterity, defence(2).total()), (4, 4, 18));
        let helpless =
            check(&quick, &[(Slot::Body, 1)], &[], |creature| Creature { is_helpless: true, ..creature }.defence());
        assert_eq!((helpless.dexterity, helpless.helpless, helpless.total()), (0, -4, 11));
        let clumsy = with(sheet(FIGHTER, 1), Ability::Dexterity, 8);
        let helpless = check(&clumsy, &[], &[], |creature| Creature { is_helpless: true, ..creature }.defence());
        assert_eq!(helpless.dexterity, -1, "clumsiness stays");
    }

    #[test]
    fn who_sees_no_attacker_does_not_dodge() {
        let dodge = |race| Effect {
            kind: EffectKind::Defence {
                change: Change::Increase,
                part: crate::DefencePart::Dodge,
                amount: 4,
                versus: Versus { race, alignment: None },
                against: None,
            },
            source: Source::default(),
        };
        let totals = |dexterity, race| {
            let sheet = with(sheet(FIGHTER, 1), Ability::Dexterity, dexterity);
            let effects = [dodge(race)];
            [Sight::Seen, Sight::Unnoticed, Sight::Invisible]
                .map(|sight| check(&sheet, &[], &effects, |it| it.defence_against(&it, &attack(sight)).total()))
        };
        assert_eq!([totals(16, None), totals(8, None)], [[17, 10, 10], [13, 10, 9]]);
        assert_eq!(totals(16, Some(Race::HUMAN)), [17, 14, 14], "a bonus against some opponents always counts");
    }

    #[test]
    fn two_weapons_cost_accuracy() {
        let mut fighter = sheet(FIGHTER, 3);
        let (sword, pistol, staff) = (0, 4, 5);
        let penalties = |fighter: &Sheet, worn: &[(Slot, u16)]| {
            check(fighter, worn, &[], |it| {
                [Strike::MainHand, Strike::OffHand, Strike::ExtraMainHand].map(|strike| {
                    let bonus = it.attack_bonus(strike, None);
                    bonus.two_weapons + bonus.small_weapon
                })
            })
        };
        let swords = [(Slot::RightWeapon, sword), (Slot::LeftWeapon, sword)];
        assert_eq!(penalties(&fighter, &swords[..1]), [0, 0, 0]);
        assert_eq!(penalties(&fighter, &swords), [-6, -10, 0], "an extra attack has no penalty");
        assert_eq!(penalties(&fighter, &[(Slot::RightWeapon, sword), (Slot::LeftWeapon, pistol)]), [-4, -10, 0]);
        assert_eq!(penalties(&fighter, &[(Slot::RightWeapon, staff)]), [-4, -10, 0]);
        fighter.feats.push(FeatId::TWO_WEAPON_FIGHTING);
        assert_eq!(penalties(&fighter, &swords), [-6, -6, 0], "the first feat only helps the other hand");
        fighter.feats.push(FeatId::ADVANCED_TWO_WEAPON_FIGHTING);
        assert_eq!(penalties(&fighter, &swords), [-4, -4, 0]);
        fighter.feats.push(FeatId::MASTER_TWO_WEAPON_FIGHTING);
        assert_eq!(penalties(&fighter, &swords), [-2, -2, 0]);
    }

    #[test]
    fn dueling_needs_one_weapon_in_one_hand() {
        let mut fighter = sheet(FIGHTER, 1);
        fighter.feats = vec![FeatId::DUELING, FeatId::ADVANCED_DUELING, FeatId::MASTER_DUELING];
        let bonus = |worn: &[(Slot, u16)]| {
            check(&fighter, worn, &[], |it| (it.defence().feat, it.attack_bonus(Strike::MainHand, None).dueling))
        };
        assert_eq!([bonus(&[(Slot::RightWeapon, 0)]), bonus(&[(Slot::RightWeapon, 4)])], [(3, 3); 2]);
        assert_eq!([bonus(&[]), bonus(&[(Slot::RightWeapon, 5)])], [(0, 0); 2]);
        assert_eq!(bonus(&[(Slot::RightWeapon, 0), (Slot::LeftWeapon, 0)]), (0, 0));
    }

    #[test]
    fn ranged_weapons_use_dexterity_and_blades_strength() {
        let fighter = with(with(sheet(FIGHTER, 3), Ability::Strength, 14), Ability::Dexterity, 18);
        let attack =
            |base| check(&fighter, &[(Slot::RightWeapon, base)], &[], |it| it.attack_bonus(Strike::MainHand, None));
        assert_eq!((attack(0).base, attack(0).ability, attack(0).total()), (3, 2, 5));
        assert_eq!([attack(4).ability, attack(8).ability], [4, 4], "a lightsaber takes the better of the two");
        let strong = with(with(sheet(FIGHTER, 3), Ability::Strength, 18), Ability::Dexterity, 14);
        let with_saber = check(&strong, &[(Slot::RightWeapon, 8)], &[], |it| it.attack_bonus(Strike::MainHand, None));
        assert_eq!(with_saber.ability, 4);
    }

    #[test]
    fn feats_for_a_weapon_help_with_that_weapon() {
        let mut fighter = with(sheet(FIGHTER, 1), Ability::Strength, 14);
        let look = |fighter: &Sheet, base| {
            check(fighter, &[(Slot::RightWeapon, base)], &[], |it| {
                (it.attack_bonus(Strike::MainHand, None).focus, it.damage_range(Strike::MainHand))
            })
        };
        assert_eq!([look(&fighter, 0), look(&fighter, 4)], [(0, (3, 10)), (0, (1, 6))], "no strength for a pistol");
        fighter.feats = vec![FeatId(2), FeatId(3)];
        assert_eq!(look(&fighter, 0), (1, (5, 12)));
    }

    #[test]
    fn small_creatures_hit_harder_with_bare_hands() {
        let fighter = with(sheet(FIGHTER, 1), Ability::Strength, 14);
        let range = |size| check(&fighter, &[], &[], |it| Creature { size, ..it }.damage_range(Strike::Unarmed));
        assert_eq!([range(3), range(2)], [(3, 3), (3, 4)]);
        let weak = with(sheet(FIGHTER, 1), Ability::Strength, 3);
        let sword = check(&weak, &[(Slot::RightWeapon, 0)], &[], |it| it.damage_range(Strike::MainHand));
        assert_eq!(sword, (1, 4), "4 less, and never below 1");
    }

    #[test]
    fn a_save_has_five_parts() {
        let mut fighter = with(sheet(FIGHTER, 2), Ability::Constitution, 14);
        fighter.feats = vec![FeatId::CONDITIONING];
        fighter.save_bonuses = SaveBonuses { fortitude: 1, ..SaveBonuses::default() };
        let save = |save| check(&fighter, &[], &[], |it| it.save(save, None, None));
        assert_eq!([Save::Fortitude, Save::Reflex, Save::Will].map(save), [7, 1, 2]);
    }

    #[test]
    fn a_skill_that_needs_training_is_nothing_without_a_rank() {
        let mut fighter = with(with(sheet(FIGHTER, 1), Ability::Dexterity, 14), Ability::Intelligence, 12);
        fighter.feats = vec![FeatId::CAUTION, FeatId::IMPROVED_CAUTION, FeatId::GEAR_HEAD];
        let skill = |fighter: &Sheet, skill| check(fighter, &[], &[], |it| it.skill(skill, None));
        assert_eq!([Skill::Stealth, Skill::ComputerUse].map(|name| skill(&fighter, name)), [0, 2]);
        let mut ranks = SkillRanks::default();
        ranks.set(Skill::Stealth, 3);
        fighter.skills = ranks;
        assert_eq!(skill(&fighter, Skill::Stealth), 7, "3 ranks, 2 for dexterity and 2 for the feats");
        let blind = check(&fighter, &[], &[], |it| {
            let blind = Creature { is_blind: true, ..it };
            (blind.skill(Skill::Stealth, None), blind.skill(Skill::ComputerUse, None))
        });
        assert_eq!(blind, (3, 2), "only what needs eyes and hands suffers");
    }

    #[test]
    fn scores_have_a_floor_and_race_counts() {
        let mut droid = with(sheet(FIGHTER, 1), Ability::Charisma, 4);
        assert_eq!(check(&droid, &[], &[], |it| it.score(Ability::Charisma)), 4);
        droid.race = Race::DROID;
        assert_eq!(check(&droid, &[], &[], |it| it.score(Ability::Charisma)), 3, "4 less 2 would be below 3");
    }

    #[test]
    fn powers_are_harder_to_resist_from_a_master() {
        let mut jedi = with(with(sheet(MYSTIC, 3), Ability::Wisdom, 14), Ability::Charisma, 12);
        let difficulty = |jedi: &Sheet| check(jedi, &[], &[], |jedi| jedi.power_difficulty(None));
        assert_eq!(difficulty(&jedi), 11);
        jedi.feats = vec![FeatId::FORCE_FOCUS, FeatId::ADVANCED_FORCE_FOCUS, FeatId::MASTER_FORCE_FOCUS];
        assert_eq!(difficulty(&jedi), 15);
        jedi.classes[0].drained = 1;
        assert_eq!(difficulty(&jedi), 14);
    }

    #[test]
    fn in_k2_a_scream_is_hard_to_resist() {
        let mut jedi = with(sheet(MYSTIC, 3), Ability::Wisdom, 14);
        jedi.feats = vec![FeatId::FORCE_FOCUS];
        let difficulty = |power| check_k2(&jedi, &[], &[], |jedi| jedi.power_difficulty(power));
        assert_eq!([None, Some(PowerId(160)), Some(PowerId(162))].map(difficulty), [12, 17, 12]);
        jedi.feats.push(FeatId::ADVANCED_FORCE_FOCUS);
        assert_eq!(check_k2(&jedi, &[], &[], |jedi| jedi.power_difficulty(None)), 13);
    }

    #[test]
    fn in_k2_only_wisdom_gives_force_points() {
        let mut jedi = with(with(sheet(MYSTIC, 2), Ability::Wisdom, 14), Ability::Charisma, 18);
        jedi.bonus_force_points = 5;
        assert_eq!(check_k2(&jedi, &[], &[], |jedi| jedi.max_force_points()), 25, "twice 8 and 2, and 5 from scripts");
        jedi.bonus_force_points = -30;
        assert_eq!(check_k2(&jedi, &[], &[], |jedi| jedi.max_force_points()), 0);
        jedi.growth = Growth::Total { hit_points: 0, force_points: 10 };
        jedi.bonus_force_points = 0;
        assert_eq!(check_k2(&jedi, &[], &[], |jedi| jedi.starting_points(0, 4).1), 8);
    }

    #[test]
    fn in_k2_a_veteran_has_more_hit_points() {
        let points = |sheet: &Sheet| check_k2(sheet, &[], &[], |it| it.max_hit_points());
        let mut hero = sheet(FIGHTER, 2);
        hero.feats = vec![FeatId::WAR_VETERAN, FeatId::WOOKIEE_TOUGHNESS_3];
        assert_eq!(points(&hero), 45, "the player only gets the veteran's 25, once");
        hero.growth = Growth::Total { hit_points: 20, force_points: 0 };
        assert_eq!(points(&hero), 78, "others get 25 and 4 for each level");
    }

    #[test]
    fn a_creature_of_k2_grows_with_the_player() {
        let rules = k2_rules();
        let (mut sheet, equipment) = (with(sheet(FIGHTER, 3), Ability::Constitution, 12), Equipment::default());
        sheet.growth = Growth::Total { hit_points: 10, force_points: 0 };
        let scaling = Scaling { level: 4, attack: 9, defence: 6, saves: 8, ..Scaling::NONE };
        let strong = Creature { scaling, ..creature(&rules, &sheet, &equipment, &[]) };
        assert_eq!((strong.level(), strong.max_hit_points()), (7, 17), "one for each of the 7 levels");
        assert_eq!((strong.base_attack(), strong.defence().total()), (12, 16));
        assert_eq!(strong.base_save(Save::Will), 9);
        assert_eq!(strong.power_difficulty(None), 12);
        let weak = Creature { scaling: Scaling { level: -5, ..Scaling::NONE }, ..strong };
        assert_eq!(weak.level(), 1);
    }

    #[test]
    fn in_k2_it_takes_a_feat_to_fence() {
        let mut quick = with(with(sheet(FIGHTER, 1), Ability::Dexterity, 18), Ability::Strength, 12);
        let ability = |sheet: &Sheet, base| {
            check_k2(sheet, &[(Slot::RightWeapon, base)], &[], |it| it.attack_bonus(Strike::MainHand, None).ability)
        };
        let (sword, saber) = (0, 8);
        assert_eq!([ability(&quick, saber), ability(&quick, sword)], [1, 1]);
        quick.feats = vec![FeatId::FINESSE_LIGHTSABERS];
        assert_eq!([ability(&quick, saber), ability(&quick, sword)], [4, 1]);
        quick.feats = vec![FeatId::FINESSE_MELEE_WEAPONS];
        assert_eq!([ability(&quick, saber), ability(&quick, sword)], [4, 4], "a lightsaber is a blade too");
        quick.abilities[Ability::Strength] = 20;
        assert_eq!(ability(&quick, sword), 5, "strength stays when it is better");
    }

    #[test]
    fn feats_of_k2_for_weapons_go_further() {
        let bonus = |feats: &[u16], worn: &[(Slot, u16)], strike| {
            let sheet = Sheet { feats: feats.iter().copied().map(FeatId).collect(), ..sheet(FIGHTER, 1) };
            check_k2(&sheet, worn, &[], |it| it.attack_bonus(strike, None))
        };
        let (saber, pistol) = ([(Slot::RightWeapon, 8)], [(Slot::RightWeapon, 4)]);
        assert_eq!([&[156][..], &[156, 157, 158]].map(|feats| bonus(feats, &saber, Strike::MainHand).focus), [1, 3]);
        assert_eq!(bonus(&[156], &pistol, Strike::MainHand).focus, 0);
        assert_eq!([&pistol, &saber].map(|worn| bonus(&[126, 127, 128], worn, Strike::MainHand).targeting), [3, 0]);
        let two = [(Slot::RightWeapon, 0), (Slot::LeftWeapon, 0)];
        let penalties =
            |feats: &[u16]| [Strike::MainHand, Strike::OffHand].map(|strike| bonus(feats, &two, strike).two_weapons);
        assert_eq!([penalties(&[159]), penalties(&[159, 160])], [[-5, -10], [-4, -10]]);
        assert_eq!(penalties(&[159, 160, 161]), [-4, -9]);
    }

    #[test]
    fn in_k2_bare_hands_can_duel() {
        let mut fighter = sheet(FIGHTER, 1);
        fighter.feats = vec![FeatId::DUELING];
        let duels = |worn: &[(Slot, u16)]| check_k2(&fighter, worn, &[], |it| it.defence().feat);
        assert_eq!([duels(&[]), duels(&[(Slot::RightWeapon, 0)]), duels(&[(Slot::RightWeapon, 5)])], [1, 1, 0]);
        assert_eq!(duels(&[(Slot::LeftWeapon, 0)]), 0);
    }

    #[test]
    fn in_k2_a_creature_can_only_defend_itself() {
        let defence = |sheet: &Sheet, is_in_total_defence| {
            check_k2(sheet, &[], &[], |it| {
                let it = Creature { is_in_total_defence, ..it };
                it.defence_against(&it, &attack(Sight::Seen)).total()
            })
        };
        let mut rogue = sheet(2, 4);
        assert_eq!([defence(&rogue, false), defence(&rogue, true)], [10, 16]);
        rogue.classes[0].drained = 1;
        assert_eq!(defence(&rogue, true), 14, "6 only from the fourth level");
        assert_eq!(defence(&sheet(FIGHTER, 5), true), 14);
        rogue.classes = vec![rogue.classes[0].clone(); 2];
        rogue.classes.push(ClassLevels { drained: 0, ..rogue.classes[0].clone() });
        assert_eq!(defence(&rogue, true), 14, "the third class doesn't count");
    }

    #[test]
    fn who_foresees_a_fight_needs_no_armor() {
        let mut jedi = with(sheet(MYSTIC, 1), Ability::Wisdom, 16);
        let gain = |jedi: &Sheet, worn: &[(Slot, u16)]| {
            check_k2(jedi, worn, &[], |it| it.defence_against(&it, &attack(Sight::Seen)).precognition)
        };
        assert_eq!(gain(&jedi, &[]), 0);
        jedi.classes[0].powers = vec![PowerId::BATTLE_PRECOGNITION];
        let (armor, robe) = ([(Slot::Body, 1)], [(Slot::Body, 3)]);
        assert_eq!([gain(&jedi, &[]), gain(&jedi, &robe), gain(&jedi, &armor)], [3, 3, 0]);
        jedi.abilities[Ability::Wisdom] = 6;
        assert_eq!(gain(&jedi, &[]), 0, "no harm from a dull mind");
    }

    #[test]
    fn an_armor_of_k2_can_leave_more_dexterity() {
        let (rules, quick) = (k2_rules(), with(sheet(FIGHTER, 1), Ability::Dexterity, 20));
        let dexterity = |properties: &[Property]| {
            let mut equipment = Equipment::default();
            equipment.put(Slot::Body, item(1, 1, properties));
            creature(&rules, &quick, &equipment, &[]).defence().dexterity
        };
        assert_eq!([dexterity(&[]), dexterity(&[Property::MoreDexterity(1)])], [3, 4]);
        assert_eq!(dexterity(&[Property::MoreDexterity(1), Property::MoreDexterity(4)]), 5, "all there is");
    }

    #[test]
    fn the_force_hides_who_never_learned_to_sneak() {
        let mut jedi = with(sheet(MYSTIC, 1), Ability::Dexterity, 14);
        let look = |jedi: &Sheet| {
            check_k2(jedi, &[], &[], |it| (it.can_use_skill(Skill::Stealth), it.skill(Skill::Stealth, None)))
        };
        assert_eq!(look(&jedi), (false, 0));
        jedi.feats = vec![FeatId::PERSONAL_CLOAKING_SHIELD];
        assert_eq!(look(&jedi), (true, 0));
        jedi.feats.clear();
        let mut knowing = |powers: &[u16]| {
            jedi.classes[0].powers = powers.iter().copied().map(PowerId).collect();
            look(&jedi)
        };
        assert_eq!([knowing(&[156]), knowing(&[156, 157])], [(true, 3), (true, 7)]);
        assert_eq!(knowing(&[156, 157, 158]), (true, 11), "it counts as one rank");
    }

    #[test]
    fn who_is_badly_hurt_holds_on() {
        let mut fighter = sheet(FIGHTER, 2);
        fighter.feats = vec![FeatId::SURVIVAL];
        let save = |hit_points| {
            check_k2(&fighter, &[], &[], |it| Creature { hit_points, ..it }.save(Save::Reflex, None, None))
        };
        assert_eq!([None, Some(20), Some(10), Some(9), Some(8), Some(7)].map(save), [0, 0, 0, 1, 1, 2]);
        assert_eq!([Some(2), Some(1), Some(0), Some(-1)].map(save), [4, 5, 5, 0]);
    }

    #[test]
    fn effects_can_do_more_in_k2() {
        let sheet = sheet(FIGHTER, 1);
        let effects = |change| {
            let up = move |item| Effect {
                kind: EffectKind::Ability { change, ability: Ability::Strength, amount: 25 },
                source: Source { item: Some(crate::ItemKey(item)), spell: None },
            };
            [1, 2, 3, 4].map(up)
        };
        let score = |effects: &[Effect]| {
            let strength = |it: Creature| it.score(Ability::Strength);
            (check(&sheet, &[], effects, strength), check_k2(&sheet, &[], effects, strength))
        };
        assert_eq!(score(&effects(Change::Increase)), (30, 70));
    }

    #[test]
    fn items_can_lend_a_feat() {
        let rules = rules();
        let band = item(1, 6, &[Property::BonusFeat(FeatId::CONDITIONING)]);
        let effects = rules.worn_effects(&band, Slot::RightArm);
        let fighter = sheet(FIGHTER, 1);
        let look = |effects: &[Effect]| {
            check(&fighter, &[], effects, |it| (it.has_feat(FeatId::CONDITIONING), it.base_save(Save::Will)))
        };
        assert_eq!([look(&[]), look(&effects)], [(false, 0), (true, 1)]);
    }

    #[test]
    fn sneak_attacks_use_the_best_feat() {
        let mut rogue = sheet(2, 1);
        assert_eq!(check(&rogue, &[], &[], |it| it.sneak_attack_dice()), 0);
        rogue.feats = vec![FeatId(60), FeatId(61), FeatId(69)];
        assert_eq!(check(&rogue, &[], &[], |it| it.sneak_attack_dice()), 10);
    }
}
