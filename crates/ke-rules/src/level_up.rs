use crate::class::Class;
use crate::sheet::LevelDice;
use crate::{
    Ability, ClassId, ClassLevels, Companion, Creature, Feat, FeatGain, FeatId, FeatOffer, Form, Growth, Power,
    PowerId, PowerKind, Race, Rules, Sheet, Skill, modifier,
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

    /// Whether the skill is recommended to someone. Those who follow the player leave some out. K1 0x006491a0, K2
    /// 0x00848870, where one droid may sneak.
    fn suits(&self, sheet: &Sheet, who: Option<Companion>, skill: Skill) -> bool {
        let rule = self.skill(skill);
        let sneaks = who == Some(Companion::G0t0) && skill == Skill::Stealth;
        sheet.is_player() || rule.companions && (sheet.race != Race::DROID || rule.droids || sneaks)
    }

    /// The skill points of a level. The first level gives four times as many. K1 0x00648a00, K2 0x00846200.
    fn skill_point_gain(&self, class: &Class, intelligence: i32, is_first: bool) -> u16 {
        let base = i32::from(class.skill_points);
        let points = match (is_first, self.profile.halves_skill_points) {
            (true, true) => 4 * (base / 2 + intelligence).max(1),
            (false, true) => ((base + intelligence) / 2).max(1),
            (true, false) => 4 * (base + intelligence).max(1),
            (false, false) => (base + intelligence).max(1),
        };
        points as u16
    }

    /// The feats that come by themselves with the level that `sheet` has just reached. K1 0x005be310, K2 0x006bedf0 and
    /// 0x008470a0.
    fn granted_feats(&self, sheet: &Sheet, who: Option<Companion>) -> Vec<FeatId> {
        let Some(entry) = sheet.current_class() else { return vec![] };
        let Some(class) = self.class(entry.class) else { return vec![] };
        let is_new = sheet.is_player() && sheet.level() == 1;
        let unarmed = FeatId::UNARMED_SPECIALIST_1.0..FeatId::UNARMED_SPECIALIST_1.0 + 8;
        let comes = |feat: FeatId, rule: &Feat| {
            let of_class = class.feat(feat);
            match of_class.map(|of_class| of_class.offer) {
                // A Jedi learns these with all levels as a Jedi, of both classes.
                Some(FeatOffer::Granted(level)) if unarmed.contains(&feat.0) => {
                    class.uses_force && level == self.jedi_level(sheet)
                }
                Some(FeatOffer::Granted(level)) => {
                    level == entry.level && !who.is_some_and(|who| rule.is_barred_to(who))
                }
                _ => {
                    is_new && of_class.is_some_and(|of_class| of_class.is_for_new_player)
                        || who.is_some_and(|who| rule.comes_to(who, sheet.level()))
                        || is_new && feat == FeatId::WAR_VETERAN
                }
            }
        };
        self.feats().filter(|(feat, rule)| comes(*feat, rule)).map(|(feat, _)| feat).collect()
    }

    /// The powers that K2 gives with the level that `sheet` has just reached: forms to whoever has been a Jedi for long, and
    /// one line of powers to each of most later classes. K2 0x006bedf0 and 0x00847a70.
    fn granted_powers(&self, sheet: &Sheet) -> Vec<PowerId> {
        let level = sheet.current_class().map_or(0, |entry| entry.level);
        let form = |forms: [Form; 4]| {
            let place = usize::from(self.jedi_level(sheet)).checked_sub(11)?;
            forms.get(place).map(|form| PowerId(*form as u16))
        };
        let line = |first: u16, levels: &[u8]| {
            levels.iter().position(|of_power| *of_power == level).map(|place| PowerId(first + place as u16))
        };
        let of_class = |entry: &ClassLevels| match entry.class {
            ClassId::JEDI_GUARDIAN => form([Form::ShiiCho, Form::Makashi, Form::Soresu, Form::ForceFocus]),
            ClassId::JEDI_CONSULAR => form([Form::ShiiCho, Form::ForceFocus, Form::Makashi, Form::Soresu]),
            ClassId::JEDI_SENTINEL => form([Form::ShiiCho, Form::Soresu, Form::ForceFocus, Form::Makashi]),
            ClassId::JEDI_MASTER => line(PowerId::INSPIRE_FOLLOWERS_1.0, &[1, 5, 9, 13, 17]),
            ClassId::WATCHMAN | ClassId::ASSASSIN => line(PowerId::FORCE_CAMOUFLAGE.0, &[1, 7, 13]),
            ClassId::MARAUDER => line(PowerId::FURY.0, &[1, 5, 9]),
            ClassId::SITH_LORD => line(PowerId::CRUSH_OPPOSITION_1.0, &[1, 5, 9, 13, 17]),
            _ => None,
        };
        let powers = sheet.classes.iter().filter_map(of_class);
        powers.filter(|power| self.power(*power).is_some()).collect()
    }

    /// The levels in all classes that use the Force.
    fn jedi_level(&self, sheet: &Sheet) -> u8 {
        let uses_force = |entry: &&ClassLevels| self.class(entry.class).is_some_and(|class| class.uses_force);
        sheet.classes.iter().filter(uses_force).map(|entry| entry.level).sum()
    }

    /// Adds a class, whose first level is the next one that the character gains. Returns the experience that the original
    /// gives along with it, so that this level can be taken at once. K1 0x0052ddc0, K2 0x0066c7a0.
    ///
    /// There is room for two classes. A third one takes the place of the second, whose levels are lost.
    pub fn add_class(&self, sheet: &mut Sheet, class: ClassId) -> u32 {
        let needed = if self.profile.levels_all_alike {
            self.experience_after(sheet.level())
        } else {
            // K1 looks for the next step that the experience hasn't reached, whatever the level is.
            (0..self.max_level())
                .map(|level| self.experience_after(level))
                .find(|step| *step > sheet.experience)
                .unwrap_or(0)
        };
        sheet.classes.truncate(1);
        sheet.classes.push(ClassLevels { class, level: 0, drained: 0, powers: vec![] });
        needed.saturating_sub(sheet.experience)
    }
}

