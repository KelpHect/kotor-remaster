use ke_formats::Game;
use ke_frame::{CreationCommand, DraftNumbers, ObjectId, Step, Way};
use ke_reflect::Reflect;
use ke_rules::{
    Ability, AbilityPurchase, Class, ClassId, Companion, FeatId, LevelUp, PowerId, Rules, Sheet, Skill, SkillRanks,
};

use super::{Candidate, NewCharacter, names, numbers};
use crate::content::Content;
use crate::object::Objects;
use crate::script::Ctx;
use crate::world::World;
use crate::{growth, portrait};

/// A character that the player is working on.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "CharacterDraft")]
pub(super) struct Draft {
    pub subject: Subject,
    pub way: Way,
    /// The steps to take, in their order.
    pub steps: Vec<Step>,
    /// The position of the step that comes next.
    pub next: u8,
    /// The name of a new character, once the player has given it one.
    pub name: String,
    /// A name that the game has made up.
    pub suggestion: String,
    pub choices: Choices,
    /// What the main page says. The original counts it anew only when the abilities are decided.
    pub numbers: Option<DraftNumbers>,
}

/// Who gets the level.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "CharacterDraftSubject")]
pub(super) enum Subject {
    /// A new character, made from the figure with this position.
    Beginner(u8, Candidate),
    /// Somebody who exists already.
    Creature(ObjectId),
}

/// What the player has chosen for a level so far.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "LevelChoices")]
pub(super) struct Choices {
    /// The scores of a new character.
    pub purchase: AbilityPurchase,
    /// The ability that a later level raises.
    pub raised: Option<Ability>,
    /// The ranks that were bought.
    ranks: SkillRanks,
    feats: Vec<FeatId>,
    powers: Vec<PowerId>,
}

impl Choices {
    /// Everything as the class recommends it to a new character (K1 0x006effd0).
    pub fn recommended(rules: &Rules, class: ClassId) -> Option<Self> {
        let mut choices = Self::default();
        choices.purchase.recommend(rules.class(class)?.recommended_abilities);
        let mut level = choices.first_level(rules, class)?;
        level.recommend_feats();
        level.recommend_skills();
        choices.remember(&level);
        Some(choices)
    }

    /// The first level of a new character with everything that has been chosen.
    pub fn first_level<'a>(&self, rules: &'a Rules, class: ClassId) -> Option<LevelUp<'a>> {
        self.level(rules, &Sheet::new(class, self.purchase.scores()), None)
    }

    /// The next level of somebody with everything that has been chosen.
    fn level<'a>(&self, rules: &'a Rules, before: &Sheet, who: Option<Companion>) -> Option<LevelUp<'a>> {
        let mut level = LevelUp::new(rules, before, who)?;
        level.choose_ability(self.raised);
        for skill in Skill::ALL {
            for _ in 0..self.ranks.get(skill) {
                level.raise_skill(skill);
            }
        }
        for feat in &self.feats {
            level.choose_feat(*feat);
        }
        for power in &self.powers {
            level.choose_power(*power);
        }
        Some(level)
    }

    /// Takes over what has been chosen in `level` besides the abilities.
    fn remember(&mut self, level: &LevelUp<'_>) {
        for skill in Skill::ALL {
            self.ranks.set(skill, level.new_ranks(skill));
        }
        self.feats = level.feats().to_vec();
        self.powers = level.powers().to_vec();
    }
}

impl Draft {
    /// A new character on which nothing is decided but the figure.
    pub fn of_beginner(ctx: &mut Ctx<'_>, position: u8, candidate: Candidate) -> Self {
        let mut draft = Self {
            subject: Subject::Beginner(position, candidate),
            way: Way::Undecided,
            steps: Vec::new(),
            next: 0,
            name: String::new(),
            suggestion: String::new(),
            choices: Choices::default(),
            numbers: None,
        };
        draft.suggest_name(ctx);
        draft
    }

    /// The next level of somebody. `None` when he can't have one. The steps are those in which there is something to choose
    /// (K1 0x006ee7d0).
    pub fn of_level(world: &World, content: &Content, creature: ObjectId) -> Option<Self> {
        if !growth::can_level_up(world, content, creature) {
            return None;
        }
        let rules = content.rules()?;
        let before = &world.objects.get(creature)?.creature()?.sheet;
        let mut draft = Self {
            subject: Subject::Creature(creature),
            way: Way::Level,
            steps: Vec::new(),
            next: 0,
            name: String::new(),
            suggestion: String::new(),
            choices: Choices::default(),
            numbers: None,
        };
        let level = draft.level(rules, content.game(), &world.objects)?;
        let gain = level.feat_gain();
        let steps = [
            (Step::Abilities, level.has_ability_point()),
            (Step::Skills, level.sheet().skill_points > before.skill_points),
            (Step::Feats, gain.normal + gain.bonus > 0),
            (Step::Powers, level.power_gain() > 0),
            (Step::Finish, true),
        ];
        draft.numbers = numbers::of_level(world, content, creature, &level);
        draft.steps = steps.into_iter().filter(|(_, is_needed)| *is_needed).map(|(step, _)| step).collect();
        Some(draft)
    }

