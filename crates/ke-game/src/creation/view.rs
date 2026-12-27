use ke_formats::gff::Gender;
use ke_formats::objects::Portrait;
use ke_frame::{
    CandidateView, CreationView, DraftView, FaceView, FigureView, LearnableView, LearningView, Progress, RankView,
    Refusal, ScoreView, Step, StepView, Words,
};
use ke_rules::{Ability, AbilityPurchase, Alignment, FeatId, LevelUp, PowerId, Rules, Skill, modifier};

use super::draft::{Draft, Subject, is_reserved};
use super::{Candidate, Creation};
use crate::appearance::{self, Clothes, Guise};
use crate::content::Content;
use crate::portrait;
use crate::world::World;

/// What the pages show. `None` when there is nothing to choose.
pub(crate) fn view(world: &World, content: &Content) -> Option<CreationView> {
    let Creation { candidates, draft } = world.creation.as_ref()?;
    let candidate = |candidate: &Candidate| CandidateView {
        class: candidate.class.0,
        gender: candidate.gender,
        figure: figure(content, *candidate),
    };
    let draft = draft.as_ref().and_then(|draft| of_draft(draft, world, content));
    Some(CreationView { candidates: candidates.iter().map(candidate).collect(), draft })
}

fn of_draft(draft: &Draft, world: &World, content: &Content) -> Option<DraftView> {
    let rules = content.rules()?;
    let level = draft.level(rules, content.game(), &world.objects)?;
    let sheet = level.sheet();
    let mut tag = String::new();
    let (name, gender, portrait, figure) = match draft.subject {
        Subject::Beginner(_, candidate) => {
            let name = Words::Own(draft.name.clone());
            (name, candidate.gender, Portrait::Row(candidate.portrait), figure(content, candidate))
        }
        Subject::Creature(id) => {
            let object = world.objects.get(id)?;
            let creature = object.creature()?;
            tag = object.tag().to_string();
            let gender = if creature.is_female() { Gender::Female } else { Gender::Male };
            let name = Words::Own(content.code_page().decode(object.full_name(content, gender).as_bytes()));
            let figure = Guise::of(object, content).and_then(|guise| appearance::figure(content, &guise));
            (name, gender, creature.portrait, figure.unwrap_or_default())
        }
    };
    let choice = match draft.step() {
        Some(Step::Portrait) => faces(draft, content),
        Some(Step::Abilities) => scores(draft, &level),
        Some(Step::Skills) => {
            StepView::Skills(Skill::ALL.map(|skill| rank(rules, &level, skill)).into(), sheet.skill_points)
        }
        Some(Step::Feats) => StepView::Feats(feats(&level)),
        Some(Step::Powers) => StepView::Powers(powers(rules, &level)),
        Some(Step::Name) => StepView::Name(draft.suggestion.clone()),
        Some(Step::Finish) | None => StepView::Nothing,
    };
    Some(DraftView {
        way: draft.way,
        steps: draft.steps.clone(),
        next: draft.next.into(),
        choice,
        name,
        tag,
        gender,
        class: sheet.current_class()?.class.0,
        level: sheet.level(),
        alignment: sheet.alignment.value() as u8,
        portrait: portrait::picture(content, portrait, sheet.alignment),
        figure,
        numbers: draft.numbers,
        granted: level.granted_feats().iter().map(|feat| feat.0).collect(),
        granted_powers: level.granted_powers().iter().map(|power| power.0).collect(),
    })
}

/// A new character, dressed as all of them are on the pages (K1 0x006dc3c0).
fn figure(content: &Content, candidate: Candidate) -> FigureView {
    let appearance = portrait::appearance(content, candidate.portrait, candidate.class);
    let guise = Guise {
        appearance: appearance.unwrap_or_default().into(),
        clothes: Some(Clothes { body: 2, texture: 1 }),
        ..Guise::default()
    };
    appearance::figure(content, &guise).unwrap_or_default()
}

fn faces(draft: &Draft, content: &Content) -> StepView {
    let Subject::Beginner(_, candidate) = draft.subject else { return StepView::Nothing };
    let choices = portrait::choices(content, candidate.gender);
    let now = choices.iter().position(|portrait| *portrait == candidate.portrait).unwrap_or_default();
    let face = |portrait: u16| FaceView {
        portrait,
        picture: portrait::picture(content, Portrait::Row(portrait), Alignment::NEUTRAL),
        figure: figure(content, Candidate { portrait, ..candidate }),
    };
    StepView::Portrait(choices.into_iter().map(face).collect(), now)
}

fn scores(draft: &Draft, level: &LevelUp<'_>) -> StepView {
    let raised = draft.choices.raised;
    let purchase = matches!(draft.subject, Subject::Beginner(..)).then_some(draft.choices.purchase);
    let score = |ability: Ability| {
        let score = level.sheet().abilities[ability];
        ScoreView {
            score,
            modifier: modifier(score.into()),
            cost: purchase.map_or(1, |_| AbilityPurchase::cost(score)),
            is_lowest: purchase.map_or(raised != Some(ability), |_| score <= AbilityPurchase::LEAST),
            is_highest: purchase.is_some() && score >= AbilityPurchase::MOST,
        }
    };
    let points = purchase.map_or(raised.is_none().into(), |purchase| purchase.points());
    StepView::Abilities(Ability::ALL.map(score), points)
}

fn rank(rules: &Rules, level: &LevelUp<'_>, skill: Skill) -> RankView {
    let cost = level.skill_cost(skill) as u8;
    let why = if rules.skill(skill).companions { Refusal::Droid } else { Refusal::Companion };
    RankView {
        rank: level.sheet().skills.get(skill),
        limit: level.skill_limit(skill),
        cost,
        is_class_skill: cost == 1,
        is_lowest: level.new_ranks(skill) == 0,
        refusal: (!level.can_learn_skill(skill)).then_some(why),
    }
}

fn feats(level: &LevelUp<'_>) -> LearningView {
    let progress = |feat: &FeatId| {
        let progress = if level.feats().contains(feat) {
            Progress::Chosen
        } else if level.granted_feats().contains(feat) {
            Progress::Granted
        } else if level.sheet().feats.contains(feat) {
            Progress::Known
        } else if level.is_feat_in_reach(*feat) {
            Progress::Available
        } else {
            Progress::OutOfReach
        };
        LearnableView { number: feat.0, progress }
    };
    let gain = level.feat_gain();
    let mut recommended = level.clone();
    recommended.recommend_feats();
    LearningView {
        chains: level.feat_chains().iter().map(|chain| chain.iter().map(progress).collect()).collect(),
        left: gain.normal + gain.bonus - level.feats().len() as u8,
        recommended: recommended.feats().iter().map(|feat| feat.0).collect(),
    }
}

fn powers(rules: &Rules, level: &LevelUp<'_>) -> LearningView {
    let progress = |power: &PowerId| {
        let progress = if level.powers().contains(power) {
            Progress::Chosen
        } else if level.sheet().knows(*power) {
            Progress::Known
        } else if !level.is_power_in_reach(*power) {
            Progress::OutOfReach
        } else if is_reserved(level.sheet(), *power) {
            Progress::Reserved
        } else {
            Progress::Available
        };
        LearnableView { number: power.0, progress }
    };
    let mut recommended = level.clone();
    recommended.recommend_powers();
    LearningView {
        chains: rules.power_chains(|_| true).iter().map(|chain| chain.iter().map(progress).collect()).collect(),
        left: level.power_gain() - level.powers().len() as u8,
        recommended: recommended.powers().iter().map(|power| power.0).collect(),
    }
}
