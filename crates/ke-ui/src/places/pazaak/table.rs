use std::mem;

use ke_frame::{
    Command, HandCard, PazaakCard, PazaakMove, PazaakSide, PazaakStage, PazaakTable, PazaakTurn, ShownCard,
};
use ke_math::Vec3;

use super::saying::{Beside, follow_sayings};
use super::{DARK, REALLY_GIVE_UP, label, picture};
use crate::places::leaves;
use crate::{Adjust, Answer, Both, Color, Look, PadButton, Screen, Sound, Ui, color};

/// The table where both play (K1 0x006808a0).
#[derive(Debug, Default)]
pub(super) struct Table {
    /// The buttons that end a turn and stop drawing cards flash when somebody uses them: in which color and for how many
    /// more seconds.
    flashes: [Option<(Color, f32)>; 2],
    /// How the opponent had ended its turn when the screen looked last, and whether the player stood.
    seen: (Option<PazaakMove>, bool),
    beside: Beside,
}

/// Both buttons, what they do, and the buttons of a controller for them.
const BUTTONS: [(&str, PazaakMove, PadButton); 2] =
    [("BTN_XTEXT", PazaakMove::EndTurn, PadButton::X), ("BTN_YTEXT", PazaakMove::Stand, PadButton::Y)];

/// For how long a button flashes, and how quickly (K1 0x0067cb70).
const FLASH: f32 = 0.8;
const FLASH_SPEED: f32 = 23.561_945;
/// Its color when the player has used it (K1 0x007a23cc).
const OWN_FLASH: Color = Both(Vec3::new(0.4, 1.0, 1.0), Vec3::new(0.4, 1.0, 1.0));

/// How many cards a side can lay, and how many it has in its hand.
const LAID: usize = 9;
const HAND: usize = 4;

/// The controls of a card and of what it says. The kind is `PLR`, `NPC`, `PLRSIDE` or `NPCSIDE`.
fn card_tags(kind: &str, number: usize) -> [String; 2] {
    ["BTN", "LBL"].map(|tag| format!("{tag}_{kind}{number}"))
}

