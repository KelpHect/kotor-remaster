//! A new character, or a new level of somebody, while the player makes the choices.
//!
//! The pages of the interface show what `view` gives and send a command for every click. What the player has chosen is kept
//! here and nowhere else. A step starts anew when it comes next, so nothing is won or lost on the way forward and back.

mod draft;
mod names;
mod numbers;
mod view;

use ke_formats::gff::Gender;
use ke_formats::objects::Portrait;
use ke_formats::{Game, ResRef};
use ke_frame::{CreationCommand, ObjectId, Step, Way};
use ke_reflect::Reflect;
use ke_rules::{ClassId, Equipment, Sheet};
use ke_script::Action;

use crate::area::Destination;
use crate::content::Content;
use crate::object::{Creature, Kind, Object};
use crate::party::Membership;
use crate::random::Random;
use crate::script::{Ctx, Table};
use crate::{growth, module, portrait};
use draft::{Choices, Draft, Subject};
pub(crate) use view::view;

/// What the player is working on: a new character or a new level.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Creation {
    /// The figures that a new character starts from. There are none for a new level.
    candidates: Vec<Candidate>,
    draft: Option<Draft>,
}

/// A figure that a new character starts from.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "CharacterFigure")]
struct Candidate {
    class: ClassId,
    gender: Gender,
    /// The row of its face in `portraits.2da`.
    portrait: u16,
}

/// A new character on which everything is decided.
#[derive(Clone, Debug, PartialEq)]
pub struct NewCharacter {
    /// Its name.
    pub name: String,
    /// Whether it is a man or a woman.
    pub gender: Gender,
    /// The row of its face in `portraits.2da`.
    pub portrait: u16,
    /// The row in `appearance.2da`.
    pub appearance: u16,
    /// What it is and knows.
    pub sheet: Sheet,
}

impl NewCharacter {
    /// A character for which the game chooses everything. It has the first of the faces and no name. `None` when a table is
    /// missing.
    pub fn quick(content: &Content, class: ClassId, gender: Gender) -> Option<Self> {
        let portrait = *portrait::choices(content, gender).first()?;
        let rules = content.rules()?;
        let sheet = Choices::recommended(rules, class)?.first_level(rules, class)?.finish();
        Self::new(content, Candidate { class, gender, portrait }, String::new(), sheet)
    }

    fn new(content: &Content, from: Candidate, name: String, sheet: Sheet) -> Option<Self> {
        let Candidate { class, gender, portrait } = from;
        Some(Self { name, gender, portrait, appearance: portrait::appearance(content, portrait, class)?, sheet })
    }

    /// The creature that it becomes. It has nothing on and no tag (K1 0x006123e0), and one of two voices (K1 0x007a2684, K2
    /// 0x00984b90). `None` when a table is missing.
    pub fn into_object(self, content: &Content) -> Option<Object> {
        let (hit_points, force_points) = {
            let nothing = Equipment::default();
            let creature = ke_rules::Creature::new(content.rules()?, &self.sheet, &nothing, &[]);
            (creature.max_hit_points(), creature.max_force_points())
        };
        let part = Creature {
            appearance: self.appearance.into(),
            portrait: Portrait::Row(self.portrait),
            gender: self.gender as i32,
            sound_set: Some(if self.gender == Gender::Female { 83 } else { 85 }),
            sheet: self.sheet,
            force_points,
            membership: Membership { made_by_player: true, ..Membership::default() },
            ..Creature::default()
        };
        let mut object = Object::new(Kind::Creature(Box::new(part)), "");
        object.name = content.written(&self.name);
        (object.hit_points, object.max_hit_points) = (hit_points, hit_points);
        Some(object)
    }
}

/// Starts with a new character.
pub(crate) fn begin(ctx: &mut Ctx<'_>) {
    let candidates = candidates(ctx.content, &mut ctx.world.random.creation);
    ctx.world.creation = Some(Creation { candidates, draft: None });
}