/// The feat of K2 that makes `skill` a class skill. K2 0x006bc470.
fn class_skill_feat(skill: Skill) -> Option<FeatId> {
    let place = match skill {
        Skill::Awareness => 0,
        Skill::ComputerUse => 1,
        Skill::Demolitions => 2,
        Skill::Repair => 3,
        Skill::Security => 4,
        Skill::Stealth => 5,
        Skill::TreatInjury => 6,
        Skill::Persuade => return None,
    };
    Some(FeatId(FeatId::CLASS_SKILL_AWARENESS.0 + place))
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

/// Whether a player can choose `feat` for somebody at all.
fn can_have(feat: FeatId, rule: &Feat, who: Option<Companion>) -> bool {
    ![FeatId::COMPLEX_UNARMED_ANIMATIONS, FeatId::MINE_IMMUNITY].contains(&feat)
        && !who.is_some_and(|who| rule.is_barred_to(who))
}

/// The next level of a character while a player makes the choices. The first level of a new character is one, too.
///
/// The original asks for the ability first, because skill points and feats depend on it. So another ability takes all later
/// choices back.
#[derive(Clone, Debug)]
pub struct LevelUp<'a> {
    rules: &'a Rules,
    class: &'a Class,
    who: Option<Companion>,
    /// The character at the new level with everything that comes by itself.
    start: Sheet,
    /// How many of its feats the character had before.
    known_feats: usize,
    granted_powers: Vec<PowerId>,
    /// The same with the choices.
    sheet: Sheet,
    feats: Vec<FeatId>,
    powers: Vec<PowerId>,
}

impl<'a> LevelUp<'a> {
    /// The next level in the last class of `sheet`. `None` when there is none. `who` is one of the companions of K2 with
    /// rules of their own. This doesn't ask for experience; see [`Rules::can_level_up`].
    pub fn new(rules: &'a Rules, sheet: &Sheet, who: Option<Companion>) -> Option<Self> {
        let mut start = sheet.clone();
        let entry = start.classes.last_mut().filter(|_| sheet.level() < rules.max_level())?;
        let class = rules.class(entry.class)?;
        entry.level += 1;
        start.growth.add(LevelDice { hit_die: class.hit_die, force_die: class.force_die });
        let known_feats = start.feats.len();
        rules.granted_feats(&start, who).into_iter().for_each(|feat| start.learn(feat));
        let granted_powers = rules.granted_powers(&start);
        granted_powers.iter().for_each(|power| start.learn_power(*power));
        let sheet = start.clone();
        let mut this =
            Self { rules, class, who, start, known_feats, granted_powers, sheet, feats: vec![], powers: vec![] };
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
        self.sheet.skill_points += self.rules.skill_point_gain(self.class, intelligence, self.start.level() == 1);
    }

    /// Whether the character learns `skill` at all. Those who follow the player leave some out. K1 0x006f51d0.
    pub fn can_learn_skill(&self, skill: Skill) -> bool {
        self.rules.suits(&self.sheet, self.who, skill)
    }

