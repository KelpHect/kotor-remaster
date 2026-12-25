use crate::bonus::{ability_bonus, attack_bonus, save_bonus, skill_bonus};
use crate::damage::shown_damage;
use crate::{
    Ability, BaseItem, Change, DamageTypes, Danger, DefenceBonus, Effect, EffectKind, Equipment, FeatId, Form, Growth,
    Immunity, Item, LevelDice, Opponent, Race, Rules, Save, Sheet, Skill, Slot, Strike, Wield, is_immune, modifier,
};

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
    /// Whether it can't defend itself, because it is stunned, paralysed, asleep or dying.
    pub is_helpless: bool,
    pub is_blind: bool,
    /// The form it has taken on, which only K2 has.
    pub form: Option<Form>,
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Defence {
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
}

impl Defence {
    /// What an attack has to reach.
    pub fn total(self) -> i32 {
        let parts = [self.class, self.natural, self.armor, self.shield, self.dexterity, self.dodge, self.deflection];
        10 + parts.iter().sum::<i32>() + self.feat + self.helpless
    }
}

/// What a creature adds to an attack roll, with every part it is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AttackBonus {
    pub base: i32,
    /// The penalty for fighting with two weapons, after what feats give back.
    pub two_weapons: i32,
    /// Strength, or dexterity for ranged weapons and light hands on lightsabers.
    pub ability: i32,
    pub focus: i32,
    pub dueling: i32,
    pub effects: i32,
}

impl AttackBonus {
    /// What comes to the roll.
    pub fn total(self) -> i32 {
        self.base + self.two_weapons + self.ability + self.focus + self.dueling + self.effects
    }
}

impl<'a> Creature<'a> {
    /// A creature of human size that can see and move, without a form.
    pub fn new(rules: &'a Rules, sheet: &'a Sheet, equipment: &'a Equipment, effects: &'a [Effect]) -> Self {
        Self { rules, sheet, equipment, effects, size: 3, is_helpless: false, is_blind: false, form: None }
    }

    /// The form that works: one for lightsabers needs one in the right hand. K2 0x005763e0.
    pub fn active_form(&self) -> Option<Form> {
        let saber = self.equipment.get(Slot::RightWeapon).is_some_and(|item| item.base.is_lightsaber());
        self.form.filter(|form| saber || !form.needs_lightsaber())
    }

    /// Whether it has `feat`, learned or from an item. K1 0x005a6630.
    pub fn has_feat(&self, feat: FeatId) -> bool {
        self.sheet.feats.contains(&feat) || self.effects.iter().any(|effect| effect.kind == EffectKind::BonusFeat(feat))
    }

    /// The best of three feats that build on each other: 3, 2, 1 or 0 for none.
    fn feat_rank(&self, line: [FeatId; 3]) -> i32 {
        (1..=3).rev().find(|rank| self.has_feat(line[rank - 1])).unwrap_or(0) as i32
    }

