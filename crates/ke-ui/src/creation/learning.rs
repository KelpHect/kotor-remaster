use ke_frame::{CreationCommand, LearnableView, LearningView, Lesson, Progress, StepView};

use super::news::News;
use crate::{AbilityState, Adjust, Both, Learned, Look, PadButton, Row, Screen, Ui, color};

/// The page for feats (K1 0x006f3d60) and the one for Force powers (0x006f2180).
#[derive(Debug)]
pub(super) struct Learning {
    kind: &'static Kind,
    /// Whether the player still has to hear what comes with the level by itself.
    has_news: bool,
}

/// What differs between the two pages.
#[derive(Debug)]
struct Kind {
    layout: &'static str,
    /// The list, the name of what is chosen in it, and how many can still be chosen.
    list: &'static str,
    name: &'static str,
    left: &'static str,
    /// The buttons.
    select: &'static str,
    recommend: &'static str,
    accept: &'static str,
    back: &'static str,
    fleeting: &'static [&'static str],
    /// Whether the key to accept picks what is chosen in the list, instead of leaving the page.
    accepting_picks: bool,
    lesson: Lesson,
    learned: fn(u16) -> Learned,
    /// Texts by their places in the table of all texts: what is learned here, that no more can be chosen, that the character
    /// has it already, that it needs something else first, that there is more to choose, and which are recommended.
    noun: u32,
    none_left: u32,
    known: u32,
    out_of_reach: u32,
    more_to_choose: u32,
    recommended: u32,
}

const FEATS: Kind = Kind {
    layout: "ftchrgen",
    list: "LB_FEATS",
    name: "LBL_NAME",
    left: "STD_REMAINING_SELECTIONS_LBL",
    select: "BTN_SELECT",
    recommend: "BTN_RECOMMENDED",
    accept: "BTN_ACCEPT",
    back: "BTN_BACK",
    fleeting: &["BTN_SELECT", "BTN_RECOMMENDED", "BTN_ACCEPT", "BTN_BACK"],
    accepting_picks: true,
    lesson: Lesson(18),
    learned: Learned::Feat,
    noun: 42487,
    none_left: 42530,
    known: 42182,
    out_of_reach: 42184,
    more_to_choose: 48215,
    recommended: 42256,
};

const POWERS: Kind = Kind {
    layout: "pwrlvlup",
    list: "LB_POWERS",
    name: "LBL_POWER",
    left: "REMAINING_SELECTIONS_LBL",
    select: "SELECT_BTN",
    recommend: "RECOMMENDED_BTN",
    accept: "ACCEPT_BTN",
    back: "BACK_BTN",
    fleeting: &["SELECT_BTN", "RECOMMENDED_BTN", "ACCEPT_BTN", "BACK_BTN"],
    accepting_picks: false,
    lesson: Lesson(19),
    learned: Learned::Power,
    noun: 42488,
    none_left: 42529,
    known: 42185,
    out_of_reach: 42186,
    more_to_choose: 48210,
    recommended: 42257,
};

/// More texts: what the button does, that a feat comes by itself, and that a power is for the player's own character.
const ADD: u32 = 38455;
const REMOVE: u32 = 38456;
const GRANTED: u32 = 42183;
const RESERVED: u32 = 42470;

impl Learning {
    /// The page for feats.
    pub(super) fn feats() -> Self {
        Self { kind: &FEATS, has_news: false }
    }

    /// The page for Force powers.
    pub(super) fn powers() -> Self {
        Self { kind: &POWERS, has_news: false }
    }

    /// Chooses something or takes the choice back, or says why that isn't possible (K1 0x006f3c20, 0x006f2030).
    fn pick(&self, ui: &mut Ui, picked: LearnableView, left: u8) {
        let reason = match picked.progress {
            Progress::Available if left > 0 => return ui.create(CreationCommand::Choose(picked.number)),
            Progress::Chosen => return ui.create(CreationCommand::Drop(picked.number)),
            Progress::Available => self.kind.none_left,
            Progress::Known => self.kind.known,
            Progress::Granted => GRANTED,
            Progress::OutOfReach => self.kind.out_of_reach,
            Progress::Reserved => RESERVED,
        };
        ui.refuse(reason);
    }