impl Screen for Table {
    fn look(&self) -> Look {
        Look { layout: "pazaakgame", first: "BTN_XTEXT", backdrop: Some("pazaak"), stops_game: true, ..Look::default() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        let mut tags = BUTTONS.map(|(button, ..)| button.to_owned()).to_vec();
        for number in 0..HAND {
            let [card, label] = card_tags("PLRSIDE", number);
            layout.lay_on(&label, &card);
            layout.loosen(&card);
            layout.glow(&card);
            tags.extend([card, format!("BTN_FLIP{number}")]);
        }
        layout.connect_all(&tags);
        for (button, ..) in BUTTONS {
            layout.stay_bright(button);
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        let game = ui.game.pazaak.as_ref();
        let Some((game, PazaakStage::Table(table))) = game.map(|game| (game, &game.stage)) else { return ui.close() };
        self.beside.set(["BTN_PLR0", "BTN_PLRSIDE0", "BTN_XTEXT"].map(|tag| ui.place_on_display(tag)));
        follow_sayings(ui, game, &self.beside);
        if let Some(leader) = ui.game.menu.people.first() {
            let name = ui.words(&leader.name);
            ui.text("LBL_PLRNAME", name);
        }
        let name = ui.words(&game.name);
        ui.text("LBL_NPCNAME", name);
        for (kind, side, whose) in
            [("PLR", &table.player, PazaakTurn::Player), ("NPC", &table.opponent, PazaakTurn::Opponent)]
        {
            show_side(ui, kind, side);
            if table.turn != Some(whose) {
                ui.hide(&format!("LBL_{kind}TURN"));
            }
        }
        play_hand(ui, table);
        self.end_turn(ui, table);
        if leaves(ui, None) {
            let question = ui.string(REALLY_GIVE_UP);
            ui.ask(question);
        }
        if ui.answer() == Some(Answer::Yes) {
            ui.command(Command::Pazaak(PazaakMove::Leave));
        }
    }
}

impl Table {
    /// Lets the player end his turn or stand, and flashes the buttons that he and the opponent use (K1 0x0067ec20,
    /// 0x0067ed00, 0x00680030).
    fn end_turn(&mut self, ui: &mut Ui, table: &PazaakTable) {
        let now = (table.opponent_ended, table.player.stands);
        let seen = mem::replace(&mut self.seen, now);
        let before = if ui.is_first { now } else { seen };
        // The last card can bring him 20 points, or there is no place for another one.
        let has_drawn = matches!(table.player.laid.last(), Some(ShownCard { card: PazaakCard::Main(_), .. }));
        for ((button, step, key), flash) in BUTTONS.into_iter().zip(&mut self.flashes) {
            if now.0 != before.0 && now.0 == Some(step) {
                *flash = Some((color::REFUSED, FLASH));
            }
            if step == PazaakMove::Stand && now.1 && !before.1 && has_drawn {
                *flash = Some((OWN_FLASH, FLASH));
            }
            if !table.may_end {
                ui.disable(button);
            } else if ui.pressed(button) || ui.pad_pressed(key) {
                if ui.pad_pressed(key) {
                    ui.play(Sound::CLICK);
                }
                *flash = Some((OWN_FLASH, FLASH));
                ui.command(Command::Pazaak(step));
            }
            if let Some((bright, rest)) = flash {
                let part = 0.5 + 0.5 * (*rest * FLASH_SPEED).sin();
                let [dark, bright] = [color::DISABLED, *bright].map(|color| ui.of_game(color));
                ui.color(button, dark.lerp(bright, part));
                *rest -= ui.seconds;
            }
            *flash = flash.filter(|(_, rest)| *rest > 0.0);
        }
    }
}

/// Shows the cards, the points and the won sets of a side (K1 0x0067d4b0).
fn show_side(ui: &mut Ui, kind: &str, side: &PazaakSide) {
    for number in 0..LAID {
        let [button, text] = card_tags(kind, number);
        ui.disable(&button);
        if let Some(card) = side.laid.get(number) {
            ui.picture(&button, picture(card.card, card.value));
            ui.text(&text, label(*card));
            ui.name(&button, label(*card));
        } else {
            ui.name(&button, "-");
        }
        if side.stands {
            ui.frame(&button, DARK);
        }
    }
    ui.text(&format!("LBL_{kind}TOTAL"), side.total.to_string());
    for number in 0..side.sets.min(3) {
        ui.picture(&format!("LBL_{kind}SCORE{number}"), "lbl_winmark02");
    }
    for (number, card) in side.hand.iter().enumerate() {
        let [button, text] = card_tags(&format!("{kind}SIDE"), number);
        match card {
            HandCard::None => {
                ui.hide(&button);
                ui.hide(&text);
            }
            HandCard::Hidden => {
                ui.disable(&button);
                ui.name(&button, "?");
            }
            HandCard::Seen(card) => {
                ui.picture(&button, picture(card.card, card.value));
                ui.text(&text, label(*card));
                ui.name(&button, label(*card));
            }
        }
    }
}

/// Lets the player play and turn the cards of his hand. A single click does nothing (K1 0x0067ef00, 0x0067ef80,
/// 0x0067dcf0).
fn play_hand(ui: &mut Ui, table: &PazaakTable) {
    let mut can_turn = false;
    for (number, card) in table.player.hand.iter().enumerate() {
        let [button, _] = card_tags("PLRSIDE", number);
        let flip = format!("BTN_FLIP{number}");
        let HandCard::Seen(card) = card else {
            ui.hide(&flip);
            continue;
        };
        if !table.may_play {
            ui.frame(&button, DARK);
        } else if ui.pressed_twice(&button)
            || ui.accepts() && ui.pressed(&button)
            || ui.dropped(&button).is_some_and(|over| is_own_place(&over))
        {
            ui.command(Command::Pazaak(PazaakMove::Play(number as u8)));
        }
        if !has_two_sides(*card) {
            ui.hide(&flip);
            continue;
        }
        can_turn = true;
        ui.name(&flip, label(ShownCard { value: -card.value, ..*card }));
        let is_clicked = ui.right_pressed(&button);
        if is_clicked {
            ui.play(Sound::CLICK);
        }
        if is_clicked || ui.pressed(&flip) {
            ui.command(Command::Pazaak(PazaakMove::Flip(number as u8)));
        }
    }
    if !can_turn {
        ui.hide("LBL_FLIPICON");
        ui.hide("LBL_FLIPLEGEND");
    }
}

/// Whether a card can add or take away.
fn has_two_sides(card: ShownCard) -> bool {
    matches!(card.card, PazaakCard::Either(_) | PazaakCard::TieBreaker | PazaakCard::OneOrTwo)
}

/// Whether a control is a place for the player's cards on the table, or the words on one.
fn is_own_place(tag: &str) -> bool {
    tag.get(4..).and_then(|place| place.strip_prefix("PLR")).is_some_and(|number| number.parse::<u8>().is_ok())
}