    /// The score of an ability, which is never below 3. K1 0x005a6190.
    pub fn score(&self, ability: Ability) -> i32 {
        let race = self.rules.race_adjustment(self.sheet.race, ability);
        (i32::from(self.sheet.abilities[ability]) + race + ability_bonus(self.effects, ability)).max(3)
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

    /// The bonus to attack rolls from its classes. K1 0x005a60d0.
    pub fn base_attack(&self) -> i32 {
        self.rules.base_attack(self.sheet)
    }

    /// The item in `slot` and its kind.
    fn worn(&self, slot: Slot) -> Option<(&'a Item, &'a BaseItem)> {
        let item = self.equipment.get(slot)?;
        Some((item, self.rules.base_item(item.base)?))
    }

    /// The most hit points it can have. K1 0x004ed310.
    pub fn max_hit_points(&self) -> i32 {
        let constitution = self.modifier(Ability::Constitution);
        let level = i32::from(self.sheet.level());
        // Improved toughness, between the two, takes damage off instead.
        let toughness =
            if self.has_feat(FeatId::MASTER_TOUGHNESS) { 2 } else { i32::from(self.has_feat(FeatId::TOUGHNESS)) };
        match &self.sheet.growth {
            Growth::Levels(levels) => {
                levels.iter().map(|dice| (i32::from(dice.hit_die) + constitution).max(1) + toughness).sum()
            }
            Growth::Total { hit_points, .. } => {
                let toughness = toughness + if self.has_feat(FeatId::WOOKIEE_TOUGHNESS) { 2 } else { 0 };
                (hit_points + constitution * level).max(level) + toughness * level
            }
        }
    }

    /// The most Force points it can have. K1 0x004fd490.
    pub fn max_force_points(&self) -> i32 {
        if self.sheet.race == Race::DROID {
            return 0;
        }
        let uses_force = |class| self.rules.class(class).is_some_and(|class| class.uses_force);
        let abilities = self.modifier(Ability::Wisdom) + self.modifier(Ability::Charisma);
        let mut extra = if self.has_feat(FeatId::FORCE_SENSITIVE) { 40 } else { 0 };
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
                levels.map(|dice| (i32::from(dice.force_die) + abilities).max(1)).sum::<i32>() + extra
            }
            Growth::Total { force_points, .. } => {
                if !self.sheet.classes.iter().any(|entry| uses_force(entry.class)) {
                    return 0;
                }
                let level = i32::from(self.sheet.level());
                (force_points + abilities * level + extra).max(level)
            }
        }
    }

    /// The hit points and Force points that it has when it is made, from those that its template or a saved game names.
    /// These leave out what abilities and feats give. K1 0x005afce0.
    pub fn starting_points(&self, hit_points: i32, force_points: i32) -> (i32, i32) {
        let level = i32::from(self.sheet.level());
        let hit_bonus = self.modifier(Ability::Constitution) * level;
        let force_bonus = (self.modifier(Ability::Wisdom) + self.modifier(Ability::Charisma)) * level;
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

    /// Its defence as the character sheet shows it. K1 0x004ed1d0.
    pub fn defence(&self) -> Defence {
        self.defence_with(DefenceBonus::new(self.effects), Sight::Seen)
    }

    /// Its defence against one attack. K1 0x005ad0e0.
    pub fn defence_against(&self, attacker: Opponent, attack: DamageTypes, sight: Sight) -> Defence {
        let mut bonus = DefenceBonus::versus(self.effects, attacker, attack);
        if sight != Sight::Seen {
            // Effects against some opponents still count for a creature that doesn't see them.
            bonus.dodge -= DefenceBonus::new(self.effects).dodge;
        }
        self.defence_with(bonus, sight)
    }

    fn defence_with(&self, bonus: DefenceBonus, sight: Sight) -> Defence {
        let body = self.worn(Slot::Body).map(|(_, base)| base);
        let limit = body.and_then(|body| body.max_dexterity);
        let dexterity = limit.map_or(self.dexterity(), |limit| self.dexterity().min(limit.into()));
        Defence {
            class: self.rules.by_class(self.sheet, |class, level| class.defence_bonus(level)),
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
        }
    }

    /// The bonus for fighting with one weapon and an empty left hand, which counts for attack and defence. K1 0x005a9f50.
    fn dueling(&self) -> i32 {
        let one_handed = |base: &BaseItem| matches!(base.wield, Some(Wield::OneHanded | Wield::Pistol));
        let right = self.worn(Slot::RightWeapon).is_some_and(|(_, base)| one_handed(base));
        if right && self.equipment.get(Slot::LeftWeapon).is_none() {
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

    /// What it adds to an attack roll. Without an `opponent` effects against some opponents are left out. K1 0x005a7ea0,
    /// and 0x005a7770 for the numbers on the screens.
    pub fn attack_bonus(&self, strike: Strike, opponent: Option<Opponent>) -> AttackBonus {
        let weapon = self.weapon(strike);
        let focus = weapon.and_then(|(_, base)| base.focus_feat).is_some_and(|feat| self.has_feat(feat));
        AttackBonus {
            base: self.base_attack(),
            two_weapons: self.two_weapon_penalty(strike),
            ability: self.attack_ability(weapon),
            focus: focus.into(),
            dueling: self.dueling(),
            effects: attack_bonus(self.effects, strike, opponent),
        }
    }

    /// K1 0x005a54f0.
    fn attack_ability(&self, weapon: Option<(&Item, &BaseItem)>) -> i32 {
        let (strength, dexterity) = (self.modifier(Ability::Strength), self.dexterity());
        match weapon {
            Some((_, base)) if base.is_ranged => dexterity,
            Some((item, _)) if item.base.is_lightsaber() => strength.max(dexterity),
            _ => strength,
        }
    }

    /// K1 0x005a7ea0.
    fn two_weapon_penalty(&self, strike: Strike) -> i32 {
        let other = self.worn(Slot::LeftWeapon).or_else(|| {
            // The other end of a staff is a weapon of its own.
            self.worn(Slot::RightWeapon).filter(|(_, base)| base.wield == Some(Wield::TwoHanded))
        });
        let Some((_, other)) = other else { return 0 };
        let rank = self.feat_rank([
            FeatId::TWO_WEAPON_FIGHTING,
            FeatId::ADVANCED_TWO_WEAPON_FIGHTING,
            FeatId::MASTER_TWO_WEAPON_FIGHTING,
        ]);
        match strike {
            Strike::MainHand if other.is_weapon => {
                // Only a weapon one size smaller is light. A stun baton is two sizes smaller. K1 0x004ed190.
                let is_light = other.size + 1 == self.size || other.wield == Some(Wield::TwoHanded);
                let penalty = if is_light { -4 } else { -6 };
                // The first of the feats does nothing for the main hand.
                penalty + [0, 0, 2, 4][rank as usize]
            }
            Strike::OffHand => [-10, -6, -4, -2][rank as usize],
            _ => 0,
        }
    }

    /// The least and the most damage of a weapon, as the screens show them. K1 0x005a9e10.
    pub fn damage_range(&self, strike: Strike) -> (i32, i32) {
        let strength = self.modifier(Ability::Strength);
        let (mut low, mut high) = match self.weapon(strike).filter(|(_, base)| !base.is_worn_on_hands()) {
            Some((_, base)) => {
                let dice = i32::from(base.damage_dice);
                let bonus = if base.is_ranged { 0 } else { strength } + self.specialization(base);
                (dice + bonus, dice * i32::from(base.damage_die) + bonus)
            }
            None => (1 + strength, i32::from(self.unarmed_die()) + strength),
        };
        let effects = shown_damage(self.effects, strike);
        low += effects.0;
        high += effects.1;
        (low.max(1), high.max(1))
    }

    /// The die of a blow with bare hands: small creatures do more. K1 0x005a4d60.
    pub fn unarmed_die(&self) -> u8 {
        if self.size < 3 { 2 } else { 1 }
    }

    /// What a feat for the kind of weapon adds to its damage. K1 0x005a67d0.
    pub(crate) fn specialization(&self, base: &BaseItem) -> i32 {
        if base.specialization_feat.is_some_and(|feat| self.has_feat(feat)) { 2 } else { 0 }
    }

    /// How many dice of six a sneak attack adds. K1 0x005a9050.
    pub fn sneak_attack_dice(&self) -> u8 {
        let has = |dice: &u8| self.has_feat(FeatId(FeatId::SNEAK_ATTACK_1.0 + u16::from(*dice) - 1));
        (1..=10).rev().find(has).unwrap_or(0)
    }

    /// What it adds to a saving throw without its effects. K1 0x005ab810 and 0x005aa1b0.
    pub fn base_save(&self, save: Save) -> i32 {
        let ability = match save {
            Save::Fortitude => self.modifier(Ability::Constitution),
            Save::Reflex => self.dexterity(),
            Save::Will => self.modifier(Ability::Wisdom),
        };
        let conditioning =
            self.feat_rank([FeatId::CONDITIONING, FeatId::IMPROVED_CONDITIONING, FeatId::MASTER_CONDITIONING]);
        let class = self.rules.by_class(self.sheet, |class, level| class.save_bonus(save, level));
        class + conditioning + ability + self.sheet.save_bonuses.get(save)
    }

    /// What it adds to a saving throw against `danger` from `opponent`.
    pub fn save(&self, save: Save, danger: Option<Danger>, opponent: Option<Opponent>) -> i32 {
        self.base_save(save) + save_bonus(self.effects, save, danger, opponent)
    }

    /// Its value in a skill. Nothing without a rank in a skill that needs one. K1 0x005aa570.
    pub fn skill(&self, skill: Skill, opponent: Option<Opponent>) -> i32 {
        let rule = self.rules.skill(skill);
        let rank = i32::from(self.sheet.skills.get(skill));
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
        let total = rank + skill_bonus(self.effects, skill, opponent) + ability + blindness + self.feat_rank(line);
        total.clamp(-127, 127)
    }

    /// Whether it can use a skill at all. Some need a rank. K1 0x005af880.
    pub fn can_use_skill(&self, skill: Skill) -> bool {
        self.rules.skill(skill).untrained || self.sheet.skills.get(skill) > 0
    }

    /// What others have to reach to resist its Force powers. K1 0x004ef6e0.
    pub fn power_difficulty(&self) -> i32 {
        let focus = [FeatId::FORCE_FOCUS, FeatId::ADVANCED_FORCE_FOCUS, FeatId::MASTER_FORCE_FOCUS];
        let abilities = self.modifier(Ability::Wisdom) + self.modifier(Ability::Charisma);
        i32::from(self.sheet.level_after_drain()) + abilities + 5 + [0, 1, 2, 4][self.feat_rank(focus) as usize]
    }

    /// Whether it is immune to `danger` from `opponent`.
    pub fn is_immune(&self, danger: Immunity, opponent: Option<Opponent>) -> bool {
        is_immune(self.effects, danger, opponent)
    }

    /// What it adds to a roll to deflect a bolt, after the feats: its base attack and its effects. Both kinds of effects
    /// add, also the one that is meant to take away. K1 0x005b8e50.
    pub fn deflection_bonus(&self) -> i32 {
        let effects = self.effects.iter().map(|effect| match effect.kind {
            EffectKind::BoltDeflection { change: Change::Increase | Change::Decrease, amount } => amount,
            _ => 0,
        });
        let feats = [FeatId::JEDI_DEFENSE, FeatId::ADVANCED_JEDI_DEFENSE, FeatId::MASTER_JEDI_DEFENSE];
        self.base_attack() + [0, 0, 3, 6][self.feat_rank(feats) as usize] + effects.sum::<i32>()
    }

    /// What it is for the effects of others.
    pub fn as_opponent(&self) -> Opponent {
        Opponent { race: self.sheet.race, alignment: self.sheet.alignment.group() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, item, rules, sheet};
    use crate::{Alignment, ClassId, ClassLevels, LevelDice, Property, SaveBonuses, SkillRanks, Source, Versus};

    const FIGHTER: u8 = 0;
    const MYSTIC: u8 = 3;

    /// What the checks in here look at, for someone of human size who can move and see.
    fn check<T>(sheet: &Sheet, worn: &[(Slot, u16)], effects: &[Effect], look: impl FnOnce(Creature) -> T) -> T {
        let mut equipment = Equipment::default();
        for (slot, base) in worn {
            equipment.put(*slot, item(*slot as u32, *base, &[]));
        }
        look(creature(&rules(), sheet, &equipment, effects))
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
            let attacker = Opponent { race: Race::HUMAN, alignment: Alignment::NEUTRAL.group() };
            let effects = [dodge(race)];
            [Sight::Seen, Sight::Unnoticed, Sight::Invisible].map(|sight| {
                check(&sheet, &[], &effects, |it| it.defence_against(attacker, DamageTypes::SLASHING, sight).total())
            })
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
                [Strike::MainHand, Strike::OffHand, Strike::ExtraMainHand]
                    .map(|strike| it.attack_bonus(strike, None).two_weapons)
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
        let difficulty = |jedi: &Sheet| check(jedi, &[], &[], |jedi| jedi.power_difficulty());
        assert_eq!(difficulty(&jedi), 11);
        jedi.feats = vec![FeatId::FORCE_FOCUS, FeatId::ADVANCED_FORCE_FOCUS, FeatId::MASTER_FORCE_FOCUS];
        assert_eq!(difficulty(&jedi), 15);
        jedi.classes[0].drained = 1;
        assert_eq!(difficulty(&jedi), 14);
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
