use ke_reflect::Reflect;

use crate::{ObjectId, Words};

/// A card of Pazaak.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum PazaakCard {
    /// Adds 1 to 10. Both sides draw these from the main deck.
    Main(u8),
    /// Adds 1 to 6.
    Plus(u8),
    /// Takes away 1 to 6.
    Minus(u8),
    /// Adds or takes away 1 to 6.
    Either(u8),
    /// K2: adds or takes away 1, and wins a tie.
    TieBreaker,
    /// K2: counts as much as the card before it.
    Double,
    /// K2: makes every 2 and 4 on its side of the table a -2 and -4.
    TwosAndFours,
    /// K2: makes every 3 and 6 on its side of the table a -3 and -6.
    ThreesAndSixes,
    /// K2: adds or takes away 1 or 2.
    OneOrTwo,
}

/// Something the player does in a game of Pazaak. Places count from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum PazaakMove {
    /// Plays for this many credits.
    Wager(i32),
    /// Puts a card of the collection into the side deck.
    Choose(PazaakCard),
    /// Takes the card at this place out of the side deck.
    Return(u8),
    /// Sits down at the table with the side deck, once it has ten cards.
    Begin,
    /// Plays the card at this place of the hand.
    Play(u8),
    /// Turns the card at this place of the hand from plus to minus or back.
    Flip(u8),
    /// K2: lets the card at this place of the hand count 2 instead of 1, or 1 again.
    Change(u8),
    /// Ends the turn.
    EndTurn,
    /// Ends the turn and draws no more cards in this set.
    Stand,
    /// Closes the message that a set or the game is over.
    GoOn,
    /// Presses the first button of the box with explanations.
    HelpOn,
    /// Presses the second button of the box, or closes it when it has only one.
    HelpBack,
    /// Leaves the game. At the table this is a defeat.
    Leave,
}

/// A game of Pazaak. All texts are numbers of the talk table.
#[derive(Clone, Debug, PartialEq)]
pub struct PazaakView {
    /// Who plays against the player.
    pub opponent: ObjectId,
    /// What the opponent is called.
    pub name: Words,
    /// The side deck that the player puts together. The question for the wager lies over it already.
    pub side_deck: PazaakSideDeck,
    /// How far it has come.
    pub stage: PazaakStage,
    /// The box with explanations. It lies over everything else, and nothing goes on before it is closed.
    pub help: Option<PazaakHelp>,
}

/// The screens of Pazaak, one after the other.
#[derive(Clone, Debug, PartialEq)]
pub enum PazaakStage {
    /// The player says how much to play for: at least 1.
    Wager {
        /// The most that is allowed. The screen starts with it.
        most: i32,
        /// What the player has.
        credits: i32,
    },
    /// The player chooses the ten cards of the side deck.
    SideDeck,
    /// They play.
    Table(PazaakTable),
}

/// The side deck and what is there to choose from.
#[derive(Clone, Debug, PartialEq)]
pub struct PazaakSideDeck {
    /// Every kind of side card in the order of the screen, and how many of it the player can still choose. `None` is a kind
    /// that the player doesn't have at all. K1 shows only the first 18.
    pub collection: [(PazaakCard, Option<i32>); 23],
    /// What is in the side deck, by place.
    pub chosen: [Option<PazaakCard>; 10],
}

/// The table.
#[derive(Clone, Debug, PartialEq)]
pub struct PazaakTable {
    /// The player's side.
    pub player: PazaakSide,
    /// The opponent's side.
    pub opponent: PazaakSide,
    /// Whose turn it is.
    pub turn: Option<PazaakTurn>,
    /// How the opponent has just ended its turn: with [`PazaakMove::EndTurn`] or [`PazaakMove::Stand`]. The next one begins a
    /// moment later.
    pub opponent_ended: Option<PazaakMove>,
    /// Whether the player may play a card of the hand.
    pub may_play: bool,
    /// Whether the player may end the turn or stand.
    pub may_end: bool,
    /// The message that a set or the game is over. The player closes it with [`PazaakMove::GoOn`].
    pub message: Option<u32>,
}

/// Whose turn it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum PazaakTurn {
    /// The player's.
    Player,
    /// The opponent's.
    Opponent,
}

/// One side of the table.
#[derive(Clone, Debug, PartialEq)]
pub struct PazaakSide {
    /// The cards on the table, the first one first. Nine at most.
    pub laid: Vec<ShownCard>,
    /// The cards in the hand, by place.
    pub hand: [HandCard; 4],
    /// What the cards on the table count together.
    pub total: i32,
    /// Whether it draws no more cards in this set. Neither side stands any more once the set is over.
    pub stands: bool,
    /// The sets it has won. Three win the game.
    pub sets: u8,
}

/// A card that is seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct ShownCard {
    /// The card.
    pub card: PazaakCard,
    /// What it counts, below 0 when it takes away. In the hand [`PazaakCard::Double`] counts 0.
    pub value: i32,
}

/// A place in a hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandCard {
    /// Nothing is there any more.
    None,
    /// The opponent's cards lie face down.
    Hidden,
    /// One of the player's cards.
    Seen(ShownCard),
}

/// A page of the box with explanations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PazaakHelp {
    /// What it says.
    pub text: u32,
    /// The words on its first button.
    pub on: u32,
    /// The words on its second button, when it has one.
    pub back: Option<u32>,
    /// Where it is.
    pub spot: PazaakSpot,
}

/// Where the box with explanations is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum PazaakSpot {
    /// In the middle.
    #[default]
    Middle,
    /// To the right of the player's first card on the table.
    BesideFirstCard,
    /// Above the player's hand.
    AboveHand,
    /// Above the button that ends the turn.
    AboveEndTurn,
}
