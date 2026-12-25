use std::mem;

use ke_frame::{Command, CompanionView, PartyCommand};

use super::lessons;
use crate::{Adjust, Answer, Frame, Look, Screen, Ui, color};

/// Who travels along (K1 0x006bfa40). The map opens it, and scripts do.
#[derive(Debug, Default)]
pub struct PartySelection {
    /// The numbers of those who are chosen. Nobody has looked yet while it is empty.
    chosen: Option<Vec<u8>>,
    /// Whose name and picture are shown.
    shown: Option<usize>,
    /// Whether the player is asked if he is sure.
    asks: bool,
}

/// How many can come along.
const MOST: usize = 2;

/// The frame around somebody who is chosen, and around the others, who only have one while they are lit (K1 0x006be370).
const CHOSEN: Frame = Frame { plain: color::OWNED, strength: 1.0, lit: color::OWNED };
const NOT_CHOSEN: Frame = Frame { plain: color::LIT, strength: 0.0, lit: color::LIT };

/// How much of the picture is left of somebody who can't come.
const DIM: f32 = 0.25;

/// Texts by their places in the table of all texts.
mod texts {
    pub const NOBODY: u32 = 363;
    pub const LEVEL: u32 = 32154;
    pub const SURE: u32 = 38328;
    pub const SURE_ALONE: u32 = 38329;
    pub const ADD: u32 = 38455;
    pub const REMOVE: u32 = 38456;
    pub const CANT_COME: u32 = 42376;
    pub const HAS_TO_CHOOSE: u32 = 42405;
    pub const HAS_TO_COME: u32 = 42406;
}

fn tell(ui: &mut Ui, text: u32) {
    let text = ui.string(text);
    ui.tell(text);
}

impl PartySelection {
    /// Shows somebody's picture and name (K1 0x006bf5b0).
    fn show(ui: &mut Ui, companion: Option<&CompanionView>) {
        let Some(companion) = companion else {
            for tag in ["LBL_3D", "LBL_NPC_NAME", "LBL_NPC_LEVEL"] {
                ui.hide(tag);
            }
            return;
        };
        let picture = format!("{}3", companion.portrait);
        let dark = format!("{picture}e");
        let is_dark = companion.alignment < 50 && ui.library.image(&dark).is_some();
        ui.picture("LBL_3D", if is_dark { &dark } else { &picture });
        let name = ui.words(&companion.name);
        ui.text("LBL_NPC_NAME", name);
        let class = ui.table("classes").and_then(|table| table.int(companion.class.into(), table.column("name")));
        let class = class.map(|class| ui.string(class as u32)).unwrap_or_default();
        let level = ui.string(texts::LEVEL);
        ui.text("LBL_NPC_LEVEL", format!("{level} {} {class}", companion.level));
    }

    /// Adds somebody or takes him out, or says why not (K1 0x006bf2a0).
    fn switch(ui: &mut Ui, chosen: &mut Vec<u8>, required: &[u8], number: u8, companion: Option<&CompanionView>) {
        if required.contains(&number) {
            tell(ui, texts::HAS_TO_COME);
        } else if !companion.is_some_and(|companion| companion.is_selectable) {
            tell(ui, texts::CANT_COME);
        } else if let Some(place) = chosen.iter().position(|other| *other == number) {
            chosen.remove(place);
        } else if chosen.len() < MOST {
            chosen.push(number);
        }
    }

    fn accept(ui: &mut Ui, chosen: &[u8]) {
        ui.command(Command::Party(PartyCommand::Choose(chosen.to_vec())));
        ui.close();
    }
}

