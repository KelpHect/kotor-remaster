use std::mem;

use ke_frame::{CreationCommand, DraftView, FigureView, Step, Way};

use super::abilities::Abilities;
use super::idle::{Idle, STANDING};
use super::learning::Learning;
use super::name::Name;
use super::news::News;
use super::portrait::Portrait;
use super::skills::Skills;
use crate::{Adjust, Answer, Both, Learned, Look, Screen, Ui, color, figure};

/// The page from which a character is made step by step, with its figure and its numbers (K1 0x006eb420). A new level has the
/// same one (0x006e8ef0).
#[derive(Debug, Default)]
pub(super) struct MainPage {
    /// How the character is made. The panel at the right side follows from it.
    way: Way,
    /// For how long the page has been open.
    seconds: f32,
    /// What the figure of a new character does.
    idle: Option<(FigureView, Idle)>,
    /// What is said about the two ways: the text of the button that was lit last.
    description: u32,
    /// What the player hears of when the level is over.
    news: Vec<Learned>,
}

/// The labels with the scores, in the order of the abilities.
const SCORES: [&str; 6] = ["STR_AB_LBL", "DEX_AB_LBL", "CON_AB_LBL", "INT_AB_LBL", "WIS_AB_LBL", "CHA_AB_LBL"];
/// Those with the saving throws.
const SAVES: [&str; 3] = ["NEW_FORT_LBL", "NEW_REFL_LBL", "NEW_WILL_LBL"];

/// What the original never fills: how the numbers were before.
const UNUSED: [&str; 16] = [
    "OLD_LBL",
    "NEW_LBL",
    "OLD_VIT_LBL",
    "NEW_VIT_LBL",
    "VIT_ARROW_LBL",
    "OLD_DEF_LBL",
    "NEW_DEF_LBL",
    "DEF_ARROW_LBL",
    "OLD_FORT_LBL",
    "FORT_ARROW_LBL",
    "OLD_REFL_LBL",
    "REFL_ARROW_LBL",
    "OLD_WILL_LBL",
    "WILL_ARROW_LBL",
    "LBL_LEVEL",
    "LBL_LEVEL_VAL",
];

/// Texts by their places in the table of all texts: what is said about a quick and a custom character, and the question
/// whether to begin again.
const ABOUT_QUICK: u32 = 241;
const ABOUT_CUSTOM: u32 = 242;
const ASK_START_OVER: u32 = 48541;

/// Opens the page as soon as the player can choose what a new level brings. [`Command::LevelUp`](ke_frame::Command::LevelUp)
/// asks the game for that, and some scripts do.
pub(crate) fn follow_levels(ui: &mut Ui) {
    if ui.draft().is_some_and(|draft| draft.way == Way::Level) {
        ui.open_once(MainPage { way: Way::Level, ..MainPage::default() });
    }
}

impl MainPage {
    /// Shows who the character is and its numbers.
    fn show(&mut self, ui: &mut Ui, draft: &DraftView) {
        self.seconds += ui.seconds;
        let name = ui.words(&draft.name);
        ui.text("LBL_NAME", name);
        let class = ui.table("classes").and_then(|table| table.int(draft.class.into(), table.column("name")));
        let class = class.map(|name| ui.string(name as u32)).unwrap_or_default();
        ui.text("LBL_CLASS", class);
        ui.picture("PORTRAIT_LBL", draft.portrait.as_str());
        if draft.way == Way::Level {
            ui.title_level();
            ui.text("LBL_LEVEL_VAL", draft.level.to_string());
        }
        let numbers = draft.numbers;
        let mut show = |tag: &str, number: Option<i32>| {
            ui.text(tag, number.map(|number| number.to_string()).unwrap_or_default());
        };
        for (position, tag) in SCORES.into_iter().enumerate() {
            show(tag, numbers.map(|numbers| numbers.abilities[position].into()));
        }
        for (position, tag) in SAVES.into_iter().enumerate() {
            show(tag, numbers.map(|numbers| numbers.saves[position]));
        }
        show("LBL_VIT", numbers.map(|numbers| numbers.hit_points));
        show("LBL_DEF", numbers.map(|numbers| numbers.defence));

        let clips = if draft.way == Way::Level {
            vec![figure::stance(&draft.tag, draft.alignment, self.seconds)]
        } else {
            let (_, idle) = match self.idle.take() {
                Some(known) if known.0 == draft.figure => self.idle.insert(known),
                _ => self.idle.insert((draft.figure.clone(), Idle::new(&STANDING, &draft.figure))),
            };
            idle.advance(ui.seconds);
            idle.clips()
        };
        ui.stage("MODEL_LBL", figure::stage(&draft.figure, &draft.tag, draft.alignment, clips, self.seconds, 0.0));
    }

