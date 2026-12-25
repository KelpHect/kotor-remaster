use ke_frame::{CreationCommand, Lesson, ScoreView, StepView, Way};

use crate::{Direction, Look, PadButton, Screen, Sound, Ui, color};

/// The page on which points are spent on abilities (K1 0x006f7600).
#[derive(Debug, Default)]
pub(super) struct Abilities {
    /// The position in [`ROWS`] of the ability that the player is at.
    row: usize,
}

/// The begin of the tags of an ability, its position in [`StepView::Abilities`], and the text about it.
const ROWS: [(&str, usize, u32); 6] =
    [("STR", 0, 222), ("DEX", 1, 223), ("CON", 2, 224), ("WIS", 4, 225), ("INT", 3, 226), ("CHA", 5, 227)];

/// Texts by their places in the table of all texts: that a score can't be lower or higher, and that points are left.
const LOWEST: u32 = 42180;
const HIGHEST: u32 = 42181;
const POINTS_LEFT: u32 = 48217;

const LESSON: Lesson = Lesson(16);

impl Abilities {
    /// Gives a point back (K1 0x006f8480).
    fn lower(ui: &mut Ui, ability: usize, score: &ScoreView) {
        ui.play(Sound::ENTER);
        if !score.is_lowest {
            ui.create(CreationCommand::Lower(ability as u8));
        } else if ui.draft().is_some_and(|draft| draft.way != Way::Level) {
            ui.refuse(LOWEST);
        }
    }

    /// Spends points (K1 0x006f8670).
    fn raise(ui: &mut Ui, ability: usize, score: &ScoreView, points: u8) {
        ui.play(Sound::ENTER);
        if score.is_highest && points > 0 {
            ui.refuse(HIGHEST);
        } else if score.cost <= points {
            ui.create(CreationCommand::Raise(ability as u8));
        }
    }
}

/// What a score adds to rolls.
fn modifier(score: &ScoreView) -> String {
    match score.modifier {
        0 => "-".to_owned(),
        modifier => format!("{modifier:+}"),
    }
}

impl Screen for Abilities {
    fn look(&self) -> Look {
        Look {
            layout: "abchrgen",
            first: "STR_POINTS_BTN",
            fleeting: &[
                "STR_MINUS_BTN",
                "STR_PLUS_BTN",
                "DEX_MINUS_BTN",
                "DEX_PLUS_BTN",
                "CON_MINUS_BTN",
                "CON_PLUS_BTN",
                "WIS_MINUS_BTN",
                "WIS_PLUS_BTN",
                "INT_MINUS_BTN",
                "INT_PLUS_BTN",
                "CHA_MINUS_BTN",
                "CHA_PLUS_BTN",
                "BTN_RECOMMENDED",
                "BTN_ACCEPT",
                "BTN_BACK",
            ],
            backdrop: Some("back"),
            ..Look::default()
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(StepView::Abilities(scores, points)) = ui.step_choice() else { return ui.close() };
        if ui.is_first {
            ui.teach(LESSON);
        }
        ui.title_level();
        ui.text("REMAINING_SELECTIONS_LBL", points.to_string());
        for (row, (name, ability, about)) in ROWS.into_iter().enumerate() {
            let score = &scores[ability];
            let [label, value, minus, plus] =
                ["LBL", "POINTS_BTN", "MINUS_BTN", "PLUS_BTN"].map(|part| format!("{name}_{part}"));
            if ui.entered() == Some(&value) {
                self.row = row;
            }
            ui.text(&value, score.score.to_string());
            // K2 has one for each.
            let bonus = format!("LBL_BONUS_{name}");
            if ui.has(&bonus) {
                ui.text(&bonus, modifier(score));
            }
            for (tag, is_gone) in [(&minus, score.is_lowest), (&plus, score.is_highest)] {
                ui.name(tag, format!("{} {}", if *tag == minus { "-" } else { "+" }, name));
                if is_gone {
                    ui.hide(tag);
                }
            }
            if self.row != row {
                ui.color(&label, color::PLAIN);
                ui.color(&value, color::PLAIN);
                continue;
            }
            ui.mark(&label);
            ui.text("COST_POINTS_LBL", score.cost.to_string());
            if ui.has("LBL_ABILITY_MOD") {
                ui.text("LBL_ABILITY_MOD", modifier(score));
            }
            let about = ui.string(about);
            ui.description("LB_DESC", &*about);
            let key = ui.beyond(&value);
            if ui.pressed(&minus) || key == Some(Direction::Left) {
                Self::lower(ui, ability, score);
            }
            if ui.pressed(&plus) || key == Some(Direction::Right) {
                Self::raise(ui, ability, score, *points);
            }
        }
        if ui.pressed_or("BTN_RECOMMENDED", PadButton::Y) {
            ui.create(CreationCommand::Recommend);
        }
        if ui.accepts() || ui.pressed("BTN_ACCEPT") {
            if *points > 0 {
                ui.refuse(POINTS_LEFT);
            } else {
                ui.create(CreationCommand::Accept);
                ui.close();
            }
        }
        if ui.cancels("BTN_BACK") {
            ui.create(CreationCommand::Forget);
            ui.close();
        }
    }
}
