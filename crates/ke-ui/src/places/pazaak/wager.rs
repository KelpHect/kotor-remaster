use ke_frame::{Command, PazaakMove, PazaakStage};

use super::REALLY_LEAVE;
use crate::places::leaves;
use crate::{Answer, Direction, Look, Screen, Sound, Ui, color};

/// The question for the wager, a box over the page for the side deck (K1 0x0067f000).
#[derive(Debug)]
pub(super) struct Wager {
    amount: i32,
    /// The button that the player holds down, and how many seconds until it acts again.
    held: Option<(&'static str, f32)>,
}

/// "At most" and "You have", but for the numbers.
const MOST: u32 = 32321;
const CREDITS: u32 = 38600;

/// Seconds until a held button acts again, the first time and then (K1 0x0067e800, 0x0067f000).
const FIRST_WAIT: f32 = 0.5;
const NEXT_WAIT: f32 = 1.0 / 15.0;

const WAGER: &str = "BTN_WAGER";
/// Both buttons, and by how much they change the amount.
const STEPS: [(&str, i32); 2] = [("BTN_LESS", -1), ("BTN_MORE", 1)];

impl Wager {
    /// Begins with the most that is allowed.
    pub(super) fn of(most: i32) -> Self {
        Self { amount: most, held: None }
    }

    /// How often and in which direction the player changes the amount right now.
    fn step(&mut self, ui: &mut Ui) -> i32 {
        let before = self.held.take();
        for (button, step) in STEPS {
            if ui.is_held(button) {
                let Some((_, mut wait)) = before.filter(|(tag, _)| *tag == button) else {
                    self.held = Some((button, FIRST_WAIT));
                    return step;
                };
                let mut steps = 0;
                wait -= ui.seconds;
                while wait < 0.0 {
                    wait += NEXT_WAIT;
                    steps += step;
                }
                self.held = Some((button, wait));
                return steps;
            }
            if ui.accepts() && ui.pressed(button) {
                return step;
            }
        }
        match STEPS.iter().map(|(button, _)| *button).chain([WAGER]).find_map(|tag| ui.beyond(tag)) {
            Some(Direction::Up | Direction::Right) => 1,
            Some(Direction::Down | Direction::Left) => -1,
            None => 0,
        }
    }
}

impl Screen for Wager {
    fn look(&self) -> Look {
        Look {
            layout: "pazaakwager",
            first: WAGER,
            fleeting: &["BTN_LESS", "BTN_MORE", WAGER, "BTN_QUIT"],
            boxes: Some(color::GOLD_FRAME),
            ..Look::default()
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let stage = ui.game.pazaak.as_ref().map(|game| &game.stage);
        let Some(PazaakStage::Wager { most, credits }) = stage else { return ui.close() };
        for (name, button) in [(MOST, "BTN_MORE"), (CREDITS, "BTN_LESS")] {
            let name = ui.string(name);
            ui.name(button, name);
        }
        // K1 0x0067e150.
        let amount = (self.amount + self.step(ui)).clamp(1, (*most).max(1));
        if amount != self.amount {
            self.amount = amount;
            ui.play(Sound::ENTER);
        }
        ui.text("LBL_WAGERVAL", self.amount.to_string());
        let limits = format!("{} {most}\n{} {credits}", ui.string(MOST), ui.string(CREDITS));
        ui.text("LBL_MAXIMUM", limits);

        if ui.pressed(WAGER) {
            ui.command(Command::Pazaak(PazaakMove::Wager(self.amount)));
        }
        if leaves(ui, Some("BTN_QUIT")) {
            let question = ui.string(REALLY_LEAVE);
            ui.ask(question);
        }
        if ui.answer() == Some(Answer::Yes) {
            ui.command(Command::Pazaak(PazaakMove::Leave));
        }
    }
}
