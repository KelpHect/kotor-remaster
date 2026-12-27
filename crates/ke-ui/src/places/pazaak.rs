//! A game of Pazaak: the wager, the side deck, and the table where both play.

mod saying;
mod side_deck;
mod table;
mod wager;

pub use side_deck::Pazaak;

use ke_formats::Game;
use ke_frame::{PazaakCard, ShownCard};
use ke_math::Vec3;

use crate::{Both, Frame};

/// The question before the player leaves without having played, and the one at the table.
const REALLY_LEAVE: u32 = 42424;
const REALLY_GIVE_UP: u32 = 42425;

/// The picture of a card that nobody can play now (K1 0x0067d4b0).
const DARK: Frame = Frame { plain: Both(GRAY, GRAY), strength: 1.0, lit: Both(Vec3::ONE, Vec3::ONE) };
const GRAY: Vec3 = Vec3::splat(0.667);

/// What a card on the table says. In K1 only those of the main deck have no sign, in K2 none has one (K1 0x007a25d0, K2
/// 0x00885fe0).
fn laid_words(game: Game, card: ShownCard) -> String {
    match (game, card.card) {
        (_, PazaakCard::Main(_)) => card.value.to_string(),
        (Game::K1, _) => format!("{:+}", card.value),
        (Game::K2, PazaakCard::TieBreaker) => hand_words(game, card),
        (Game::K2, PazaakCard::Double) if card.value == 0 => kind(card.card),
        (Game::K2, _) => card.value.to_string(),
    }
}

/// What a card in the hand says (K1 0x007a25d0, K2 0x00885fe0).
fn hand_words(game: Game, card: ShownCard) -> String {
    match (game, card.card) {
        (Game::K2, PazaakCard::TieBreaker) => format!("{:+}T", card.value),
        (Game::K2, PazaakCard::OneOrTwo) => card.value.to_string(),
        (Game::K2, PazaakCard::Double | PazaakCard::TwosAndFours | PazaakCard::ThreesAndSixes) => kind(card.card),
        _ => format!("{:+}", card.value),
    }
}

/// What a card says that hasn't been dealt yet.
fn kind(card: PazaakCard) -> String {
    match card {
        PazaakCard::Main(number) => number.to_string(),
        PazaakCard::Plus(number) => format!("+{number}"),
        PazaakCard::Minus(number) => format!("-{number}"),
        PazaakCard::Either(number) => format!("±{number}"),
        PazaakCard::TieBreaker => "±1T".into(),
        PazaakCard::Double => "D".into(),
        PazaakCard::TwosAndFours => "2&4".into(),
        PazaakCard::ThreesAndSixes => "3&6".into(),
        PazaakCard::OneOrTwo => "1±2".into(),
    }
}

/// The picture of a card, which shows for one with two signs which of them counts (K1 0x0067cd30, K2 0x00885fe0).
fn picture(card: PazaakCard, value: i32) -> Both<&'static str> {
    match card {
        PazaakCard::Main(_) => Both("lbl_cardstand", "pcards_generic_p"),
        PazaakCard::Plus(_) => Both("lbl_cardmpos", "pcards_pos_p"),
        PazaakCard::Minus(_) => Both("lbl_cardmneg", "pcards_neg_p"),
        PazaakCard::Either(_) if value < 0 => Both("lbl_cardraref", "pcards_dblneg_p"),
        PazaakCard::Either(_) => Both("lbl_cardrarem", "pcards_dblpos_p"),
        _ => Both("lbl_cardrarem", "pcards_gold_p"),
    }
}
