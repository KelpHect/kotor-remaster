use std::mem;

use ke_formats::Game;
use ke_frame::{Command, CompanionView, PartyCommand};

use super::{Page, bar, lessons};
use crate::{Adjust, Answer, Both, Frame, Look, Screen, Ui, color, figure};

/// Who travels along (K1 0x006bfa40, K2 0x0089cf30). The map opens it, and scripts do. In K2 it is a page of the menu instead.
#[derive(Debug, Default)]
pub struct PartySelection {
    /// Whether it has the bar of the menu over it.
    is_page: bool,
    /// The numbers of those who are chosen. Nobody has looked yet while it is empty.
    chosen: Option<Vec<u8>>,
    /// Whose name and picture are shown.
    shown: Option<usize>,
    /// Whether the player is asked if he is sure.
    asks: bool,
    /// For how long the one who is shown stands there in K2.
    seconds: f32,
}

/// How many can come along.
const MOST: usize = 2;

/// How many places there are.
const PLACES: Both<usize> = Both(9, 12);

/// Two companions of K2 share a place each time. The second one has it once he is there (K2 0x008a0960).
const SHARED: [[usize; 2]; 2] = [[7, 10], [4, 11]];

/// The frame around somebody who is chosen, and around the others, who only have one in K1 while they are lit (K1 0x006be370, K2
/// 0x0089ce20).
const CHOSEN: Both<Frame> = Both(
    Frame { plain: color::OWNED, strength: 1.0, lit: color::OWNED },
    Frame { plain: color::DISABLED, strength: 1.0, lit: color::LIT },
);
const NOT_CHOSEN: Both<Frame> = Both(
    Frame { plain: color::LIT, strength: 0.0, lit: color::LIT },
    Frame { plain: color::FRAME, strength: 1.0, lit: color::PLAIN },
);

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
    /// Only in K2.
    pub const CANT_LEAVE: u32 = 108_425;
    pub const FREE_PLACES: u32 = 1564;
}

fn tell(ui: &mut Ui, text: u32) {
    let text = ui.string(text);
    ui.tell(text);
}

impl PartySelection {
    /// As a page of the menu, which only K2 has.
    pub fn page() -> Self {
        Self { is_page: true, ..Self::default() }
    }

    /// Shows somebody and his name (K1 0x006bf5b0, K2 0x0089eff0).
    fn show(&mut self, ui: &mut Ui, companion: Option<&CompanionView>) {
        let Some(companion) = companion else {
            for tag in ["LBL_3D", "LBL_NPC_NAME", "LBL_NPC_LEVEL"] {
                ui.hide(tag);
            }
            return;
        };
        match (ui.game(), &companion.figure) {
            (Game::K1, _) => {
                let picture = format!("{}3", companion.portrait);
                let dark = format!("{picture}e");
                let is_dark = companion.alignment < 50 && ui.library.image(&dark).is_some();
                ui.picture("LBL_3D", if is_dark { &dark } else { &picture });
            }
            (Game::K2, Some(figure)) => {
                self.seconds += ui.seconds;
                let clip = figure::stance(&companion.tag, companion.alignment, self.seconds);
                let (tag, alignment) = (&companion.tag, companion.alignment);
                ui.stage("LBL_3D", figure::stage(figure, tag, alignment, vec![clip], self.seconds, 0.0));
            }
            (Game::K2, None) => ui.hide("LBL_3D"),
        }
        let name = ui.words(&companion.name);
        ui.text("LBL_NPC_NAME", name);
        let class = ui.table("classes").and_then(|table| table.int(companion.class.into(), table.column("name")));
        let class = class.map(|class| ui.string(class as u32)).unwrap_or_default();
        let level = ui.string(texts::LEVEL);
        ui.text("LBL_NPC_LEVEL", format!("{level} {} {class}", companion.level));
    }

    /// Adds somebody or takes him out, or says why not (K1 0x006bf2a0, K2 0x0089eb50).
    fn switch(ui: &mut Ui, chosen: &mut Vec<u8>, required: &[u8], number: u8, companion: Option<&CompanionView>) {
        if let Some(refusal) = refusal(ui) {
            tell(ui, refusal);
        } else if required.contains(&number) {
            tell(ui, texts::HAS_TO_COME);
        } else if !companion.is_some_and(|companion| companion.is_selectable) {
            let has_to_stay = ui.game() == Game::K2 && chosen.contains(&number);
            tell(ui, if has_to_stay { texts::CANT_LEAVE } else { texts::CANT_COME });
        } else if let Some(place) = chosen.iter().position(|other| *other == number) {
            chosen.remove(place);
        } else if chosen.len() < MOST {
            chosen.push(number);
        }
    }

