use crate::class::Class;
use crate::sheet::LevelDice;
use crate::{
    Ability, ClassId, Creature, Feat, FeatGain, FeatId, FeatOffer, Growth, Power, PowerId, PowerKind, Race, Rules,
    Sheet, Skill, modifier,
};

impl Rules {
    /// Whether someone has the experience for another level. K1 0x005a6810.
    pub fn can_level_up(&self, sheet: &Sheet) -> bool {
        let level = sheet.level();
        level < self.max_level() && sheet.experience >= self.experience_after(level)
    }

    /// The bonus to attack rolls from classes. K1 0x005a60d0.
    pub(crate) fn base_attack(&self, sheet: &Sheet) -> i32 {
        self.by_class(sheet, |class, level| class.attack_bonus(level))
    }

    /// The sum of what each class gives at its level.
    pub(crate) fn by_class(&self, sheet: &Sheet, value: impl Fn(&Class, u8) -> i32) -> i32 {
        sheet.classes.iter().filter_map(|entry| Some(value(self.class(entry.class)?, entry.level))).sum()
    }

    /// Whether someone has everything that `feat` asks for, except for the level.
    fn is_ready_for(&self, sheet: &Sheet, feat: &Feat) -> bool {
        let has = |feat: &FeatId| sheet.feats.contains(feat);
        i32::from(feat.min_attack_bonus) <= self.base_attack(sheet)
            && Ability::ALL.into_iter().all(|ability| feat.min_abilities[ability] <= sheet.abilities[ability])
            && feat.prerequisites.iter().all(has)
            && (feat.alternatives.is_empty() || feat.alternatives.iter().any(has))
    }

    /// Whether `class` can learn `power` at the character level `level`. K1 0x00649b50 and 0x005ac8f0.
    fn is_open_to(power: &Power, class: ClassId, level: u8) -> bool {
        power.kind == PowerKind::Force && power.min_level(class).is_some_and(|needed| needed <= level)
    }

    /// Whether the skill is recommended to someone. Those who follow the player leave some out. K1 0x006491a0.
    fn suits(&self, sheet: &Sheet, skill: Skill) -> bool {
        let rule = self.skill(skill);
        sheet.is_player() || rule.companions && (sheet.race != Race::DROID || rule.droids)
    }
}

/// The skill points of a level. The first level gives four times as many. K1 0x00648a00.
fn skill_point_gain(class: &Class, intelligence: i32, is_first: bool) -> u16 {
    let base = i32::from(class.skill_points);
    let points = if is_first { 4 * (base / 2 + intelligence).max(1) } else { ((base + intelligence) / 2).max(1) };
    points as u16
}

/// Whether a level that gives `gain` has room for all of these feats. K1 0x0064a4c0.
fn has_room(class: &Class, gain: FeatGain, feats: impl IntoIterator<Item = FeatId>) -> bool {
    let (mut normal, mut bonus, mut either) = (0, 0, 0);
    for feat in feats {
        match class.feat(feat).map(|entry| entry.offer) {
            Some(FeatOffer::Normal) => normal += 1,
            Some(FeatOffer::Bonus) => bonus += 1,
            Some(FeatOffer::NormalOrBonus) => either += 1,
            Some(FeatOffer::Granted(_)) | None => return false,
        }
    }
    normal <= gain.normal && bonus <= gain.bonus && normal + bonus + either <= gain.normal + gain.bonus
}

/// The next level of a character while a player makes the choices. The first level of a new character is one, too.
///
/// The original asks for the ability first, because skill points and feats depend on it. So another ability takes all later
/// choices back.
#[derive(Clone, Debug)]
pub struct LevelUp<'a> {
    rules: &'a Rules,
    class: &'a Class,
    /// The character at the new level with everything that comes by itself.
    start: Sheet,
    /// The same with the choices.
    sheet: Sheet,
    feats: Vec<FeatId>,
    powers: Vec<PowerId>,
}

impl<'a> LevelUp<'a> {
    /// The next level in the last class of `sheet`. `None` when there is none. This doesn't ask for experience; see
    /// [`Rules::can_level_up`].
    pub fn new(rules: &'a Rules, sheet: &Sheet) -> Option<Self> {
        let mut start = sheet.clone();
        let entry = start.classes.last_mut().filter(|_| sheet.level() < rules.max_level())?;
        let class = rules.class(entry.class)?;
        entry.level += 1;
        let class_level = entry.level;
        start.growth.add(LevelDice { hit_die: class.hit_die, force_die: class.force_die });
        class.granted_feats(class_level).for_each(|feat| start.learn(feat));
        let sheet = start.clone();
        let mut this = Self { rules, class, start, sheet, feats: vec![], powers: vec![] };
        this.choose_ability(None);
        Some(this)
    }