impl Screen for PartySelection {
    fn look(&self) -> Look {
        Look {
            layout: "partyselection",
            first: "BTN_ACCEPT",
            fleeting: &["BTN_DONE", "BTN_BACK", "BTN_ACCEPT"],
            backdrop: Some("back"),
            stops_game: true,
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.turn("LBL_BEVEL_R", 180.0);
        for number in 0..9 {
            layout.as_button(&format!("BTN_NPC{number}"));
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let game = ui.game;
        let menu = &game.menu;
        let companions = &menu.companions;
        if ui.is_first {
            ui.teach(lessons::PARTY);
        }
        let required: &[u8] = menu.choice.as_ref().map_or(&[], |choice| &choice.required);
        let mut chosen = self.chosen.take().unwrap_or_else(|| {
            // Those who have to come take the places of those who travel along (K1 0x006beeb0).
            if !required.is_empty() {
                return required.to_vec();
            }
            let is_member = |companion: &Option<CompanionView>| companion.as_ref().is_some_and(|view| view.is_member);
            (0..).zip(companions).filter(|(_, companion)| is_member(companion)).map(|(number, _)| number).collect()
        });

        let of = |number: usize| companions.get(number).and_then(Option::as_ref);
        for number in 0..9 {
            let button = format!("BTN_NPC{number}");
            let is_chosen = chosen.contains(&(number as u8));
            ui.frame(&button, if is_chosen { CHOSEN } else { NOT_CHOSEN });
            let portrait = format!("LBL_CHAR{number}");
            match of(number) {
                Some(companion) => {
                    ui.hide(&format!("LBL_NA{number}"));
                    ui.picture(&portrait, &companion.portrait);
                    ui.alpha(&portrait, if companion.is_selectable { 1.0 } else { DIM });
                    let name = ui.words(&companion.name);
                    ui.name(&button, name);
                    ui.toggle(&button, is_chosen);
                }
                None => {
                    ui.hide(&portrait);
                    let nobody = ui.string(texts::NOBODY);
                    ui.name(&button, nobody);
                }
            }
            if ui.entered() == Some(button.as_str()) {
                self.shown = Some(number);
            }
            if ui.pressed(&button) {
                Self::switch(ui, &mut chosen, required, number as u8, of(number));
            }
        }
        let shown = self.shown.filter(|number| of(*number).is_some());
        Self::show(ui, shown.and_then(of));
        if let (true, Some(number)) = (ui.pressed("BTN_ACCEPT"), shown) {
            Self::switch(ui, &mut chosen, required, number as u8, of(number));
        }
        // K1 0x006becc0.
        let is_chosen = shown.is_some_and(|number| chosen.contains(&(number as u8)));
        let word = ui.string(if is_chosen { texts::REMOVE } else { texts::ADD });
        ui.text("BTN_ACCEPT", word);
        if !is_chosen && chosen.len() >= MOST {
            ui.color("BTN_ACCEPT", color::DISABLED);
        }
        ui.text("LBL_COUNT", MOST.saturating_sub(chosen.len()).to_string());

        let has_to_choose = menu.choice.as_ref().is_some_and(|choice| !choice.can_keep);
        if has_to_choose {
            ui.color("BTN_BACK", color::DISABLED);
        }
        let is_sure = ui.answer().filter(|_| mem::take(&mut self.asks)) == Some(Answer::Yes);
        if is_sure {
            Self::accept(ui, &chosen);
        } else if ui.pressed("BTN_DONE") {
            // A script's choice is asked about, unless there was nothing to choose (K1 0x006bf3b0).
            let can_come = companions.iter().flatten().filter(|companion| companion.is_selectable).count();
            if menu.choice.is_none() || can_come == 0 || required.len() == MOST {
                Self::accept(ui, &chosen);
            } else {
                let is_alone = can_come > 1 && chosen.len() < MOST;
                let question = ui.string(if is_alone { texts::SURE_ALONE } else { texts::SURE });
                ui.ask(question);
                self.asks = true;
            }
        } else if ui.goes_back("BTN_BACK") {
            if has_to_choose {
                tell(ui, texts::HAS_TO_CHOOSE);
            } else {
                ui.command(Command::Party(PartyCommand::Keep));
                ui.close();
            }
        }
        self.chosen = Some(chosen);
    }
}
