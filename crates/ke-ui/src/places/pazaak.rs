//! A game of Pazaak: the wager, the side deck, and the table where both play.

mod saying;
mod side_deck;
mod table;
mod wager;

pub use side_deck::Pazaak;

use ke_frame::{PazaakCard, ShownCard};
use ke_math::Vec3;

use crate::{Both, Frame};

/// The question before the player leaves without having played, and the one at the table.
const REALLY_LEAVE: u32 = 42424;
const REALLY_GIVE_UP: u32 = 42425;

/// The picture of a card that nobody can play now (K1 0x0067d4b0).
const DARK: Frame = Frame { plain: Both(GRAY, GRAY), strength: 1.0, lit: Both(Vec3::ONE, Vec3::ONE) };
const GRAY: Vec3 = Vec3::splat(0.667);

/// What a card says that counts something: only those of the main deck have no sign (K1 0x007a25d0).
fn label(card: ShownCard) -> String {
    match card.card {
        PazaakCard::Main(_) => card.value.to_string(),
        _ => format!("{:+}", card.value),
    }
}

/// What a card says that hasn't been played yet.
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

/// The picture of a card, which shows for one with two signs which of them counts (K1 0x0067cd30).
fn picture(card: PazaakCard, value: i32) -> &'static str {
    match card {
        PazaakCard::Main(_) => "lbl_cardstand",
        PazaakCard::Plus(_) => "lbl_cardmpos",
        PazaakCard::Minus(_) => "lbl_cardmneg",
        _ if value < 0 => "lbl_cardraref",
        _ => "lbl_cardrarem",
    }
}