    /// The character with all choices so far.
    pub fn sheet(&self) -> &Sheet {
        &self.sheet
    }

    pub(crate) fn rules(&self) -> &'a Rules {
        self.rules
    }

    pub(crate) fn class(&self) -> &'a Class {
        self.class
    }

    /// The level in the class.
    fn class_level(&self) -> u8 {
        self.start.current_class().map_or(0, |entry| entry.level)
    }

    /// Whether an ability can be raised, which every fourth level allows. K1 0x006ee7d0.
    pub fn has_ability_point(&self) -> bool {
        self.start.level().is_multiple_of(4)
    }

    /// Raises one ability, or none. Takes back all other choices.
    pub fn choose_ability(&mut self, ability: Option<Ability>) {
        self.sheet = self.start.clone();
        self.feats.clear();
        self.powers.clear();
        if let Some(ability) = ability.filter(|_| self.has_ability_point()) {
            self.sheet.abilities[ability] += 1;
        }
        // The original takes the score without items and effects here, unlike for those who level up by themselves.
        let intelligence = modifier(self.sheet.abilities[Ability::Intelligence].into());
        self.sheet.skill_points += skill_point_gain(self.class, intelligence, self.start.level() == 1);
    }

    /// The points that a rank in `skill` costs: 1 for a class skill of any class the character has, otherwise 2.
    pub fn skill_cost(&self, skill: Skill) -> u16 {
        let mut classes = self.sheet.classes.iter().filter_map(|entry| self.rules.class(entry.class));
        if classes.any(|class| class.skill(skill).class_skill) { 1 } else { 2 }
    }

    /// The highest rank in `skill` at this level. K1 0x00648d50.
    pub fn skill_limit(&self, skill: Skill) -> i8 {
        ((self.start.level() + 3) / self.skill_cost(skill) as u8) as i8
    }

    /// Buys a rank in `skill`. Returns whether that was possible.
    pub fn raise_skill(&mut self, skill: Skill) -> bool {
        let (cost, rank) = (self.skill_cost(skill), self.sheet.skills.get(skill));
        if rank >= self.skill_limit(skill) || self.sheet.skill_points < cost {
            return false;
        }
        self.sheet.skills.set(skill, rank + 1);
        self.sheet.skill_points -= cost;
        true
    }

    /// Gives back a rank that was bought at this level. Returns whether there was one.
    pub fn lower_skill(&mut self, skill: Skill) -> bool {
        let rank = self.sheet.skills.get(skill);
        if rank <= self.start.skills.get(skill) {
            return false;
        }
        self.sheet.skills.set(skill, rank - 1);
        self.sheet.skill_points += self.skill_cost(skill);
        true
    }

    /// Spends all points as the class recommends, anew. K1 0x006491a0.
    pub fn recommend_skills(&mut self) {
        for skill in Skill::ALL {
            while self.lower_skill(skill) {}
        }
        for skill in (1..=Skill::ALL.len() as u16).filter_map(|place| self.class.recommended_skill(place)) {
            if self.rules.suits(&self.sheet, skill) {
                while self.raise_skill(skill) {}
            }
        }
    }

    /// How many feats the level gives.
    pub fn feat_gain(&self) -> FeatGain {
        self.class.feat_gain(self.class_level())
    }

    /// The feats that were chosen.
    pub fn feats(&self) -> &[FeatId] {
        &self.feats
    }

    /// Whether `feat` can be chosen next to those that were chosen already. K1 0x0064a4c0.
    pub fn can_choose_feat(&self, feat: FeatId) -> bool {
        let feats = self.feats.iter().copied().chain([feat]);
        !self.sheet.feats.contains(&feat)
            && has_room(self.class, self.feat_gain(), feats)
            && self
                .rules
                .feat(feat)
                .is_some_and(|rule| rule.min_level <= self.sheet.level() && self.rules.is_ready_for(&self.sheet, rule))
    }

    /// Chooses `feat`. Returns whether that was possible.
    pub fn choose_feat(&mut self, feat: FeatId) -> bool {
        let can = self.can_choose_feat(feat);
        if can {
            self.feats.push(feat);
            self.sheet.feats.push(feat);
        }
        can
    }

    /// Takes the choice of `feat` back, and with it all feats that need it.
    pub fn drop_feat(&mut self, feat: FeatId) {
        self.sheet.feats.clone_from(&self.start.feats);
        for other in std::mem::take(&mut self.feats) {
            if other != feat {
                self.choose_feat(other);
            }
        }
    }

    /// Chooses all feats as the class recommends, anew. K1 0x0064a770.
    pub fn recommend_feats(&mut self) {
        self.feats.clear();
        self.sheet.feats.clone_from(&self.start.feats);
        for place in 1..=self.rules.feat_count() {
            if let Some(feat) = self.class.recommended_feat(place) {
                self.choose_feat(feat);
            }
        }
    }

    /// How many Force powers the level gives.
    pub fn power_gain(&self) -> u8 {
        self.class.power_gain(self.class_level())
    }

    /// The powers that were chosen.
    pub fn powers(&self) -> &[PowerId] {
        &self.powers
    }

    /// Whether `power` can be chosen next to those that were chosen already. K1 0x00649b50.
    pub fn can_choose_power(&self, power: PowerId) -> bool {
        let Some(entry) = self.sheet.current_class() else { return false };
        self.powers.len() < self.power_gain().into()
            && !entry.powers.contains(&power)
            && self.rules.power(power).is_some_and(|rule| {
                Rules::is_open_to(rule, entry.class, self.sheet.level())
                    && rule.prerequisites.iter().all(|needed| self.sheet.knows(*needed))
            })
    }

    /// Chooses `power`. Returns whether that was possible.
    pub fn choose_power(&mut self, power: PowerId) -> bool {
        let can = self.can_choose_power(power);
        if can {
            self.powers.push(power);
            self.sheet.learn_power(power);
        }
        can
    }

    /// Takes the choice of `power` back, and with it all powers that need it.
    pub fn drop_power(&mut self, power: PowerId) {
        for other in self.forget_powers() {
            if other != power {
                self.choose_power(other);
            }
        }
    }

    /// Chooses all powers as the game recommends to someone of this alignment, anew. K1 0x00649c30.
    pub fn recommend_powers(&mut self) {
        self.forget_powers();
        for place in 1..=self.rules.power_count() {
            if let Some(power) = self.rules.recommended_power(self.sheet.alignment.group(), place) {
                self.choose_power(power);
            }
        }
    }

    fn forget_powers(&mut self) -> Vec<PowerId> {
        self.sheet.classes.clone_from(&self.start.classes);
        std::mem::take(&mut self.powers)
    }

    /// Takes the level with the choices as they are.
    pub fn finish(self) -> Sheet {
        self.sheet
    }
}