    /// Ends the choice.
    fn end(&self, ui: &mut Ui, command: PartyCommand) {
        ui.command(Command::Party(command));
        if self.is_page { bar::close(ui) } else { ui.close() }
    }
}

/// Why nobody can be chosen now. K1 doesn't open the page then.
fn refusal(ui: &Ui) -> Option<u32> {
    ui.game.menu.choice_refusal.filter(|_| ui.game() == Game::K2 && ui.game.menu.choice.is_none())
}

/// Whether another companion has this place.
fn is_taken(companions: &[Option<CompanionView>], number: usize) -> bool {
    let is_there = |number: usize| companions.get(number).is_some_and(Option::is_some);
    SHARED.iter().any(|[usual, other]| number == *usual && is_there(*other) || number == *other && !is_there(*other))
}

impl Screen for PartySelection {
    fn look(&self) -> Look {
        let look = bar::look("partyselection");
        Look {
            first: "BTN_ACCEPT",
            fleeting: &["BTN_DONE", "BTN_BACK", "BTN_ACCEPT"],
            parts: if self.is_page { look.parts } else { &[] },
            ..look
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        if self.is_page {
            bar::adjust(layout);
        }
        layout.turn("LBL_BEVEL_R", 180.0);
        for number in 0..layout.of_game(PLACES) {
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
        for number in 0..ui.of_game(PLACES) {
            let button = format!("BTN_NPC{number}");
            let portrait = format!("LBL_CHAR{number}");
            if is_taken(companions, number) {
                [&button, &portrait, &format!("LBL_NA{number}")].into_iter().for_each(|tag| ui.hide(tag));
                continue;
            }
            let is_chosen = chosen.contains(&(number as u8));
            ui.frame(&button, ui.of_game(if is_chosen { CHOSEN } else { NOT_CHOSEN }));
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
                self.seconds = 0.0;
            }
            if ui.pressed(&button) {
                Self::switch(ui, &mut chosen, required, number as u8, of(number));
            }
        }
        let shown = self.shown.filter(|number| of(*number).is_some());
        self.show(ui, shown.and_then(of));
        if let (true, Some(number)) = (ui.pressed("BTN_ACCEPT"), shown) {
            Self::switch(ui, &mut chosen, required, number as u8, of(number));
        }
        // K1 0x006becc0.
        let is_chosen = shown.is_some_and(|number| chosen.contains(&(number as u8)));
        let word = ui.string(if is_chosen { texts::REMOVE } else { texts::ADD });
        ui.text("BTN_ACCEPT", word);
        if !is_chosen && chosen.len() >= MOST || refusal(ui).is_some() {
            ui.dim("BTN_ACCEPT");
        }
        let free = MOST.saturating_sub(chosen.len());
        let count = match ui.game() {
            Game::K1 => free.to_string(),
            Game::K2 => format!("{free} {}", ui.string(texts::FREE_PLACES)),
        };
        ui.text("LBL_COUNT", count);

        let has_to_choose = menu.choice.as_ref().is_some_and(|choice| !choice.can_keep);
        if has_to_choose {
            ui.dim("BTN_BACK");
        }
        let is_sure = ui.answer().filter(|_| mem::take(&mut self.asks)) == Some(Answer::Yes);
        if self.is_page && bar::run(ui, Page::Messages) {
            // The player has gone to another page.
        } else if is_sure {
            self.end(ui, PartyCommand::Choose(chosen.clone()));
        } else if ui.pressed("BTN_DONE") {
            // A script's choice is asked about, unless there was nothing to choose (K1 0x006bf3b0).
            let can_come = companions.iter().flatten().filter(|companion| companion.is_selectable).count();
            if menu.choice.is_none() || can_come == 0 || required.len() == MOST {
                self.end(ui, PartyCommand::Choose(chosen.clone()));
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
                self.end(ui, PartyCommand::Keep);
            }
        }
        self.chosen = Some(chosen);
    }
}