    /// The step that comes next.
    pub fn step(&self) -> Option<Step> {
        self.steps.get(usize::from(self.next)).copied()
    }

    /// The level with the choices so far.
    pub fn level<'a>(&self, rules: &'a Rules, game: Game, objects: &Objects) -> Option<LevelUp<'a>> {
        match self.subject {
            Subject::Beginner(_, candidate) => self.choices.first_level(rules, candidate.class),
            Subject::Creature(id) => {
                let object = objects.get(id)?;
                let tag = object.tag().to_string();
                let who = if game == Game::K2 { Companion::from_tag(&tag) } else { None };
                self.choices.level(rules, &object.creature()?.sheet, who)
            }
        }
    }

    /// Does what the player wants, if it is possible now.
    pub fn change(&mut self, ctx: &mut Ctx<'_>, command: &CreationCommand) {
        let step = self.step();
        match command {
            CreationCommand::MakeQuickly => self.make(ctx, Way::Quick),
            CreationCommand::MakeByHand => self.make(ctx, Way::Custom),
            CreationCommand::GoBack => self.go_back(),
            CreationCommand::StartOver => self.start_over(),
            CreationCommand::Forget if step == Some(Step::Name) => self.suggest_name(ctx),
            CreationCommand::Forget => self.forget(),
            CreationCommand::TakePortrait(portrait) => self.take_portrait(ctx.content, *portrait),
            CreationCommand::TakeName(name) if step == Some(Step::Name) && !name.is_empty() => {
                self.name.clone_from(name);
                self.next += 1;
            }
            CreationCommand::SuggestName if step == Some(Step::Name) => self.suggest_name(ctx),
            CreationCommand::Accept if self.is_decided(ctx.world, ctx.content) == Some(true) => {
                if step == Some(Step::Abilities) {
                    self.numbers = self.count(ctx.world, ctx.content);
                }
                self.next += 1;
            }
            _ => drop(self.choose(ctx.world, ctx.content, command)),
        }
    }

    /// Decides how a new character is made.
    fn make(&mut self, ctx: &Ctx<'_>, way: Way) {
        let Subject::Beginner(_, candidate) = self.subject else { return };
        if self.way != Way::Undecided {
            return;
        }
        self.way = way;
        if way == Way::Custom {
            self.steps = vec![Step::Portrait, Step::Abilities, Step::Skills, Step::Feats, Step::Name, Step::Finish];
            return;
        }
        self.steps = vec![Step::Portrait, Step::Name, Step::Finish];
        let recommended = ctx.content.rules().and_then(|rules| Choices::recommended(rules, candidate.class));
        self.choices = recommended.unwrap_or_default();
        self.numbers = self.count(ctx.world, ctx.content);
    }

    fn count(&self, world: &World, content: &Content) -> Option<DraftNumbers> {
        let rules = content.rules()?;
        let level = self.level(rules, content.game(), &world.objects)?;
        match self.subject {
            Subject::Beginner(..) => numbers::of_beginner(rules, level.sheet()),
            Subject::Creature(id) => numbers::of_level(world, content, id, &level),
        }
    }

    fn go_back(&mut self) {
        match self.next.checked_sub(1) {
            Some(before) => {
                self.next = before;
                self.forget();
            }
            None => self.start_over(),
        }
    }

    /// Forgets everything about a new character but its figure and its name.
    fn start_over(&mut self) {
        if self.way != Way::Level {
            self.way = Way::Undecided;
            self.steps.clear();
            self.next = 0;
            self.choices = Choices::default();
            self.numbers = None;
        }
    }

    /// Forgets the choices of the step that comes next, and those of the steps after it.
    fn forget(&mut self) {
        let step = self.step();
        match step {
            Some(Step::Abilities) => self.choices = Choices::default(),
            Some(Step::Skills) => {
                self.choices.ranks = SkillRanks::default();
                self.choices.feats.clear();
                self.choices.powers.clear();
            }
            Some(Step::Feats) => {
                self.choices.feats.clear();
                self.choices.powers.clear();
            }
            Some(Step::Powers) => self.choices.powers.clear(),
            Some(Step::Portrait | Step::Name | Step::Finish) | None => {}
        }
        // At a later level the page goes on to show what the ability would have changed (K1 0x006ee0e0).
        if step == Some(Step::Abilities) && self.way == Way::Custom {
            self.numbers = None;
        }
    }

    fn take_portrait(&mut self, content: &Content, portrait: u16) {
        let is_next = self.step() == Some(Step::Portrait);
        let Subject::Beginner(_, candidate) = &mut self.subject else { return };
        if is_next && portrait::choices(content, candidate.gender).contains(&portrait) {
            candidate.portrait = portrait;
            self.next += 1;
        }
    }

    fn suggest_name(&mut self, ctx: &mut Ctx<'_>) {
        if let Subject::Beginner(_, candidate) = self.subject {
            self.suggestion = names::make_up(ctx.content, candidate.gender, &mut ctx.world.random.creation);
        }
    }

    /// Whether everything is chosen that has to be chosen in the step that comes next. A face and a name have commands of
    /// their own.
    fn is_decided(&self, world: &World, content: &Content) -> Option<bool> {
        let rules = content.rules()?;
        let level = self.level(rules, content.game(), &world.objects)?;
        Some(match (self.step()?, self.subject) {
            (Step::Abilities, Subject::Beginner(..)) => self.choices.purchase.points() == 0,
            (Step::Abilities, Subject::Creature(_)) => self.choices.raised.is_some(),
            (Step::Skills, _) => true,
            (Step::Feats, _) => !rules.feats().any(|(feat, _)| level.can_choose_feat(feat)),
            (Step::Powers, _) => !rules.powers().any(|(power, _)| level.can_choose_power(power)),
            (Step::Portrait | Step::Name | Step::Finish, _) => false,
        })
    }

    /// Changes the choices of the step that comes next.
    fn choose(&mut self, world: &World, content: &Content, command: &CreationCommand) -> Option<()> {
        use CreationCommand::{Choose, Drop, Lower, Raise, Recommend};
        let rules = content.rules()?;
        let mut level = self.level(rules, content.game(), &world.objects)?;
        match (self.step()?, command) {
            (Step::Abilities, command) => {
                return self.choose_ability(rules.class(level.sheet().current_class()?.class)?, command);
            }
            (Step::Skills, Raise(skill)) => {
                let skill = Skill::from_number(i32::from(*skill)).filter(|skill| level.can_learn_skill(*skill))?;
                level.raise_skill(skill);
            }
            (Step::Skills, Lower(skill)) => {
                level.lower_skill(Skill::from_number(i32::from(*skill))?);
            }
            (Step::Skills, Recommend) => level.recommend_skills(),
            (Step::Feats, Choose(feat)) => {
                level.choose_feat(FeatId(*feat));
            }
            (Step::Feats, Drop(feat)) => level.drop_feat(FeatId(*feat)),
            (Step::Feats, Recommend) => level.recommend_feats(),
            (Step::Powers, Choose(power)) if !is_reserved(level.sheet(), PowerId(*power)) => {
                level.choose_power(PowerId(*power));
            }
            (Step::Powers, Drop(power)) => level.drop_power(PowerId(*power)),
            (Step::Powers, Recommend) => level.recommend_powers(),
            _ => return None,
        }
        self.choices.remember(&level);
        Some(())
    }

    fn choose_ability(&mut self, class: &Class, command: &CreationCommand) -> Option<()> {
        let is_first = matches!(self.subject, Subject::Beginner(..));
        let Choices { purchase, raised, .. } = &mut self.choices;
        match command {
            CreationCommand::Raise(ability) => {
                let ability = Ability::from_number(i32::from(*ability))?;
                if is_first {
                    purchase.raise(ability);
                } else {
                    raised.get_or_insert(ability);
                }
            }
            CreationCommand::Lower(ability) => {
                let ability = Ability::from_number(i32::from(*ability))?;
                if is_first {
                    purchase.lower(ability);
                } else if *raised == Some(ability) {
                    *raised = None;
                }
            }
            // It does nothing when no point is left (K1 0x006f8880).
            CreationCommand::Recommend if is_first && purchase.points() > 0 => {
                purchase.recommend(class.recommended_abilities);
            }
            CreationCommand::Recommend if !is_first => {
                raised.get_or_insert(class.primary_ability);
            }
            _ => {}
        }
        Some(())
    }

    /// The new character, with everything that has been chosen.
    pub fn character(&self, content: &Content) -> Option<NewCharacter> {
        let Subject::Beginner(_, candidate) = self.subject else { return None };
        let sheet = self.choices.first_level(content.rules()?, candidate.class)?.finish();
        NewCharacter::new(content, candidate, self.name.clone(), sheet)
    }
}

/// Whether only the player's own character can choose a power (K1 0x006f2030).
pub(super) fn is_reserved(sheet: &Sheet, power: PowerId) -> bool {
    !sheet.is_player() && matches!(power, PowerId::AFFECT_MIND | PowerId::DOMINATE_MIND)
}