impl Creature<'_> {
    /// Its sheet with all levels that its experience allows, chosen by the game. It has `force_points` now. K1 0x005b27e0.
    ///
    /// The original takes the level in the class where the player's own choice counts the character level: for the highest
    /// ranks, for the ability point and for the recommended feats.
    pub fn level_up_by_itself(&self, mut force_points: i32) -> Sheet {
        let mut sheet = self.sheet.clone();
        while self.rules.can_level_up(&sheet) {
            let Some(next) = Creature { sheet: &sheet, ..*self }.next_level(force_points) else { break };
            let force_before = Creature { sheet: &sheet, ..*self }.max_force_points();
            force_points += Creature { sheet: &next, ..*self }.max_force_points() - force_before;
            sheet = next;
        }
        sheet
    }

    fn next_level(&self, force_points: i32) -> Option<Sheet> {
        let (rules, before) = (self.rules, self.sheet);
        let entry = before.current_class()?;
        let class = rules.class(entry.class)?;
        let level = entry.level + 1;
        let mut after = before.clone();
        class.granted_feats(level).for_each(|feat| after.learn(feat));

        after.skill_points += skill_point_gain(class, self.modifier(Ability::Intelligence), level == 1);
        for skill in (1..=Skill::ALL.len() as u16).filter_map(|place| class.recommended_skill(place)) {
            let cost = if class.skill(skill).class_skill { 1 } else { 2 };
            let rank = after.skills.get(skill);
            let missing = i32::from((level + 3) / cost) - i32::from(rank);
            if missing > 0 && rules.suits(before, skill) {
                let ranks = missing.min(i32::from(after.skill_points) / i32::from(cost));
                after.skills.set(skill, rank + ranks as i8);
                after.skill_points -= ranks as u16 * u16::from(cost);
            }
        }

        let mut chosen = Vec::new();
        for feat in (1..=rules.feat_count()).filter_map(|place| class.recommended_feat(place)) {
            let fits = |rule: &Feat| rule.min_level <= level && rules.is_ready_for(&after, rule);
            if !after.feats.contains(&feat)
                && has_room(class, class.feat_gain(level), chosen.iter().copied().chain([feat]))
                && rules.feat(feat).is_some_and(fits)
            {
                chosen.push(feat);
                after.feats.push(feat);
            }
        }

        // The original means to choose two powers at the second level of a class, but it counts each of them twice and
        // stops after one. It asks for the character level before this one, and for the Force points to use the powers
        // that are needed for the new one.
        let power = (1..=rules.power_count()).find_map(|place| {
            let power = rules.recommended_power(before.alignment.group(), place)?;
            let rule = rules.power(power)?;
            let can_use = |needed: &PowerId| {
                let cost = rules.power(*needed).map(|rule| rule.cost_for(before.alignment, rules.force_costs()));
                before.knows(*needed) && cost.is_some_and(|cost| cost <= force_points)
            };
            let can = Rules::is_open_to(rule, entry.class, before.level())
                && !entry.powers.contains(&power)
                && rule.prerequisites.iter().all(can_use);
            can.then_some(power)
        });
        if let Some(power) = power.filter(|_| class.uses_force) {
            after.learn_power(power);
        }

        if level.is_multiple_of(4) {
            after.abilities[class.primary_ability] += 1;
        }
        after.growth.add(LevelDice { hit_die: class.hit_die, force_die: class.force_die });
        after.classes.last_mut()?.level = level;
        Some(after)
    }
}

