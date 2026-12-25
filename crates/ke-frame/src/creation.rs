use ke_formats::ResRef;
use ke_formats::gff::Gender;
use ke_reflect::Reflect;

use crate::{FigureView, Words};

/// What the pages for a new character show, and those for a new level.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CreationView {
    /// The figures that a new character starts from, from the left to the right. There are none for a new level.
    pub candidates: Vec<CandidateView>,
    /// The character that the player is working on.
    pub draft: Option<DraftView>,
}

/// A figure that a new character starts from.
#[derive(Clone, Debug, PartialEq)]
pub struct CandidateView {
    /// The row in `classes.2da`.
    pub class: u8,
    /// Whether it is a man or a woman.
    pub gender: Gender,
    /// What it looks like.
    pub figure: FigureView,
}

/// A character that the player is working on.
#[derive(Clone, Debug, PartialEq)]
pub struct DraftView {
    /// How it is made.
    pub way: Way,
    /// The steps to take, in their order. There are none before the player has chosen between quick and custom.
    pub steps: Vec<Step>,
    /// The position of the step that comes next. Those before it are done.
    pub next: usize,
    /// Its name, which is empty until the player gives it one.
    pub name: Words,
    /// Whether it is a man or a woman.
    pub gender: Gender,
    /// The row in `classes.2da` of the class that gets the level.
    pub class: u8,
    /// The level of the character with the new one.
    pub level: u8,
    /// From 0, which is dark, to 100.
    pub alignment: u8,
    /// The picture of the face.
    pub portrait: ResRef,
    /// What it looks like.
    pub figure: FigureView,
    /// The numbers on the main page. There are none before they are decided.
    pub numbers: Option<DraftNumbers>,
    /// The faces that a new character can have.
    pub faces: Vec<FaceView>,
    /// Which of them it has.
    pub face: usize,
    /// A name that the game has made up.
    pub suggested_name: String,
    /// Strength, dexterity, constitution, intelligence, wisdom and charisma.
    pub abilities: [ScoreView; 6],
    /// How many points are left for them.
    pub ability_points: u8,
    /// The skills, by their rows in `skills.2da`.
    pub skills: Vec<RankView>,
    /// How many points are left for them.
    pub skill_points: u16,
    /// The feats, by their rows in `feat.2da`.
    pub feats: LearningView,
    /// The Force powers, by their rows in `spells.2da`.
    pub powers: LearningView,
}

/// How a character is made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum Way {
    /// The player hasn't chosen yet.
    #[default]
    Undecided,
    /// The player only chooses a face and a name.
    Quick,
    /// The player chooses everything.
    Custom,
    /// Somebody who exists already gets a new level.
    Level,
}

/// Something to decide about a character.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum Step {
    /// Its face, and with it the whole figure.
    Portrait,
    /// Its abilities.
    Abilities,
    /// Its skills.
    Skills,
    /// Its feats.
    Feats,
    /// Its Force powers.
    Powers,
    /// Its name.
    Name,
    /// Nothing more: the game begins, or the level counts.
    Finish,
}

/// What the main page says about a character.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DraftNumbers {
    /// Strength, dexterity, constitution, intelligence, wisdom and charisma.
    pub abilities: [u8; 6],
    /// Its hit points when it is healthy.
    pub hit_points: i32,
    /// Its defence.
    pub defence: i32,
    /// Its saving throws: fortitude, reflex and will.
    pub saves: [i32; 3],
}

/// A face that a new character can have.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceView {
    /// The row in `portraits.2da`.
    pub portrait: u16,
    /// Its picture.
    pub picture: ResRef,
    /// The figure it belongs to.
    pub figure: FigureView,
}

/// An ability that points are spent on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScoreView {
    /// The score.
    pub score: u8,
    /// What it adds to rolls.
    pub modifier: i8,
    /// How many points the next one costs.
    pub cost: u8,
    /// Whether it can't get any lower.
    pub is_lowest: bool,
    /// Whether it can't get any higher, however many points are left.
    pub is_highest: bool,
}

/// A skill that points are spent on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RankView {
    /// The rank.
    pub rank: i8,
    /// The highest rank it can have at this level.
    pub limit: i8,
    /// How many points the next rank costs.
    pub cost: u8,
    /// Whether it belongs to a class of the character.
    pub is_class_skill: bool,
    /// Whether it can't get any lower.
    pub is_lowest: bool,
    /// Why this character can't learn it, as the number of a text.
    pub refusal: Option<u32>,
}

/// The feats or Force powers that a character chooses from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LearningView {
    /// All that are shown, in chains of up to three that build on each other.
    pub chains: Vec<Vec<LearnableView>>,
    /// How many can still be chosen.
    pub left: u8,
    /// Those that come with the level by themselves.
    pub granted: Vec<u16>,
    /// Those that the game would choose.
    pub recommended: Vec<u16>,
}

/// A feat or a Force power.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LearnableView {
    /// The row in its table.
    pub number: u16,
    /// How far the character is with it.
    pub progress: Progress,
}

/// How far a character is with a feat or a Force power (K1 0x006f2d30, 0x006f1280).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    /// It can be chosen now.
    Available,
    /// The player has just chosen it.
    Chosen,
    /// The character had it before.
    Known,
    /// It comes with the level by itself.
    Granted,
    /// It needs something that the character doesn't have.
    OutOfReach,
    /// Only the character that the player made can have it.
    Reserved,
}

/// Something the player does on the pages for a new character or a new level. The game ignores what isn't possible.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub enum CreationCommand {
    /// Take one of the figures, by its position in [`CreationView::candidates`].
    TakeCandidate(u8),
    /// Let the game choose everything but the face and the name.
    MakeQuickly,
    /// Choose everything.
    MakeByHand,
    /// Go back by one step: from the first one to the choice between quick and custom, and from there to the figures. A new
    /// level can't be left.
    GoBack,
    /// Forget everything but the figure and the name, and choose between quick and custom again.
    StartOver,
    /// Begin the next step anew: the player has opened its page, or left it without accepting.
    Restart,
    /// Take a face, by its row in `portraits.2da`. That step is done.
    TakePortrait(u16),
    /// Take a name. That step is done.
    TakeName(String),
    /// Make up another name.
    SuggestName,
    /// Spend points on an ability or a skill, whichever the next step is about.
    Raise(u8),
    /// Take the points back.
    Lower(u8),
    /// Choose a feat or a power, whichever the next step is about.
    Choose(u16),
    /// Take the choice back, and with it all that builds on it.
    Drop(u16),
    /// Make the choices of the next step as the game recommends them.
    Recommend,
    /// Keep the choices. The next step is done, and when it is the last one, the game begins or the level counts.
    Accept,
}