    /// The points that a rank in `skill` costs: 1 for a class skill of any class the character has, otherwise 2. K2 has
    /// feats that make a skill one, too.
    pub fn skill_cost(&self, skill: Skill) -> u16 {
        let mut classes = self.sheet.classes.iter().filter_map(|entry| self.rules.class(entry.class));
        let by_feat = class_skill_feat(skill).is_some_and(|feat| self.sheet.feats.contains(&feat));
        if by_feat || classes.any(|class| class.skill(skill).class_skill) { 1 } else { 2 }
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

    /// How many ranks in `skill` were bought at this level.
    pub fn new_ranks(&self, skill: Skill) -> i8 {
        self.sheet.skills.get(skill) - self.start.skills.get(skill)
    }

    /// Gives back a rank that was bought at this level. Returns whether there was one.
    pub fn lower_skill(&mut self, skill: Skill) -> bool {
        if self.new_ranks(skill) <= 0 {
            return false;
        }
        self.sheet.skills.set(skill, self.sheet.skills.get(skill) - 1);
        self.sheet.skill_points += self.skill_cost(skill);
        true
    }

    /// Spends all points as the class recommends, anew. K1 0x006491a0.
    pub fn recommend_skills(&mut self) {
        for skill in Skill::ALL {
            while self.lower_skill(skill) {}
        }
        for skill in (1..=Skill::ALL.len() as u16).filter_map(|place| self.class.recommended_skill(place)) {
            if self.can_learn_skill(skill) {
                while self.raise_skill(skill) {}
            }
        }
    }

    /// The feats that come with the level by themselves. K1 0x00649950.
    pub fn granted_feats(&self) -> &[FeatId] {
        &self.start.feats[self.known_feats..]
    }

    /// The powers that come with the level by themselves, which only K2 has. K2 0x00847a70.
    pub fn granted_powers(&self) -> &[PowerId] {
        &self.granted_powers
    }

    /// How many feats the level lets the character choose.
    pub fn feat_gain(&self) -> FeatGain {
        self.class.feat_gain(self.class_level())
    }

    /// The feats that were chosen.
    pub fn feats(&self) -> &[FeatId] {
        &self.feats
    }

    /// Whether `feat` can be chosen next to those that were chosen already. K1 0x0064a4c0, K2 0x008480b0.
    pub fn can_choose_feat(&self, feat: FeatId) -> bool {
        self.is_open_feat(feat, self.feat_gain())
    }

    /// Whether `feat` could be chosen if the level gave one more. The screens show it as open even when nothing is left to
    /// choose. K1 0x006f3290.
    pub fn is_feat_in_reach(&self, feat: FeatId) -> bool {
        let more = |count: u8| if count == 0 { 0 } else { count + 1 };
        let FeatGain { normal, bonus } = self.feat_gain();
        self.is_open_feat(feat, FeatGain { normal: more(normal), bonus: more(bonus) })
    }

    fn is_open_feat(&self, feat: FeatId, gain: FeatGain) -> bool {
        let feats = self.feats.iter().copied().chain([feat]);
        let fits = |rule: &Feat| {
            rule.min_level <= self.sheet.level()
                && self.rules.is_ready_for(&self.sheet, rule)
                && can_have(feat, rule, self.who)
        };
        !self.sheet.feats.contains(&feat)
            && has_room(self.class, gain, feats)
            && self.rules.feat(feat).is_some_and(fits)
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

    /// Whether `power` can be chosen next to those that were chosen already. K1 0x00649b50, K2 0x00848660.
    pub fn can_choose_power(&self, power: PowerId) -> bool {
        self.powers.len() < self.power_gain().into() && self.is_power_in_reach(power)
    }

    /// Whether `power` could be chosen if the level gave one more. The screens show it as open even when nothing is left to
    /// choose. K1 0x006f1730.
    pub fn is_power_in_reach(&self, power: PowerId) -> bool {
        let Some(entry) = self.sheet.current_class() else { return false };
        !self.sheet.knows(power)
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
    /// Its sheet with all levels that its experience allows, chosen by the game. It has `force_points` now. `who` is one of
    /// the companions of K2 with rules of their own. K1 0x005b27e0, K2 0x006bedf0.
    ///
    /// K1 takes the level in the class where the player's own choice counts the character level: for the highest ranks, for
    /// the ability point and for the recommended feats.
    pub fn level_up_by_itself(&self, mut force_points: i32, who: Option<Companion>) -> Sheet {
        let mut sheet = self.sheet.clone();
        while self.rules.can_level_up(&sheet) {
            let Some(next) = Creature { sheet: &sheet, ..*self }.next_level(force_points, who) else { break };
            let force_before = Creature { sheet: &sheet, ..*self }.max_force_points();
            force_points += Creature { sheet: &next, ..*self }.max_force_points() - force_before;
            sheet = next;
        }
        sheet
    }

    fn next_level(&self, force_points: i32, who: Option<Companion>) -> Option<Sheet> {
        let (rules, before) = (self.rules, self.sheet);
        let entry = before.current_class()?;
        let class = rules.class(entry.class)?;
        let alike = rules.profile.levels_all_alike;
        // Everything that asks for the levels sees those before this one, only what comes by itself doesn't.
        let mut reached = before.clone();
        reached.classes.last_mut()?.level += 1;
        let class_level = entry.level + 1;
        let level = if alike { reached.level() } else { class_level };
        let mut after = before.clone();

        let intelligence = if alike {
            modifier(before.abilities[Ability::Intelligence].into())
        } else {
            self.modifier(Ability::Intelligence)
        };
        after.skill_points += rules.skill_point_gain(class, intelligence, level == 1);
        for skill in (1..=Skill::ALL.len() as u16).filter_map(|place| class.recommended_skill(place)) {
            let by_feat = class_skill_feat(skill).is_some_and(|feat| self.has_feat(feat));
            let cost = if by_feat || class.skill(skill).class_skill { 1 } else { 2 };
            let rank = after.skills.get(skill);
            let missing = i32::from((level + 3) / cost) - i32::from(rank);
            if missing > 0 && rules.suits(before, who, skill) {
                let ranks = missing.min(i32::from(after.skill_points) / i32::from(cost));
                after.skills.set(skill, rank + ranks as i8);
                after.skill_points -= ranks as u16 * u16::from(cost);
            }
        }

        rules.granted_feats(&reached, who).into_iter().for_each(|feat| after.learn(feat));
        let mut chosen = Vec::new();
        for feat in (1..=rules.feat_count()).filter_map(|place| class.recommended_feat(place)) {
            let fits =
                |rule: &Feat| rule.min_level <= level && rules.is_ready_for(&after, rule) && can_have(feat, rule, who);
            if !after.feats.contains(&feat)
                && has_room(class, class.feat_gain(class_level), chosen.iter().copied().chain([feat]))
                && rules.feat(feat).is_some_and(fits)
            {
                chosen.push(feat);
                after.feats.push(feat);
            }
        }

        if class.uses_force {
            rules.granted_powers(&reached).into_iter().for_each(|power| after.learn_power(power));
            // K1 means to choose two powers at the second level of a class, but it counts each of them twice and stops after
            // one. It chooses one also where the class gives none, and asks for the character level before this one.
            let (gain, power_level) =
                if alike { (class.power_gain(class_level), reached.level()) } else { (1, before.level()) };
            self.choose_powers(&mut after, gain, power_level, force_points);
        }

        if level.is_multiple_of(4) {
            after.abilities[class.primary_ability] += 1;
        }
        after.growth.add(LevelDice { hit_die: class.hit_die, force_die: class.force_die });
        after.classes.last_mut()?.level = class_level;
        Some(after)
    }

    /// Lets the game choose `count` powers. It asks for the Force points to use the powers that are needed for a new one,
    /// unless they have just been chosen.
    fn choose_powers(&self, after: &mut Sheet, count: u8, level: u8, force_points: i32) {
        let (rules, before) = (self.rules, self.sheet);
        let Some(class) = before.current_class().map(|entry| entry.class) else { return };
        let mut left = count;
        for power in
            (1..=rules.power_count()).filter_map(|place| rules.recommended_power(before.alignment.group(), place))
        {
            let can_use = |needed: &PowerId| {
                let affordable = || rules.power(*needed).is_some_and(|rule| self.power_cost(rule) <= force_points);
                after.knows(*needed) && (!before.knows(*needed) || affordable())
            };
            let can = |rule: &Power| Rules::is_open_to(rule, class, level) && rule.prerequisites.iter().all(can_use);
            if left > 0 && !after.knows(power) && rules.power(power).is_some_and(can) {
                after.learn_power(power);
                left -= 1;
            }
        }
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
    use crate::testing::{creature, k2_rules, rules, sheet};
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
        creature(&rules(), sheet, &Equipment::default(), effects).level_up_by_itself(force_points, None)
    }

    /// One more level by the rules of K2, chosen by the game.
    fn grown_in_k2(sheet: &Sheet, who: Option<Companion>) -> Sheet {
        let (rules, equipment) = (k2_rules(), Equipment::default());
        let sheet = Sheet { experience: rules.experience_after(sheet.level()), ..sheet.clone() };
        let after = creature(&rules, &sheet, &equipment, &[]).level_up_by_itself(0, who);
        assert_eq!(after.level(), sheet.level() + 1);
        after
    }

    #[test]
    fn a_level_brings_dice_and_the_feats_of_the_class() {
        let rules = rules();
        let first = LevelUp::new(&rules, &new_character(FIGHTER, 10), None).expect("a first level").finish();
        assert_eq!((first.level(), &first.feats), (1, &vec![WEAPONS]));
        let granted = |sheet: &Sheet| LevelUp::new(&rules, sheet, None).expect("a level").granted_feats().to_vec();
        let knowing = Sheet { feats: vec![FOCUS, WEAPONS], ..new_character(FIGHTER, 10) };
        assert_eq!([granted(&new_character(FIGHTER, 10)), granted(&knowing)], [vec![WEAPONS], vec![]]);
        assert_eq!(first.growth, Growth::Levels(vec![LevelDice { hit_die: 10, force_die: 0 }]));
        let second = LevelUp::new(&rules, &companion(FIGHTER, 1), None).expect("a second level").finish();
        assert_eq!((second.level(), second.feats), (2, vec![]), "the feat came with the first level");
        assert_eq!(second.growth, Growth::Total { hit_points: 30, force_points: 5 });
    }

    #[test]
    fn nobody_gets_beyond_the_last_level() {
        let rules = rules();
        assert!(LevelUp::new(&rules, &sheet(FIGHTER, 7), None).is_some());
        assert!(LevelUp::new(&rules, &sheet(FIGHTER, 8), None).is_none());
        let with = |level, experience| rules.can_level_up(&Sheet { experience, ..sheet(FIGHTER, level) });
        assert_eq!([with(1, 999), with(1, 1000), with(2, 1000), with(8, u32::MAX)], [false, true, false, false]);
    }

    #[test]
    fn skill_points_start_from_half_of_the_class_and_the_intelligence() {
        let rules = rules();
        let points = |sheet: &Sheet| LevelUp::new(&rules, sheet, None).expect("a level").sheet().skill_points;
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
        let mut level = LevelUp::new(&rules, &new_character(FIGHTER, 20), None).expect("a level");
        assert_eq!(level.sheet().skill_points, 24);
        while level.raise_skill(Skill::Awareness) {}
        while level.raise_skill(Skill::Security) {}
        let ranks = |level: &LevelUp| [Skill::Awareness, Skill::Security].map(|skill| level.sheet().skills.get(skill));
        assert_eq!((ranks(&level), level.sheet().skill_points), ([4, 2], 16));
        assert!(level.lower_skill(Skill::Security));
        assert_eq!((ranks(&level), level.sheet().skill_points), ([4, 1], 18));
        assert!(level.lower_skill(Skill::Security) && !level.lower_skill(Skill::Security));
        let mut poor = LevelUp::new(&rules, &sheet(FIGHTER, 1), None).expect("a level");
        assert_eq!(poor.sheet().skill_points, 1);
        assert!(!poor.raise_skill(Skill::Security), "one point is too little");
    }

    #[test]
    fn a_class_skill_of_one_class_is_one_for_the_character() {
        let rules = rules();
        let mut both = sheet(MYSTIC, 1);
        both.classes.extend(sheet(FIGHTER, 1).classes);
        let level = LevelUp::new(&rules, &both, None).expect("a level");
        assert_eq!(
            [Skill::Persuade, Skill::Demolitions, Skill::Security].map(|skill| level.skill_cost(skill)),
            [1, 1, 2]
        );
    }

    #[test]
    fn ranks_of_earlier_levels_stay() {
        let rules = rules();
        let ranks = SkillRanks::new([0, 0, 0, 2, 0, 0, 0, 0]);
        let mut level = LevelUp::new(&rules, &Sheet { skills: ranks, ..sheet(FIGHTER, 1) }, None).expect("a level");
        assert!(!level.lower_skill(Skill::Awareness));
        level.raise_skill(Skill::Awareness);
        level.recommend_skills();
        assert_eq!(level.sheet().skills, SkillRanks::new([0, 0, 0, 2, 0, 0, 0, 1]), "treat injury comes first");
    }

    #[test]
    fn every_fourth_level_raises_an_ability_that_counts_at_once() {
        let rules = rules();
        let mut fourth =
            LevelUp::new(&rules, &with(sheet(ROGUE, 3), Ability::Intelligence, 11), None).expect("a level");
        assert!(fourth.has_ability_point());
        assert_eq!(fourth.sheet().skill_points, 4);
        fourth.raise_skill(Skill::Awareness);
        fourth.choose_ability(Some(Ability::Intelligence));
        let sheet = fourth.sheet();
        assert_eq!((sheet.abilities[Ability::Intelligence], sheet.skill_points), (12, 4), "9 halves are 4");
        assert_eq!(sheet.skills.get(Skill::Awareness), 0, "the later steps start again");
        fourth.choose_ability(Some(Ability::Strength));
        assert_eq!([Ability::Intelligence, Ability::Strength].map(|it| fourth.sheet().abilities[it]), [11, 11]);
        let mut third = LevelUp::new(&rules, &companion(ROGUE, 2), None).expect("a level");
        third.choose_ability(Some(Ability::Strength));
        assert_eq!(third.sheet().abilities[Ability::Strength], 10);
    }

    #[test]
    fn a_feat_asks_for_others_a_level_and_scores() {
        let rules = rules();
        let next = |from: &Sheet| LevelUp::new(&rules, from, None).expect("a level");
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
        let mut level =
            LevelUp::new(&rules, &Sheet { feats: vec![WEAPONS], ..sheet(FIGHTER, 1) }, None).expect("a level");
        level.recommend_feats();
        assert_eq!((level.feats(), &level.sheet().feats), (&[FOCUS][..], &vec![WEAPONS, FOCUS]));
        level.drop_feat(FOCUS);
        assert_eq!((level.feats(), &level.sheet().feats), (&[][..], &vec![WEAPONS]));
        assert!(level.is_feat_in_reach(FOCUS) && !level.is_feat_in_reach(WEAPONS), "one is known already");
    }

    #[test]
    fn powers_are_learned_in_the_class_that_gains_the_level() {
        let rules = rules();
        let mut level = LevelUp::new(&rules, &new_character(MYSTIC, 10), None).expect("a level");
        assert_eq!(level.power_gain(), 2);
        assert!(!level.can_choose_power(CURE), "it needs the sixth level");
        assert!(!level.can_choose_power(PowerId(4)), "an ability of creatures");
        assert!(level.choose_power(PUSH) && !level.choose_power(PUSH) && level.choose_power(HEAL));
        level.drop_power(PUSH);
        assert_eq!((level.powers(), &level.sheet().classes[0].powers), (&[HEAL][..], &vec![HEAL]));
        level.choose_power(PUSH);
        assert!(!level.can_choose_power(FEAR) && level.is_power_in_reach(FEAR), "only the number is against it");
        let sheet = level.finish();
        assert!(
            LevelUp::new(&rules, &sheet, None)
                .is_some_and(|next| next.power_gain() == 1 && !next.can_choose_power(PUSH))
        );
        let fighter = LevelUp::new(&rules, &new_character(FIGHTER, 10), None).expect("a level");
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
            let mut level = LevelUp::new(&rules, &start, None).expect("a level");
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

    /// The next level by the rules of K2, before any choice.
    fn next_in_k2<T>(sheet: &Sheet, who: Option<Companion>, look: impl FnOnce(&mut LevelUp) -> T) -> T {
        look(&mut LevelUp::new(&k2_rules(), sheet, who).expect("a level"))
    }

    /// Classes with their levels.
    fn classes(of: &[(ClassId, u8)]) -> Sheet {
        let mut sheet = Sheet { growth: Growth::Total { hit_points: 20, force_points: 5 }, ..sheet(FIGHTER, 1) };
        sheet.classes.clear();
        let entry =
            |(class, level): &(ClassId, u8)| ClassLevels { class: *class, level: *level, drained: 0, powers: vec![] };
        sheet.classes.extend(of.iter().map(entry));
        sheet
    }

    #[test]
    fn all_skill_points_of_a_class_count_in_k2() {
        let points = |sheet: &Sheet| next_in_k2(sheet, None, |level| level.sheet().skill_points);
        assert_eq!(
            [(FIGHTER, 10), (FIGHTER, 6), (ROGUE, 14)].map(|(class, score)| points(&new_character(class, score))),
            [8, 4, 40]
        );
        let second = |class, intelligence| points(&with(sheet(class, 1), Ability::Intelligence, intelligence));
        assert_eq!([second(ROGUE, 10), second(FIGHTER, 6)], [8, 1]);
    }

    #[test]
    fn feats_of_k2_make_a_skill_a_class_skill() {
        let cost = |feats: &[u16], class, skill| {
            let sheet = Sheet { feats: feats.iter().copied().map(FeatId).collect(), ..sheet(class, 1) };
            next_in_k2(&sheet, None, |level| level.skill_cost(skill))
        };
        assert_eq!(cost(&[183, 185, 186, 187, 188, 189], FIGHTER, Skill::ComputerUse), 2);
        for (feat, skill) in
            [(184, Skill::ComputerUse), (186, Skill::Repair), (187, Skill::Security), (188, Skill::Stealth)]
        {
            assert_eq!([cost(&[], FIGHTER, skill), cost(&[feat], FIGHTER, skill)], [2, 1], "{skill:?}");
        }
        assert_eq!([cost(&[], MYSTIC, Skill::Demolitions), cost(&[185], MYSTIC, Skill::Demolitions)], [2, 1]);
        let others = [Skill::Awareness, Skill::TreatInjury, Skill::Persuade].map(class_skill_feat);
        assert_eq!(others, [Some(FeatId(183)), Some(FeatId(189)), None]);
    }

    #[test]
    fn the_player_of_k2_starts_with_more_than_others() {
        let feats = |sheet: &Sheet| next_in_k2(sheet, None, |level| level.sheet().feats.clone());
        let mystic = new_character(MYSTIC, 10);
        assert_eq!(feats(&mystic), [FeatId(1), FeatId(5), FeatId::WAR_VETERAN]);
        assert_eq!(feats(&new_character(FIGHTER, 10)), [FeatId(1), FeatId::WAR_VETERAN]);
        let friend = Sheet { growth: Growth::Total { hit_points: 0, force_points: 0 }, ..mystic };
        assert_eq!(feats(&friend), [FeatId(1)]);
        assert_eq!(feats(&sheet(MYSTIC, 1)), [FeatId(4)], "the second level is like any other");
    }

    #[test]
    fn some_companions_of_k2_learn_feats_by_themselves() {
        let unarmed = FeatId::UNARMED_SPECIALIST_1;
        let feats = |sheet: &Sheet, who| next_in_k2(sheet, who, |level| level.sheet().feats.clone());
        let fourth = classes(&[(ClassId(ROGUE), 1), (ClassId(FIGHTER), 3)]);
        assert_eq!(feats(&fourth, Some(Companion::Hanharr)), [MASTER], "at the character's fifth level");
        assert_eq!([feats(&fourth, None), feats(&fourth, Some(Companion::Atton))], [vec![], vec![]]);
        assert_eq!(feats(&sheet(FIGHTER, 1), Some(Companion::Handmaiden)), [unarmed]);
        assert_eq!(
            feats(&sheet(MYSTIC, 1), Some(Companion::Handmaiden)),
            [FeatId(4)],
            "her class has it at another level"
        );
        assert_eq!(
            feats(&classes(&[(ClassId(FIGHTER), 0)]), Some(Companion::Kreia)),
            [],
            "she can't have the first feat"
        );
        assert_eq!(Companion::from_tag("HK47"), Some(Companion::Hk47));
        assert_eq!(Companion::from_tag("mira"), None);
    }

    #[test]
    fn a_jedi_of_two_classes_fights_unarmed_by_the_levels_of_both() {
        let learns = |of: &[(ClassId, u8)]| {
            next_in_k2(&classes(of), None, |level| level.sheet().feats.contains(&FeatId::UNARMED_SPECIALIST_1))
        };
        let (guardian, master, fighter) = (ClassId::JEDI_GUARDIAN, ClassId::JEDI_MASTER, ClassId(FIGHTER));
        assert_eq!([learns(&[(guardian, 2)]), learns(&[(guardian, 1), (master, 1)])], [true, true]);
        assert_eq!([learns(&[(guardian, 1)]), learns(&[(fighter, 1), (guardian, 1)])], [false, false]);
    }

    #[test]
    fn some_feats_of_k2_cannot_be_chosen() {
        let mut fighter = sheet(MYSTIC, 2);
        fighter.feats = vec![WEAPONS];
        let can = |who, feat| next_in_k2(&fighter, who, |level| level.can_choose_feat(feat));
        assert_eq!(
            [None, Some(Companion::BaoDur), Some(Companion::Kreia)].map(|who| can(who, FOCUS)),
            [true, false, true]
        );
        assert!(can(None, FeatId(5)));
        assert_eq!([207, 238].map(|feat| can(None, FeatId(feat))), [false, false]);
    }

    #[test]
    fn whoever_is_a_jedi_for_long_learns_the_forms() {
        let powers = |of: &[(ClassId, u8)]| {
            next_in_k2(&classes(of), None, |level| level.sheet().current_class().expect("a class").powers.clone())
        };
        let forms = |class| [10, 11, 12, 13].map(|level| powers(&[(class, level)])[0].0);
        assert_eq!(forms(ClassId::JEDI_GUARDIAN), [258, 259, 260, 265]);
        assert_eq!(forms(ClassId::JEDI_CONSULAR), [258, 265, 259, 260]);
        assert_eq!(forms(ClassId::JEDI_SENTINEL), [258, 260, 265, 259]);
        assert_eq!([powers(&[(ClassId::JEDI_GUARDIAN, 9)]), powers(&[(ClassId::JEDI_GUARDIAN, 14)])], [vec![], vec![]]);
        let master = [(ClassId::JEDI_CONSULAR, 11), (ClassId::JEDI_MASTER, 0)];
        assert_eq!(powers(&master), [PowerId(265), PowerId(167)], "the twelfth level as a Jedi, the first as a master");
    }

    #[test]
    fn most_later_classes_of_k2_have_a_line_of_powers() {
        let power = |class, level: u8| {
            let of_class = |level: &mut LevelUp| level.sheet().current_class().expect("a class").powers.clone();
            next_in_k2(&classes(&[(class, level - 1)]), None, of_class).first().map(|power| power.0)
        };
        assert_eq!(
            [1, 2, 5, 9, 13, 17].map(|level| power(ClassId::JEDI_MASTER, level)),
            [Some(167), None, Some(168), Some(169), Some(170), Some(171)]
        );
        assert_eq!([1, 7, 13].map(|level| power(ClassId::WATCHMAN, level)), [Some(156), Some(157), Some(158)]);
        assert_eq!([1, 7, 13].map(|level| power(ClassId::ASSASSIN, level)), [Some(156), Some(157), Some(158)]);
        assert_eq!([1, 5, 9, 13].map(|level| power(ClassId::MARAUDER, level)), [Some(164), Some(165), Some(166), None]);
        assert_eq!(
            [1, 5, 9, 13, 17].map(|level| power(ClassId::SITH_LORD, level)),
            [144, 145, 146, 147, 148].map(Some)
        );
        assert_eq!(power(ClassId::WEAPON_MASTER, 1), None);
    }

    #[test]
    fn companions_of_k2_grow_by_the_levels_of_the_character() {
        let friend = classes(&[(ClassId(ROGUE), 1), (ClassId(FIGHTER), 2)]);
        let after = grown_in_k2(&with(friend, Ability::Intelligence, 18), None);
        assert_eq!(after.abilities[Ability::Strength], 11, "the fourth level of the character");
        assert_eq!((after.skills.get(Skill::TreatInjury), after.skill_points), (6, 0), "2 and 4 points, up to rank 7");
        let kind = EffectKind::Ability { change: crate::Change::Increase, ability: Ability::Intelligence, amount: 20 };
        let clever = [Effect { kind, source: Source::default() }];
        let (rules, equipment) = (k2_rules(), Equipment::default());
        let start = Sheet { experience: 1000, ..sheet(FIGHTER, 1) };
        let after = creature(&rules, &start, &equipment, &clever).level_up_by_itself(0, None);
        assert_eq!(after.skills.get(Skill::TreatInjury), 2, "what one wears doesn't teach");
    }

    #[test]
    fn a_companion_of_k2_takes_all_powers_of_a_level() {
        let friend = classes(&[(ClassId(FIGHTER), 5), (ClassId(MYSTIC), 0)]);
        assert_eq!(grown_in_k2(&friend, None).classes[1].powers.len(), 2);
        let mut dark = Sheet { alignment: Alignment::new(20), ..friend };
        dark.classes[1].powers = vec![HEAL, FEAR];
        let powers = grown_in_k2(&dark, None).classes[1].powers.clone();
        assert_eq!(powers, [HEAL, FEAR, PUSH, PowerId(6)], "one power leads to the next");
        dark.classes[1].powers = vec![HEAL, FEAR, PUSH];
        assert!(!grown_in_k2(&dark, None).classes[1].powers.contains(&PowerId(6)), "there are no Force points for it");
        let mut learned = classes(&[(ClassId::JEDI_GUARDIAN, 1), (ClassId::JEDI_MASTER, 0)]);
        learned.classes[0].powers = vec![HEAL, PUSH, FEAR];
        assert_eq!(grown_in_k2(&learned, None).classes[1].powers, [PowerId(167)], "it knows all others already");
    }

    #[test]
    fn one_droid_of_k2_sneaks() {
        let droid = Sheet { race: Race::DROID, ..with(classes(&[(ClassId(FIGHTER), 1)]), Ability::Intelligence, 60) };
        let stealth = |who| grown_in_k2(&droid, who).skills.get(Skill::Stealth);
        assert_eq!([stealth(Some(Companion::G0t0)), stealth(Some(Companion::Hk47)), stealth(None)], [2, 0, 0]);
    }

    #[test]
    fn a_new_class_comes_with_the_experience_for_its_first_level() {
        let start = Sheet { experience: 1500, ..sheet(FIGHTER, 1) };
        let add = |rules: &Rules, sheet: &Sheet| {
            let mut sheet = sheet.clone();
            let experience = rules.add_class(&mut sheet, ClassId(MYSTIC));
            (experience, sheet.classes.iter().map(|entry| (entry.class.0, entry.level)).collect::<Vec<_>>())
        };
        assert_eq!(add(&rules(), &start), (1500, vec![(FIGHTER, 1), (MYSTIC, 0)]), "3000 is the next step");
        assert_eq!(add(&k2_rules(), &start).0, 0, "the experience is there already");
        assert_eq!(add(&k2_rules(), &Sheet { experience: 300, ..start.clone() }).0, 700);
        let both = Sheet { classes: classes(&[(ClassId(ROGUE), 2), (ClassId(FIGHTER), 3)]).classes, ..start };
        assert_eq!(add(&rules(), &both).1, [(ROGUE, 2), (MYSTIC, 0)]);
    }
}