    /// The choice between a character that the game makes and one that the player makes (K1 0x006f09f0).
    fn choose_way(&mut self, ui: &mut Ui) {
        for (tag, command, about) in [
            ("QUICK_CHAR_BTN", CreationCommand::MakeQuickly, ABOUT_QUICK),
            ("CUST_CHAR_BTN", CreationCommand::MakeByHand, ABOUT_CUSTOM),
        ] {
            if ui.entered() == Some(tag) {
                self.description = about;
            }
            if ui.pressed(tag) {
                ui.create(command);
            }
        }
        let description = ui.string(self.description);
        ui.description("LB_DESC", &*description);
        if ui.cancels("BTN_BACK") {
            ui.create(CreationCommand::GoBack);
        }
    }

    /// The steps, of which the player can only take the next one (K1 0x006efc10, 0x006eefd0, 0x006ee0e0).
    fn show_steps(&mut self, ui: &mut Ui, draft: &DraftView) {
        for (row, step) in (1..).zip(rows(self.way)) {
            let [ring, number, name] = ["LBL_", "LBL_NUM", "BTN_STEPNAME"].map(|tag| format!("{tag}{row}"));
            let Some(position) = draft.steps.iter().position(|other| other == step) else {
                [ring, number, name].iter().for_each(|tag| ui.hide(tag));
                continue;
            };
            ui.text(&number, (position + 1).to_string());
            if position != draft.next {
                ui.disable(&number);
                ui.disable(&name);
                ui.color(&number, color::SWITCHED_OFF);
                // A button that is off isn't darker by itself (K1 0x00418db0), and brighter in K2 (0x0041a210).
                ui.color(&name, Both(color::PLAIN.0, color::SWITCHED_OFF.1));
                // K2 tells those that are done from those to come only for a new character (0x009145e0, 0x009159e0, 0x00903f40).
                if ui.of_game(Both(false, true)) && (position < draft.next || self.way == Way::Level) {
                    ui.tint(&name, color::FRAME);
                }
                continue;
            }
            ui.light(&ring);
            ui.mark(&number);
            ui.activate(&name);
            if ui.pressed(&name) {
                self.take(ui, *step, draft);
            }
        }
        if draft.next == 0 {
            ui.disable("BTN_BACK");
            let is_custom = self.way == Way::Custom && ui.of_game(Both(false, true));
            ui.color("BTN_BACK", if is_custom { color::FRAME } else { color::DISABLED });
            if !is_custom && ui.of_game(Both(false, true)) {
                ui.tint("BTN_BACK", color::FRAME);
            }
        }
        if ui.cancels("BTN_BACK") {
            ui.create(CreationCommand::GoBack);
        }
        // Nobody gets out of a level (K1 0x006e7b40).
        if self.way != Way::Level {
            self.cancel(ui, draft);
        } else if ui.has("BTN_CANCEL") {
            ui.hide("BTN_CANCEL");
        }
    }

