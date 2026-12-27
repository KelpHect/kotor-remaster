use std::mem;

use ke_frame::{CreationCommand, Lesson, RankView, Refusal, StepView};

use crate::{Answer, Both, Direction, Learned, Look, PadButton, Screen, Sound, Ui, color};

/// The page on which points are spent on skills (K1 0x006f51d0).
#[derive(Debug, Default)]
pub(super) struct Skills {
    /// The skill that the player is at.
    skill: usize,
    /// Whether the player was asked to keep the rest of the points.
    is_asking: bool,
}

/// The begins of the tags of a skill, in the order of `skills.2da`: of its label and number, and of its two buttons.
const TAGS: [(&str, &str); 8] = [
    ("COMPUTER_USE", "COM"),
    ("DEMOLITIONS", "DEM"),
    ("STEALTH", "STE"),
    ("AWARENESS", "AWA"),
    ("PERSUADE", "PER"),
    ("REPAIR", "REP"),
    ("SECURITY", "SEC"),
    ("TREAT_INJURY", "TRE"),
];

/// Texts by their places in the table of all texts: the two kinds of skills, the highest rank of each, that there are too few
/// points, who can't learn a skill, and the question whether to go on with points left.
const CLASS_SKILL: u32 = 38152;
const OTHER_SKILL: u32 = 38153;
const CLASS_LIMIT: u32 = 42178;
const OTHER_LIMIT: u32 = 42179;
const TOO_FEW_POINTS: u32 = 42464;
const NOT_FOR_COMPANIONS: u32 = 42469;
const NOT_FOR_DROIDS: u32 = 42471;
const ASK_TO_SAVE_POINTS: u32 = 41815;

const LESSON: Lesson = Lesson(17);

impl Skills {
    /// Buys a rank, or says why that isn't possible (K1 0x006f6570).
    fn raise(ui: &mut Ui, skill: usize, rank: &RankView, points: u16) {
        ui.play(Sound::ENTER);
        match rank.refusal {
            Some(Refusal::Companion) => ui.refuse(NOT_FOR_COMPANIONS),
            Some(Refusal::Droid) => ui.refuse(NOT_FOR_DROIDS),
            None if points < rank.cost.into() => ui.refuse(TOO_FEW_POINTS),
            None if rank.rank >= rank.limit => {
                let reason = if rank.is_class_skill { CLASS_LIMIT } else { OTHER_LIMIT };
                let reason = ui.phrase(reason, &[&rank.limit.to_string()]);
                ui.tell(reason);
            }
            None => ui.create(CreationCommand::Raise(skill as u8)),
        }
    }
}

impl Screen for Skills {
    fn look(&self) -> Look {
        Look {
            layout: "skchrgen",
            first: "COMPUTER_USE_POINTS_BTN",
            fleeting: &[
                "COM_MINUS_BTN",
                "COM_PLUS_BTN",
                "DEM_MINUS_BTN",
                "DEM_PLUS_BTN",
                "STE_MINUS_BTN",
                "STE_PLUS_BTN",
                "AWA_MINUS_BTN",
                "AWA_PLUS_BTN",
                "PER_MINUS_BTN",
                "PER_PLUS_BTN",
                "REP_MINUS_BTN",
                "REP_PLUS_BTN",
                "SEC_MINUS_BTN",
                "SEC_PLUS_BTN",
                "TRE_MINUS_BTN",
                "TRE_PLUS_BTN",
                "BTN_RECOMMENDED",
                "BTN_ACCEPT",
                "BTN_BACK",
            ],
            backdrop: Some("back"),
            ..Look::default()
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(StepView::Skills(ranks, points)) = ui.step_choice() else { return ui.close() };
        if ui.is_first {
            ui.teach(LESSON);
        }
        ui.title_level();
        ui.text("REMAINING_SELECTIONS_LBL", points.to_string());
        for (skill, ((name, short), rank)) in TAGS.into_iter().zip(ranks).enumerate() {
            let [label, value] = ["LBL", "POINTS_BTN"].map(|part| format!("{name}_{part}"));
            let [minus, plus] = ["MINUS_BTN", "PLUS_BTN"].map(|part| format!("{short}_{part}"));
            if ui.entered() == Some(&value) {
                self.skill = skill;
            }
            ui.text(&value, rank.rank.to_string());
            let is_chosen = self.skill == skill;
            if is_chosen {
                ui.mark(&label);
            }
            // K2 shows what is cheap for the character in another color, also when it is chosen (0x0090f610).
            let is_cheap = rank.cost == 1 && ui.of_game(Both(false, true));
            let color = match rank.refusal {
                Some(_) if !(is_chosen && is_cheap) => Some(color::DISABLED),
                _ if is_cheap => Some(color::OWNED),
                _ => (!is_chosen).then_some(color::PLAIN),
            };
            if let Some(color) = color {
                ui.color(&label, color);
                ui.color(&value, color);
            }
            let about = ui.about(Learned::Skill(skill as u16));
            for (tag, sign, is_gone) in
                [(&minus, "-", rank.is_lowest), (&plus, "+", rank.refusal.is_some() || rank.rank >= rank.limit)]
            {
                ui.name(tag, format!("{sign} {}", about.name));
                if is_gone {
                    ui.hide(tag);
                }
            }
            if !is_chosen {
                continue;
            }
            let kind = ui.string(if rank.is_class_skill { CLASS_SKILL } else { OTHER_SKILL });
            ui.text("CLASSSKL_LBL", kind);
            if rank.is_class_skill && ui.of_game(Both(false, true)) {
                ui.color("CLASSSKL_LBL", color::OWNED);
            }
            ui.text("COST_POINTS_LBL", rank.cost.to_string());
            ui.description("LB_DESC", &*about.description);
            let key = ui.beyond(&value);
            if ui.pressed(&minus) || key == Some(Direction::Left) {
                ui.play(Sound::ENTER);
                ui.create(CreationCommand::Lower(skill as u8));
            }
            if ui.pressed(&plus) || key == Some(Direction::Right) {
                Self::raise(ui, skill, rank, *points);
            }
        }
        if ui.pressed_or("BTN_RECOMMENDED", PadButton::Y) {
            ui.create(CreationCommand::Recommend);
        }
        // Every box answers, also one that only says something.
        let answer = ui.answer();
        let agrees = answer.is_some() && mem::take(&mut self.is_asking) && answer == Some(Answer::Yes);
        let accepts = ui.accepts() || ui.pressed("BTN_ACCEPT");
        if agrees || accepts && *points == 0 {
            ui.create(CreationCommand::Accept);
            ui.close();
        } else if accepts {
            let question = ui.string(ASK_TO_SAVE_POINTS);
            ui.ask(question);
            self.is_asking = true;
        }
        if ui.cancels("BTN_BACK") {
            ui.create(CreationCommand::Forget);
            ui.close();
        }
    }
}