impl Growth {
    /// Adds the dice of a level.
    fn add(&mut self, dice: LevelDice) {
        match self {
            Self::Levels(levels) => levels.push(dice),
            Self::Total { hit_points, force_points } => {
                *hit_points += i32::from(dice.hit_die);
                *force_points += i32::from(dice.force_die);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{creature, rules, sheet};
    use crate::{Abilities, Alignment, Effect, EffectKind, Equipment, SkillRanks, Source};

    const FIGHTER: u8 = 0;
    const ROGUE: u8 = 2;
    const MYSTIC: u8 = 3;
    const WEAPONS: FeatId = FeatId(1);
    const FOCUS: FeatId = FeatId(2);
    const MASTER: FeatId = FeatId(3);
    const HEAL: PowerId = PowerId(1);
    const CURE: PowerId = PowerId(2);
    const PUSH: PowerId = PowerId(3);
    const FEAR: PowerId = PowerId(5);

    fn with(mut sheet: Sheet, ability: Ability, score: u8) -> Sheet {
        sheet.abilities[ability] = score;
        sheet
    }

    fn new_character(class: u8, intelligence: u8) -> Sheet {
        with(Sheet::new(ClassId(class), Abilities::new([10; 6])), Ability::Intelligence, intelligence)
    }

    /// Someone who follows the player, with the experience for the next level.
    fn companion(class: u8, level: u8) -> Sheet {
        let experience = rules().experience_after(level);
        Sheet { growth: Growth::Total { hit_points: 20, force_points: 5 }, experience, ..sheet(class, level) }
    }

    /// The sheet after all levels that the experience allows, chosen by the game.
    fn grown(sheet: &Sheet, effects: &[Effect], force_points: i32) -> Sheet {
        creature(&rules(), sheet, &Equipment::default(), effects).level_up_by_itself(force_points)
    }

    #[test]
    fn a_level_brings_dice_and_the_feats_of_the_class() {
        let rules = rules();
        let first = LevelUp::new(&rules, &new_character(FIGHTER, 10)).expect("a first level").finish();
        assert_eq!((first.level(), &first.feats), (1, &vec![WEAPONS]));
        assert_eq!(first.growth, Growth::Levels(vec![LevelDice { hit_die: 10, force_die: 0 }]));
        let second = LevelUp::new(&rules, &companion(FIGHTER, 1)).expect("a second level").finish();
        assert_eq!((second.level(), second.feats), (2, vec![]), "the feat came with the first level");
        assert_eq!(second.growth, Growth::Total { hit_points: 30, force_points: 5 });
    }

    #[test]
    fn nobody_gets_beyond_the_last_level() {
        let rules = rules();
        assert!(LevelUp::new(&rules, &sheet(FIGHTER, 7)).is_some());
        assert!(LevelUp::new(&rules, &sheet(FIGHTER, 8)).is_none());
        let with = |level, experience| rules.can_level_up(&Sheet { experience, ..sheet(FIGHTER, level) });
        assert_eq!([with(1, 999), with(1, 1000), with(2, 1000), with(8, u32::MAX)], [false, true, false, false]);
    }

    #[test]
    fn skill_points_start_from_half_of_the_class_and_the_intelligence() {
        let rules = rules();
        let points = |sheet: &Sheet| LevelUp::new(&rules, sheet).expect("a level").sheet().skill_points;
        let first = |class, intelligence| points(&new_character(class, intelligence));
        assert_eq!([first(FIGHTER, 10), first(FIGHTER, 14), first(ROGUE, 10)], [4, 12, 16]);
        assert_eq!([first(FIGHTER, 6), first(ROGUE, 9)], [4, 12], "at least 1, four times");
        let second = |class, intelligence, skill_points| {
            points(&Sheet { skill_points, ..with(sheet(class, 1), Ability::Intelligence, intelligence) })
        };
        assert_eq!([second(ROGUE, 10, 0), second(ROGUE, 8, 0), second(FIGHTER, 6, 0)], [4, 3, 1]);
        assert_eq!(second(ROGUE, 10, 5), 9, "what was left over stays");
    }

    #[test]
    fn a_rank_costs_double_and_goes_half_as_high_outside_the_class() {
        let rules = rules();
        let mut level = LevelUp::new(&rules, &new_character(FIGHTER, 20)).expect("a level");
        assert_eq!(level.sheet().skill_points, 24);
        while level.raise_skill(Skill::Awareness) {}
        while level.raise_skill(Skill::Security) {}
        let ranks = |level: &LevelUp| [Skill::Awareness, Skill::Security].map(|skill| level.sheet().skills.get(skill));
        assert_eq!((ranks(&level), level.sheet().skill_points), ([4, 2], 16));
        assert!(level.lower_skill(Skill::Security));
        assert_eq!((ranks(&level), level.sheet().skill_points), ([4, 1], 18));
        assert!(level.lower_skill(Skill::Security) && !level.lower_skill(Skill::Security));
        let mut poor = LevelUp::new(&rules, &sheet(FIGHTER, 1)).expect("a level");
        assert_eq!(poor.sheet().skill_points, 1);
        assert!(!poor.raise_skill(Skill::Security), "one point is too little");
    }

    #[test]
    fn a_class_skill_of_one_class_is_one_for_the_character() {
        let rules = rules();
        let mut both = sheet(MYSTIC, 1);
        both.classes.extend(sheet(FIGHTER, 1).classes);
        let level = LevelUp::new(&rules, &both).expect("a level");
        assert_eq!(
            [Skill::Persuade, Skill::Demolitions, Skill::Security].map(|skill| level.skill_cost(skill)),
            [1, 1, 2]
        );
    }

    #[test]
    fn ranks_of_earlier_levels_stay() {
        let rules = rules();
        let ranks = SkillRanks::new([0, 0, 0, 2, 0, 0, 0, 0]);
        let mut level = LevelUp::new(&rules, &Sheet { skills: ranks, ..sheet(FIGHTER, 1) }).expect("a level");
        assert!(!level.lower_skill(Skill::Awareness));
        level.raise_skill(Skill::Awareness);
        level.recommend_skills();
        assert_eq!(level.sheet().skills, SkillRanks::new([0, 0, 0, 2, 0, 0, 0, 1]), "treat injury comes first");
    }

    #[test]
    fn every_fourth_level_raises_an_ability_that_counts_at_once() {
        let rules = rules();
        let mut fourth = LevelUp::new(&rules, &with(sheet(ROGUE, 3), Ability::Intelligence, 11)).expect("a level");
        assert!(fourth.has_ability_point());
        assert_eq!(fourth.sheet().skill_points, 4);
        fourth.raise_skill(Skill::Awareness);
        fourth.choose_ability(Some(Ability::Intelligence));
        let sheet = fourth.sheet();
        assert_eq!((sheet.abilities[Ability::Intelligence], sheet.skill_points), (12, 4), "9 halves are 4");
        assert_eq!(sheet.skills.get(Skill::Awareness), 0, "the later steps start again");
        fourth.choose_ability(Some(Ability::Strength));
        assert_eq!([Ability::Intelligence, Ability::Strength].map(|it| fourth.sheet().abilities[it]), [11, 11]);
        let mut third = LevelUp::new(&rules, &companion(ROGUE, 2)).expect("a level");
        third.choose_ability(Some(Ability::Strength));
        assert_eq!(third.sheet().abilities[Ability::Strength], 10);
    }

    #[test]
    fn a_feat_asks_for_others_a_level_and_scores() {
        let rules = rules();
        let next = |from: &Sheet| LevelUp::new(&rules, from).expect("a level");
        let mut start = with(sheet(FIGHTER, 1), Ability::Dexterity, 13);
        assert!(!next(&start).can_choose_feat(FOCUS), "it needs the first feat");
        start.feats = vec![WEAPONS];
        assert!(next(&start).can_choose_feat(FOCUS));
        assert!(!next(&start).can_choose_feat(WEAPONS), "it is known already");
        start.feats = vec![WEAPONS, FOCUS, FeatId(4)];
        assert!(!next(&start).can_choose_feat(MASTER), "it needs the fourth level");
        start.classes[0].level = 3;
        assert_eq!(next(&start).feat_gain(), FeatGain::default(), "the made-up table ends before that level");
        let ready = |sheet: &Sheet| rules.feat(MASTER).is_some_and(|feat| rules.is_ready_for(sheet, feat));
        assert!(ready(&start));
        assert!(!ready(&with(start.clone(), Ability::Dexterity, 12)));
        start.feats = vec![WEAPONS, FOCUS];
        assert!(!ready(&start), "one of the alternatives is missing");
    }

    #[test]
    fn there_is_room_for_as_many_feats_as_the_level_gives() {
        let rules = rules();
        let class = rules.class(ClassId(FIGHTER)).expect("a class");
        let gain = |normal, bonus| FeatGain { normal, bonus };
        assert!(has_room(class, gain(1, 0), [FOCUS]) && has_room(class, gain(0, 1), [FOCUS]));
        assert!(has_room(class, gain(1, 1), [FOCUS, MASTER]) && !has_room(class, gain(1, 0), [FOCUS, MASTER]));
        assert!(!has_room(class, gain(5, 5), [WEAPONS]), "it only comes by itself");
        assert!(!has_room(class, gain(5, 5), [FeatId(4)]), "the class doesn't have it");
        let mut level = LevelUp::new(&rules, &Sheet { feats: vec![WEAPONS], ..sheet(FIGHTER, 1) }).expect("a level");
        level.recommend_feats();
        assert_eq!((level.feats(), &level.sheet().feats), (&[FOCUS][..], &vec![WEAPONS, FOCUS]));
        level.drop_feat(FOCUS);
        assert_eq!((level.feats(), &level.sheet().feats), (&[][..], &vec![WEAPONS]));
    }

    #[test]
    fn powers_are_learned_in_the_class_that_gains_the_level() {
        let rules = rules();
        let mut level = LevelUp::new(&rules, &new_character(MYSTIC, 10)).expect("a level");
        assert_eq!(level.power_gain(), 2);
        assert!(!level.can_choose_power(CURE), "it needs the sixth level");
        assert!(!level.can_choose_power(PowerId(4)), "an ability of creatures");
        assert!(level.choose_power(PUSH) && !level.choose_power(PUSH) && level.choose_power(HEAL));
        level.drop_power(PUSH);
        assert_eq!((level.powers(), &level.sheet().classes[0].powers), (&[HEAL][..], &vec![HEAL]));
        level.choose_power(PUSH);
        let sheet = level.finish();
        assert!(
            LevelUp::new(&rules, &sheet).is_some_and(|next| next.power_gain() == 1 && !next.can_choose_power(PUSH))
        );
        let fighter = LevelUp::new(&rules, &new_character(FIGHTER, 10)).expect("a level");
        assert!(!fighter.can_choose_power(HEAL));
    }

    #[test]
    fn a_power_waits_for_the_ones_it_builds_on() {
        let rules = rules();
        let mut start = sheet(MYSTIC, 5);
        // The made-up table gives no powers at this level, so only the conditions are asked for here.
        let open = |sheet: &Sheet| {
            let cure = rules.power(CURE).expect("a power");
            Rules::is_open_to(cure, ClassId(MYSTIC), sheet.level())
        };
        assert!(!open(&start));
        start.classes[0].level = 6;
        assert!(open(&start) && !Rules::is_open_to(rules.power(CURE).expect("a power"), ClassId(FIGHTER), 6));
        let mut special = rules.power(HEAL).expect("a power").clone();
        special.kind = PowerKind::Special;
        assert!(!Rules::is_open_to(&special, ClassId(MYSTIC), 6), "only Force powers are learned");
    }

    #[test]
    fn recommended_powers_follow_the_alignment() {
        let rules = rules();
        let recommended = |alignment| {
            let mut start = Sheet { alignment: Alignment::new(alignment), ..sheet(MYSTIC, 1) };
            start.classes[0].powers = vec![HEAL];
            let mut level = LevelUp::new(&rules, &start).expect("a level");
            level.recommend_powers();
            level.powers().to_vec()
        };
        assert_eq!([recommended(50), recommended(20)], [[PUSH], [FEAR]]);
    }

    #[test]
    fn a_companion_takes_every_level_it_can() {
        let rogue = Sheet { experience: 3000, ..companion(ROGUE, 1) };
        let third = grown(&rogue, &[], 0);
        assert_eq!((third.level(), &third.growth), (3, &Growth::Total { hit_points: 32, force_points: 5 }));
        // Four points at each level: the first four go to treat injury, then two of them and two to awareness.
        assert_eq!((third.skills, third.skill_points), (SkillRanks::new([0, 0, 0, 2, 0, 0, 0, 6]), 0));
        assert_eq!(grown(&companion(ROGUE, 8), &[], 0).level(), 8);
    }

    #[test]
    fn a_companion_leaves_out_some_skills_and_counts_what_it_wears() {
        let droid = Sheet { race: Race::DROID, ..companion(FIGHTER, 1) };
        assert_eq!(grown(&droid, &[], 0).skills, SkillRanks::new([0, 0, 0, 1, 0, 0, 0, 0]), "droids don't heal");
        let kind = EffectKind::Ability { change: crate::Change::Increase, ability: Ability::Intelligence, amount: 20 };
        let clever = Effect { kind, source: Source::default() };
        // Six points. The class skills are full, the others cost two for each rank, up to two ranks.
        let full = Sheet { skills: SkillRanks::new([0, 5, 0, 5, 0, 0, 0, 5]), ..companion(FIGHTER, 1) };
        let grown = grown(&full, &[clever], 0);
        assert_eq!((grown.skills, grown.skill_points), (SkillRanks::new([0, 5, 0, 5, 0, 2, 1, 5]), 0));
    }

    #[test]
    fn a_companion_raises_the_ability_of_its_class_every_fourth_class_level() {
        let mut both = companion(FIGHTER, 3);
        assert_eq!(grown(&both, &[], 0).abilities[Ability::Strength], 11);
        both.classes[0].level = 2;
        both.classes.insert(0, sheet(ROGUE, 1).classes[0].clone());
        assert_eq!(grown(&both, &[], 0).abilities, Abilities::new([10; 6]), "the character's fourth level");
    }

    #[test]
    fn a_companion_takes_the_recommended_feat_and_one_power() {
        let fighter = Sheet { feats: vec![WEAPONS], ..companion(FIGHTER, 1) };
        assert_eq!(grown(&fighter, &[], 0).feats, [WEAPONS, FOCUS]);
        let mystic = grown(&companion(MYSTIC, 1), &[], 0);
        assert_eq!((mystic.classes[0].powers.as_slice(), &mystic.feats), (&[HEAL][..], &vec![FeatId(4)]));
    }

    #[test]
    fn a_companion_needs_the_force_points_for_the_powers_a_new_one_builds_on() {
        let mut mystic = companion(MYSTIC, 7);
        mystic.classes[0].powers = vec![HEAL, PUSH];
        let learned = |sheet: &Sheet, force_points| grown(sheet, &[], force_points).classes[0].powers.contains(&CURE);
        assert_eq!([learned(&mystic, 14), learned(&mystic, 15)], [false, true], "the second costs 15");
        mystic.classes[0].powers = vec![HEAL];
        assert!(!learned(&mystic, 100));
        let mut early = companion(MYSTIC, 5);
        early.classes[0].powers = vec![HEAL, PUSH];
        assert!(!learned(&early, 100), "the level before the new one counts");
    }
}