    /// Opens the page for a step.
    fn take(&mut self, ui: &mut Ui, step: Step, draft: &DraftView) {
        match step {
            Step::Portrait => ui.open(Portrait::default()),
            Step::Abilities => ui.open(Abilities::default()),
            Step::Skills => ui.open(Skills::default()),
            Step::Feats => ui.open(Learning::feats()),
            Step::Powers => ui.open(Learning::powers()),
            Step::Name => ui.open(Name::default()),
            Step::Finish => {
                // Feats that come by themselves are news when no page has told of them.
                if self.way == Way::Level && ui.of_game(Both(true, false)) {
                    self.news = untold(draft, Step::Feats);
                }
                ui.create(CreationCommand::Accept);
            }
        }
    }

    /// Asks before everything is forgotten, unless there is nothing yet (K1 0x006ef6a0).
    fn cancel(&self, ui: &mut Ui, draft: &DraftView) {
        let agrees = ui.answer() == Some(Answer::Yes);
        let is_pressed = ui.pressed("BTN_CANCEL");
        if agrees || is_pressed && draft.next == 0 {
            ui.create(CreationCommand::StartOver);
        } else if is_pressed {
            let question = ui.string(ASK_START_OVER);
            ui.ask(question);
        }
    }
}

/// The feats or powers that come with a level and that no page for a step tells of.
fn untold(draft: &DraftView, step: Step) -> Vec<Learned> {
    match step {
        _ if draft.steps.contains(&step) => vec![],
        Step::Powers => draft.granted_powers.iter().map(|power| Learned::Power(*power)).collect(),
        _ => draft.granted.iter().map(|feat| Learned::Feat(*feat)).collect(),
    }
}

/// The steps that the rows of a panel stand for.
fn rows(way: Way) -> &'static [Step] {
    match way {
        Way::Undecided => &[],
        Way::Quick => &[Step::Portrait, Step::Name, Step::Finish],
        Way::Custom => &[Step::Portrait, Step::Abilities, Step::Skills, Step::Feats, Step::Name, Step::Finish],
        Way::Level => &[Step::Abilities, Step::Skills, Step::Feats, Step::Powers, Step::Finish],
    }
}

impl Screen for MainPage {
    fn look(&self) -> Look {
        let (parts, first): (&[&str], _) = match self.way {
            Way::Undecided => (&["qorcpnl"], "QUICK_CHAR_BTN"),
            Way::Quick => (&["quickpnl"], ""),
            Way::Custom => (&["custpnl"], ""),
            Way::Level => (&["leveluppnl"], ""),
        };
        // Only a new level says which one it is.
        let unused = if self.way == Way::Level { &UNUSED[..14] } else { &UNUSED };
        let fleeting = &["BTN_BACK", "BTN_CANCEL"];
        let stops_game = self.way == Way::Level;
        Look { layout: "maincg", parts, first, fleeting, unused, backdrop: Some("back"), stops_game, ..Look::default() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        for tag in ["QUICK_CHAR_BTN", "CUST_CHAR_BTN"] {
            layout.pulse_frame(tag);
        }
        for row in 1..=rows(self.way).len() {
            layout.pulse_filling(&format!("LBL_{row}"));
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(draft) = ui.draft() else {
            ui.close();
            if let Some(news) = News::granted(mem::take(&mut self.news)) {
                ui.open(news);
            }
            return;
        };
        if draft.way != self.way {
            ui.close();
            ui.open(Self { way: draft.way, ..mem::take(self) });
            return;
        }
        // K2 tells of these news first, and of powers after feats (0x00903ba0).
        if ui.is_first && self.way == Way::Level && ui.of_game(Both(false, true)) {
            for step in [Step::Powers, Step::Feats] {
                if let Some(news) = News::granted(untold(draft, step)) {
                    ui.open(news);
                }
            }
        }
        self.show(ui, draft);
        if self.way == Way::Undecided {
            self.choose_way(ui);
        } else {
            self.show_steps(ui, draft);
        }
    }
}
