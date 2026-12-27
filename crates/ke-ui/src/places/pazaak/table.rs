use std::mem;

use ke_formats::Game;
use ke_frame::{
    Command, HandCard, PazaakCard, PazaakMove, PazaakSide, PazaakStage, PazaakTable, PazaakTurn, ShownCard,
};
use ke_math::Vec3;

use super::saying::{Beside, follow_sayings};
use super::{DARK, REALLY_GIVE_UP, hand_words, laid_words, picture};
use crate::places::leaves;
use crate::{Adjust, Answer, Both, Color, Look, PadButton, Screen, Sound, Ui, color};

/// The table where both play (K1 0x006808a0, K2 0x0088aac0).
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

/// K2: the button that gives up. Its key does the same.
const GIVE_UP: Both<Option<&str>> = Both(None, Some("BTN_FORFEITGAME"));

/// How many cards a side can lay, and how many it has in its hand.
const LAID: usize = 9;
const HAND: usize = 4;

/// The controls of a card and of what it says. The kind is `PLR`, `NPC`, `PLRSIDE` or `NPCSIDE`.
fn card_tags(kind: &str, number: usize) -> [String; 2] {
    ["BTN", "LBL"].map(|tag| format!("{tag}_{kind}{number}"))
}

impl Screen for Table {
    fn look(&self) -> Look {
        Look {
            layout: "pazaakgame",
            first: "BTN_XTEXT",
            backdrop: Some("pazaak"),
            boxes: Some(color::GOLD_FRAME),
            stops_game: true,
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        let mut tags = BUTTONS.map(|(button, ..)| button.to_owned()).to_vec();
        for number in 0..HAND {
            let [card, label] = card_tags("PLRSIDE", number);
            layout.lay_on(&label, &card);
            layout.loosen(&card);
            layout.glow(&card);
            tags.extend([card, format!("BTN_FLIP{number}")]);
            if layout.game() == Game::K2 {
                tags.push(format!("BTN_CHANGE{number}"));
            }
        }
        tags.extend(layout.of_game(GIVE_UP).map(str::to_owned));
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
                // K2 0x0088d700.
                let light = format!("LBL_{kind}TURN");
                match ui.game() {
                    Game::K1 => ui.hide(&light),
                    Game::K2 => ui.picture(&light, "pz_playerliteoff"),
                }
            }
        }
        play_hand(ui, table);
        self.end_turn(ui, table);
        let give_up = ui.of_game(GIVE_UP);
        if leaves(ui, give_up) {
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
    /// 0x0067ed00, 0x00680030, K2 0x0088f070, 0x0088f180).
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
                if ui.game() == Game::K2 {
                    // K2 0x00885ca0.
                    ui.color(button, color::DISABLED);
                }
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
                let now = Color::from(dark.lerp(bright, part));
                ui.color(button, now);
                if ui.game() == Game::K2 {
                    // K2 0x00885b20.
                    ui.tint(button, now);
                }
                *rest -= ui.seconds;
            }
            *flash = flash.filter(|(_, rest)| *rest > 0.0);
        }
    }
}

/// Shows the cards, the points and the won sets of a side (K1 0x0067d4b0, K2 0x0088c7d0).
fn show_side(ui: &mut Ui, kind: &str, side: &PazaakSide) {
    let game = ui.game();
    for number in 0..LAID {
        let [button, text] = card_tags(kind, number);
        ui.disable(&button);
        ui.tint(&button, color::WHITE);
        if let Some(card) = side.laid.get(number) {
            ui.picture(&button, picture(card.card, card.value).of(game));
            ui.text(&text, laid_words(game, *card));
            ui.name(&button, laid_words(game, *card));
        } else {
            ui.name(&button, "-");
        }
        if side.stands {
            ui.frame(&button, DARK);
        }
    }
    ui.text(&format!("LBL_{kind}TOTAL"), side.total.to_string());
    for number in 0..side.sets.min(3) {
        ui.picture(&format!("LBL_{kind}SCORE{number}"), Both("lbl_winmark02", "pz_rounds_on").of(game));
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
                ui.tint(&button, color::WHITE);
                ui.name(&button, "?");
            }
            HandCard::Seen(card) => {
                ui.picture(&button, picture(card.card, card.value).of(game));
                ui.text(&text, hand_words(game, *card));
                ui.name(&button, hand_words(game, *card));
            }
        }
    }
}

/// Lets the player play and turn the cards of his hand. A single click does nothing (K1 0x0067ef00, 0x0067ef80,
/// 0x0067dcf0, K2 0x0088f490, 0x0088f5a0).
fn play_hand(ui: &mut Ui, table: &PazaakTable) {
    let game = ui.game();
    let (mut can_turn, mut can_change) = (false, false);
    for (number, card) in table.player.hand.iter().enumerate() {
        let [button, _] = card_tags("PLRSIDE", number);
        let flip = format!("BTN_FLIP{number}");
        if game == Game::K2 {
            can_change |= change(ui, number, *card);
        }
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
        ui.name(&flip, hand_words(game, ShownCard { value: -card.value, ..*card }));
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
    if game == Game::K2 && !can_change {
        ui.hide("LBL_CHANGEICON");
        ui.hide("LBL_CHANGELEGEND");
    }
}

/// K2: lets the player change a card of his hand between 1 and 2 with a button below it, and says whether it can.
fn change(ui: &mut Ui, number: usize, card: HandCard) -> bool {
    let button = format!("BTN_CHANGE{number}");
    let HandCard::Seen(shown @ ShownCard { card: PazaakCard::OneOrTwo, value }) = card else {
        ui.hide(&button);
        return false;
    };
    let other = value.signum() * (3 - value.abs());
    ui.name(&button, hand_words(Game::K2, ShownCard { value: other, ..shown }));
    if ui.pressed(&button) {
        ui.command(Command::Pazaak(PazaakMove::Change(number as u8)));
    }
    true
}

/// Whether a card can add or take away.
fn has_two_sides(card: ShownCard) -> bool {
    matches!(card.card, PazaakCard::Either(_) | PazaakCard::TieBreaker | PazaakCard::OneOrTwo)
}

/// Whether a control is a place for the player's cards on the table, or the words on one.
fn is_own_place(tag: &str) -> bool {
    tag.get(4..).and_then(|place| place.strip_prefix("PLR")).is_some_and(|number| number.parse::<u8>().is_ok())
}