/// The six figures: three men and, the other way round, three women. Each has another face (K1 0x006dc3c0, 0x0073b690; K2
/// 0x008f92b0, 0x00984b90).
fn candidates(content: &Content, random: &mut Random) -> Vec<Candidate> {
    let [first, second, third] = match content.game() {
        Game::K1 => [ClassId::SCOUNDREL, ClassId::SCOUT, ClassId::SOLDIER],
        Game::K2 => [ClassId::JEDI_CONSULAR, ClassId::JEDI_SENTINEL, ClassId::JEDI_GUARDIAN],
    };
    let mut three = |gender, classes: [ClassId; 3]| {
        let mut faces = portrait::choices(content, gender);
        classes.map(|class| {
            let portrait = if faces.is_empty() { 0 } else { faces.remove(random.below(faces.len() as i32) as usize) };
            Candidate { class, gender, portrait }
        })
    };
    [three(Gender::Male, [first, second, third]), three(Gender::Female, [third, second, first])].concat()
}

/// Starts with a new level of somebody who has the experience for it.
pub(crate) fn begin_level(ctx: &mut Ctx<'_>, creature: ObjectId) {
    let draft = Draft::of_level(ctx.world, ctx.content, creature);
    if draft.is_none() {
        ke_log::warn!("{creature:?} can't have another level");
    }
    ctx.world.creation = draft.map(|draft| Creation { candidates: Vec::new(), draft: Some(draft) });
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::ShowLevelUpGUI, show_level_up_gui);
}

/// Lets the leader take a new level, unless somebody does so already. The screen for it stops the time (K1 0x00543870,
/// 0x0062dc00, 0x006b0bb0).
fn show_level_up_gui(ctx: &mut Ctx<'_>) -> bool {
    let is_free = ctx.world.creation.is_none();
    if is_free {
        begin_level(ctx, ctx.world.party.leader());
    }
    is_free
}

/// Does what the player wants on one of the pages. What isn't possible now is ignored.
pub(crate) fn obey(ctx: &mut Ctx<'_>, command: &CreationCommand) {
    // While the draft changes, it needs the rest of the world.
    let Some(mut creation) = ctx.world.creation.take() else { return };
    match (&mut creation.draft, command) {
        (None, CreationCommand::TakeCandidate(position)) => {
            let candidate = creation.candidates.get(usize::from(*position));
            creation.draft = candidate.map(|candidate| Draft::of_beginner(ctx, *position, *candidate));
        }
        // The player goes back to the main menu.
        (None, CreationCommand::GoBack) => return,
        (None, _) => {}
        (Some(draft), CreationCommand::GoBack) if draft.way == Way::Undecided => creation.draft = None,
        (Some(draft), CreationCommand::Accept) if draft.step() == Some(Step::Finish) => return finish(ctx, draft),
        (Some(draft), command) => {
            draft.change(ctx, command);
            // The figure keeps its new face when the player goes back to all six.
            if let Subject::Beginner(position, changed) = draft.subject
                && let Some(candidate) = creation.candidates.get_mut(usize::from(position))
            {
                *candidate = changed;
            }
        }
    }
    ctx.world.creation = Some(creation);
}

/// Lets the game begin with a new character, or gives somebody the level.
fn finish(ctx: &mut Ctx<'_>, draft: &Draft) {
    match draft.subject {
        Subject::Beginner(..) => {
            let character = draft.character(ctx.content).and_then(|character| character.into_object(ctx.content));
            if let Some(character) = character {
                module::add_player(ctx.world, character);
                ctx.world.destination = Some(first_module(ctx.content.game()));
            }
        }
        Subject::Creature(id) => {
            let rules = ctx.content.rules();
            let level = rules.and_then(|rules| draft.level(rules, ctx.content.game(), &ctx.world.objects));
            if let Some(sheet) = level.map(|level| level.finish()) {
                growth::take_level(ctx.world, ctx.content, id, sheet);
            }
        }
    }
}

/// Where a new game begins (K1 0x0067afb0, K2 0x00882230).
fn first_module(game: Game) -> Destination {
    let name = match game {
        Game::K1 => "end_m01aa",
        Game::K2 => "001ebo",
    };
    Destination::entry(ResRef::new(name).unwrap_or_default())
}