    /// Fills the list. Gives back what is chosen in it, and whether the player has pressed that.
    fn show(&self, ui: &mut Ui, learning: &LearningView) -> (Option<LearnableView>, bool) {
        let kind = self.kind;
        let mut rows: Vec<Row> = Vec::with_capacity(learning.chains.len());
        for chain in &learning.chains {
            rows.push(ui.chain(chain.iter().map(|it| ((kind.learned)(it.number), state(it.progress)))));
        }
        let is_pressed = ui.list(kind.list, &rows).is_some();
        let (row, column) = (ui.chosen(kind.list), ui.column(kind.list));
        (row.and_then(|row| learning.chains.get(row)?.get(column)).copied(), is_pressed)
    }
}

/// How the list shows something.
fn state(progress: Progress) -> AbilityState {
    match progress {
        Progress::Available => AbilityState::Available,
        Progress::Chosen => AbilityState::Chosen,
        Progress::Known | Progress::Granted => AbilityState::Known,
        Progress::OutOfReach | Progress::Reserved => AbilityState::OutOfReach,
    }
}

impl Screen for Learning {
    fn look(&self) -> Look {
        let Kind { layout, list: first, fleeting, .. } = *self.kind;
        Look { layout, first, fleeting, backdrop: Some("back"), ..Look::default() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.choose_by_click(self.kind.list);
    }

    fn update(&mut self, ui: &mut Ui) {
        let kind = self.kind;
        let learning = match ui.step_choice() {
            Some(StepView::Feats(feats)) if kind.accepting_picks => feats,
            Some(StepView::Powers(powers)) if !kind.accepting_picks => powers,
            _ => return ui.close(),
        };
        let Some(draft) = ui.draft() else { return };
        let granted = if kind.accepting_picks { &draft.granted } else { &draft.granted_powers };
        if ui.is_first {
            // The originals only explain feats when there are news (K1 0x006f2f30, K2 0x0090ad90), and K2 does the same with
            // powers (0x00908460).
            self.has_news = !granted.is_empty();
            if self.has_news || !kind.accepting_picks && ui.of_game(Both(true, false)) {
                ui.teach(kind.lesson);
            }
        } else if self.has_news && ui.is_top {
            self.has_news = false;
            if let Some(news) = News::granted(granted.iter().map(|it| (kind.learned)(*it)).collect()) {
                ui.open(news);
            }
        }
        // The page for powers keeps its title.
        if kind.accepting_picks {
            ui.title_level();
        }
        ui.text(kind.left, learning.left.to_string());

        let (chosen, is_pressed) = self.show(ui, learning);
        let accepts = ui.accepts();
        if let Some(chosen) = chosen {
            let about = ui.about((kind.learned)(chosen.number));
            ui.text(kind.name, about.name);
            ui.description("LB_DESC", &*about.description);
            let adds = matches!(chosen.progress, Progress::Available | Progress::OutOfReach | Progress::Reserved);
            let works = matches!(chosen.progress, Progress::Available | Progress::Reserved | Progress::Chosen);
            let [verb, noun] = [if adds { ADD } else { REMOVE }, kind.noun].map(|text| ui.string(text));
            ui.text(kind.select, format!("{verb} {noun}"));
            if works {
                ui.color(kind.select, color::PLAIN);
            } else {
                ui.color(kind.select, color::OFF);
                ui.tint(kind.select, color::GRAY_FRAME);
            }
            if ui.pressed(kind.select) || is_pressed && (kind.accepting_picks || !accepts) {
                self.pick(ui, chosen, learning.left);
            }
        }
        if ui.pressed_or(kind.recommend, PadButton::Y) {
            ui.create(CreationCommand::Recommend);
            let recommended = learning.recommended.iter().map(|number| (kind.learned)(*number)).collect();
            ui.open(News::new(kind.recommended, recommended));
        }
        if ui.pressed(kind.accept) || accepts && !kind.accepting_picks {
            let mut all = learning.chains.iter().flatten();
            let is_open = |it: &LearnableView| matches!(it.progress, Progress::Available | Progress::Reserved);
            if learning.left > 0 && all.any(is_open) {
                ui.refuse(kind.more_to_choose);
            } else {
                ui.create(CreationCommand::Accept);
                ui.close();
            }
        }
        if ui.cancels(kind.back) {
            ui.create(CreationCommand::Forget);
            ui.close();
        }
    }
}
