use std::cmp::Ordering;
use std::mem;

use ke_formats::{Game, ResRef};
use ke_frame::{
    HandCard, PazaakCard, PazaakMove, PazaakSide, PazaakSpot, PazaakTable, PazaakTurn, ShownCard, Sound, SoundEvent,
    SoundGroup,
};
use ke_reflect::Reflect;

use super::card::{BUST, Held, LIMIT, PLACES, Side, shuffled, worth};
use super::help::{Closed, Help, text};
use super::opponent::{self, Act};
use crate::output::Output;
use crate::random::Random;

/// The sets that win the game.
pub(super) const SETS: u8 = 3;

/// The waits of the original in steps: 0.4 s, and in K2 also 0.1 and 0.2 s where K1 has 0.4 and 0.8 s.
const SHORT: u32 = 24;

/// A game at the table: what happens there one after the other (K1 0x00680030, K2 0x0088d700).
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "PazaakTable")]
pub struct Table {
    /// The player's side.
    pub player: Side,
    /// The opponent's side.
    pub opponent: Side,
    /// What is left of the main deck, the next card last. It is shuffled again only when it is empty.
    deck: Vec<u8>,
    phase: Phase,
    /// How many steps go by before the next thing happens.
    wait: u32,
    turn: Option<PazaakTurn>,
    /// K2: whether the opponent begins the next set. They take turns.
    opponent_begins: bool,
    /// How the last set ended.
    outcome: Outcome,
    /// The place of the card that the tutorial asks about.
    asked: u32,
    taught: Taught,
}

/// What happens next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "PazaakPhase")]
enum Phase {
    /// A set begins.
    Start,
    /// The player's turn begins.
    Turn,
    /// The player gets a card.
    Draw,
    /// The player thinks and may play a card of the hand.
    Think,
    /// The player has played a card and thinks again.
    Played,
    /// The player's turn is over.
    TurnOver,
    /// The opponent plays. This is what it did last in this turn.
    Opponent(Option<Act>),
    /// Both turns are over.
    RoundOver,
    /// Somebody has won the set, or nobody.
    Outcome,
    /// The player reads it.
    Message,
    /// The next set begins.
    NextSet,
    /// The game is over.
    GameOver,
}

/// How a set ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "PazaakOutcome")]
enum Outcome {
    Won,
    Lost,
    Tie,
}

/// What the tutorial has explained.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "PazaakTaught")]
struct Taught {
    drawing: bool,
    opponent: bool,
    /// 20 points, in this set.
    twenty: bool,
}

impl Table {
    /// Both sit down with their hands.
    pub(super) fn new(player: [Option<Held>; 4], opponent: [Option<Held>; 4], help: &mut Help) -> Self {
        help.show_pages(&[0x96e7, 0x96e8], PazaakSpot::Middle);
        Self {
            player: Side { hand: player, ..Side::default() },
            opponent: Side { hand: opponent, ..Side::default() },
            deck: Vec::new(),
            phase: Phase::Start,
            wait: 0,
            turn: None,
            opponent_begins: false,
            outcome: Outcome::Tie,
            asked: 0,
            taught: Taught::default(),
        }
    }

    /// Lets one step go by. Whether the game is over (K1 0x00680710).
    pub(super) fn step(&mut self, game: Game, help: &mut Help, random: &mut Random, output: &mut Output) -> bool {
        if self.wait > 0 {
            self.wait -= 1;
            return false;
        }
        while !help.is_open() {
            if self.phase == Phase::GameOver {
                return true;
            }
            if !self.go_on(game, help, random, output) {
                break;
            }
        }
        false
    }

    /// Lets the next thing happen. Whether the one after it follows at once.
    fn go_on(&mut self, game: Game, help: &mut Help, random: &mut Random, output: &mut Output) -> bool {
        match self.phase {
            Phase::Start => {
                let opponent_begins = game == Game::K2 && self.opponent_begins;
                self.opponent_begins = !opponent_begins;
                self.phase = if opponent_begins { Phase::Opponent(None) } else { Phase::Turn };
                true
            }
            Phase::Turn if self.player.stands => {
                self.phase = Phase::TurnOver;
                true
            }
            Phase::Turn => {
                self.turn_begins(game, PazaakTurn::Player, output);
                self.phase = Phase::Draw;
                false
            }
            Phase::Draw => {
                let value = draw(&mut self.deck, random);
                self.player.lay(PazaakCard::Main(value), value.into());
                play(output, "mgs_drawmain");
                if !mem::replace(&mut self.taught.drawing, true) {
                    help.show_pages(&[0x96e9], PazaakSpot::BesideFirstCard);
                }
                if self.player.stands {
                    self.wait = SHORT;
                }
                if self.player.total() > LIMIT {
                    play(output, "mgs_warnbust");
                }
                self.stop_when_ahead(game);
                self.phase = Phase::Think;
                false
            }
            Phase::Think | Phase::Played => {
                if self.player.stands {
                    self.phase = Phase::TurnOver;
                }
                self.player.stands
            }
            Phase::TurnOver => {
                match self.player.total() {
                    LIMIT => self.explain_twenty(help),
                    total if total > LIMIT => help.show(0x96f7),
                    _ => {}
                }
                if self.judge(game).is_some() || self.opponent.stands {
                    self.phase = Phase::RoundOver;
                    return true;
                }
                self.turn_begins(game, PazaakTurn::Opponent, output);
                if !mem::replace(&mut self.taught.opponent, true) {
                    help.show(0x96f5);
                }
                self.phase = Phase::Opponent(None);
                false
            }
            Phase::Opponent(last) => {
                let Self { player, opponent, deck, .. } = self;
                let act = opponent::act(game, opponent, player, last, || draw(deck, random));
                match act {
                    Some(Act::Drew) => {
                        play(output, "mgs_drawmain");
                        if self.opponent.total() > LIMIT {
                            play(output, "mgs_warnbust");
                        }
                    }
                    Some(Act::Played) => play(output, "mgs_playside"),
                    Some(Act::Stood | Act::Ended) => output.sounds.push(SoundEvent::Interface(0)),
                    None => {
                        self.wait = SHORT;
                        self.phase = Phase::RoundOver;
                        return self.round_is_over(game);
                    }
                }
                if matches!(act, Some(Act::Drew | Act::Played)) {
                    self.wait = if game == Game::K2 { SHORT / 2 } else { SHORT * 2 };
                    if self.opponent.total() == LIMIT {
                        self.explain_twenty(help);
                    }
                }
                self.phase = Phase::Opponent(act);
                false
            }
            Phase::RoundOver => self.round_is_over(game),
            Phase::Outcome => {
                let is_over = self.player.sets >= SETS || self.opponent.sets >= SETS;
                match (self.outcome, is_over) {
                    (Outcome::Won, false) => play(output, "mgs_winset"),
                    (Outcome::Won, true) => play(output, "mgs_winmatch"),
                    (Outcome::Lost, false) => play(output, "mgs_loseset"),
                    (Outcome::Lost, true) => play(output, "mgs_losematch"),
                    (Outcome::Tie, _) => {}
                }
                self.phase = Phase::Message;
                false
            }
            Phase::NextSet => {
                for side in [&mut self.player, &mut self.opponent] {
                    side.laid.clear();
                    side.stands = false;
                }
                self.taught.twenty = false;
                self.phase = Phase::Start;
                false
            }
            Phase::Message | Phase::GameOver => false,
        }
    }

    fn turn_begins(&mut self, game: Game, whose: PazaakTurn, output: &mut Output) {
        self.turn = Some(whose);
        self.wait = if game == Game::K2 { SHORT / 4 } else { SHORT };
        play(output, "mgs_startturn");
    }

    fn explain_twenty(&mut self, help: &mut Help) {
        if !mem::replace(&mut self.taught.twenty, true) {
            help.show(0x96f6);
        }
    }

    fn round_is_over(&mut self, game: Game) -> bool {
        let Some(outcome) = self.judge(game) else {
            self.phase = Phase::Turn;
            return false;
        };
        match outcome {
            Outcome::Won => self.player.sets += 1,
            Outcome::Lost => self.opponent.sets += 1,
            Outcome::Tie => {}
        }
        self.outcome = outcome;
        self.phase = Phase::Outcome;
        false
    }

    /// Who has won the set, once both stand (K1 0x006e48a0, K2 0x008fef20). A side with more than 20 has lost it, and then
    /// nobody plays on.
    fn judge(&mut self, game: Game) -> Option<Outcome> {
        let totals = [self.player.total(), self.opponent.total()];
        if totals.iter().any(|total| *total > LIMIT) {
            (self.player.stands, self.opponent.stands) = (true, true);
        }
        if !self.player.stands || !self.opponent.stands {
            return None;
        }
        let [own, other] = totals.map(worth);
        if game == Game::K2 {
            match [&self.player, &self.opponent].map(|side| side.laid.len() == PLACES) {
                [true, false] if own != BUST => return Some(Outcome::Won),
                [false, true] if other != BUST => return Some(Outcome::Lost),
                _ => {}
            }
        }
        Some(match (own.cmp(&other), self.player.breaks_ties(), self.opponent.breaks_ties()) {
            (Ordering::Greater, ..) | (Ordering::Equal, true, false) => Outcome::Won,
            (Ordering::Less, ..) | (Ordering::Equal, false, true) => Outcome::Lost,
            (Ordering::Equal, ..) => Outcome::Tie,
        })
    }

    /// K2 lets the player stand as soon as an opponent who stands has less (K2 0x0088d700, 0x0088f280).
    fn stop_when_ahead(&mut self, game: Game) {
        let (own, other) = (self.player.total(), self.opponent.total());
        self.player.stands |= game == Game::K2 && self.opponent.stands && other < own && own < LIMIT;
    }

    /// Plays a card of the player's hand: one per turn (K1 0x0067ede0, K2 0x0088f280). The tutorial asks first when that
    /// looks too early.
    pub(super) fn play(&mut self, game: Game, place: u8, help: &mut Help, output: &mut Output) {
        let has_card = self.player.hand.get(usize::from(place)).is_some_and(Option::is_some);
        if self.phase != Phase::Think || !has_card {
            return;
        }
        if help.enabled && self.player.total() <= 12 {
            self.asked = place.into();
            help.ask(0x96f2, 0x7e4a, text::CANCEL);
            return;
        }
        self.play_from_hand(place.into(), output);
        self.stop_when_ahead(game);
        self.wait = SHORT;
    }

    fn play_from_hand(&mut self, place: usize, output: &mut Output) {
        if self.player.play(place) {
            play(output, "mgs_playside");
            self.phase = Phase::Played;
        }
    }

    /// Turns a card of the player's hand to its other side. This can be done at any time (K1 0x0067dcf0).
    pub(super) fn flip(&mut self, place: u8) {
        let held = self.player.hand.get_mut(usize::from(place)).and_then(Option::as_mut);
        if let Some(held) = held.filter(|held| held.has_two_sides() && self.phase != Phase::Message) {
            held.minus = !held.minus;
        }
    }

    /// Lets a card count 2 or 1 (K2 0x0088f5a0).
    pub(super) fn change(&mut self, place: u8) {
        let held = self.player.hand.get_mut(usize::from(place)).and_then(Option::as_mut);
        if let Some(held) = held.filter(|held| held.card == PazaakCard::OneOrTwo && self.phase != Phase::Message) {
            held.two = !held.two;
        }
    }

    /// Whether the player may end the turn or stand.
    fn may_end(&self) -> bool {
        !self.player.stands && matches!(self.phase, Phase::Think | Phase::Played)
    }

    /// Ends the player's turn (K1 0x0067ec20). The tutorial asks first with 16 and more.
    pub(super) fn end_turn(&mut self, help: &mut Help) {
        if !self.may_end() {
            return;
        }
        if help.enabled && self.player.total() >= 16 {
            help.ask(0x96f1, 0x7e4c, text::CANCEL);
        } else {
            self.is_done();
        }
    }

    /// Lets the player stand (K1 0x0067ed00). The tutorial asks first with 13 and less.
    pub(super) fn stand(&mut self, help: &mut Help) {
        if !self.may_end() {
            return;
        }
        if help.enabled && self.player.total() <= 13 {
            help.ask(0x96f0, 0x7e4d, text::CANCEL);
        } else {
            self.player.stands = true;
            self.is_done();
        }
    }

    fn is_done(&mut self) {
        self.phase = Phase::TurnOver;
        self.wait = SHORT;
    }

    /// Closes the message about the last set (K1 0x0067e9a0).
    pub(super) fn close_message(&mut self, help: &mut Help) {
        if self.phase != Phase::Message {
            return;
        }
        if self.player.sets < SETS && self.opponent.sets < SETS {
            help.ask(0x96f8, text::CONTINUE, text::END_TUTORIAL);
            self.phase = Phase::NextSet;
        } else {
            help.show(0x96f9);
            self.phase = Phase::GameOver;
        }
    }

    /// Goes on after the player has closed the box with explanations (K1 0x0067ea10).
    pub(super) fn help_closed(&mut self, closed: Closed, help: &mut Help, output: &mut Output) {
        match (closed.text, closed.agreed) {
            // Whoever ends the tutorial ends the game.
            (0x96f8, false) => self.phase = Phase::GameOver,
            (0x96e9, true) => help.show_pages(&[0x96ea, 0x96eb, 0x96ec, 0x96f3, 0x96f4], PazaakSpot::AboveHand),
            (0x96f4, true) => help.show_pages(&[0x96ed, 0x96ee, 0x96ef], PazaakSpot::AboveEndTurn),
            (0x96f0, true) => {
                self.player.stands = true;
                self.is_done();
            }
            (0x96f1, true) => self.is_done(),
            (0x96f2, true) => self.play_from_hand(self.asked as usize, output),
            _ => {}
        }
    }

    /// Whether the player reads a message, which has to be closed first.
    pub(super) fn shows_message(&self) -> bool {
        self.phase == Phase::Message
    }

    /// Whether the player has won, when the game ends now.
    pub(super) fn is_won(&self) -> bool {
        self.player.sets > self.opponent.sets
    }

    /// What the screen shows.
    pub(super) fn view(&self) -> PazaakTable {
        let is_over = self.player.sets >= SETS || self.opponent.sets >= SETS;
        let message = match (self.outcome, is_over) {
            (Outcome::Won, false) => 0x7e4e,
            (Outcome::Lost, false) => 0x7e4f,
            (Outcome::Won, true) => 0x7e50,
            (Outcome::Lost, true) => 0x7e51,
            (Outcome::Tie, _) => 0x7e52,
        };
        // K1 0x0067d4b0.
        let goes_on = !matches!(self.phase, Phase::Outcome | Phase::Message | Phase::NextSet | Phase::GameOver);
        let side = |side: &Side, show: fn(Held) -> HandCard| PazaakSide {
            laid: side.laid.clone(),
            hand: side.hand.map(|held| held.map_or(HandCard::None, show)),
            total: side.total(),
            stands: goes_on && side.stands,
            sets: side.sets,
        };
        PazaakTable {
            player: side(&self.player, |held| HandCard::Seen(ShownCard { card: held.card, value: held.value() })),
            opponent: side(&self.opponent, |_| HandCard::Hidden),
            turn: self.turn,
            opponent_ended: match self.phase {
                Phase::Opponent(Some(Act::Ended)) => Some(PazaakMove::EndTurn),
                Phase::Opponent(Some(Act::Stood)) => Some(PazaakMove::Stand),
                Phase::Turn if self.turn == Some(PazaakTurn::Opponent) => {
                    Some(if self.opponent.stands { PazaakMove::Stand } else { PazaakMove::EndTurn })
                }
                _ => None,
            },
            may_play: self.phase == Phase::Think,
            may_end: self.may_end(),
            message: (self.phase == Phase::Message).then_some(message),
        }
    }
}

/// The next card of the main deck (K1 0x006e4800).
fn draw(deck: &mut Vec<u8>, random: &mut Random) -> u8 {
    if deck.is_empty() {
        *deck = shuffled(random);
    }
    deck.pop().unwrap_or_default()
}

fn play(output: &mut Output, name: &str) {
    output.sounds.push(SoundEvent::Play(Sound {
        name: ResRef::new(name).unwrap_or_default(),
        group: SoundGroup::Interface,
        place: None,
        volume: 127,
        reach: None,
        variance: None,
    }));
}

#[cfg(test)]
mod tests {
    use ke_frame::PazaakHelp;

    use super::*;

    /// A table to play at, with everything around it.
    struct Room {
        game: Game,
        table: Table,
        help: Help,
        random: Random,
        output: Output,
    }

    impl Room {
        fn new(game: Game, tutorial: bool) -> Self {
            let mut help = Help::new(tutorial);
            let table = Table::new([None; 4], [None; 4], &mut help);
            Self { game, table, help, random: Random::new(9), output: Output::default() }
        }

        /// The player thinks, and this lies on the table.
        fn thinking(game: Game, player: &[i32], opponent: &[i32]) -> Self {
            let mut room = Self::new(game, false);
            room.think(player, opponent);
            room
        }

        fn think(&mut self, player: &[i32], opponent: &[i32]) {
            let lay = |values: &[i32]| -> Vec<ShownCard> {
                values.iter().map(|value| ShownCard { card: PazaakCard::Main(1), value: *value }).collect()
            };
            (self.table.player.laid, self.table.opponent.laid) = (lay(player), lay(opponent));
            (self.table.player.stands, self.table.opponent.stands) = (false, false);
            (self.table.phase, self.table.wait) = (Phase::Think, 0);
        }

        fn hold(&mut self, cards: &[PazaakCard]) {
            let hand = &mut self.table.player.hand;
            hand.iter_mut().zip(cards).for_each(|(place, card)| *place = Some(Held::new(*card)));
        }

        fn step(&mut self) -> bool {
            self.table.step(self.game, &mut self.help, &mut self.random, &mut self.output)
        }

        fn play(&mut self, place: u8) {
            self.table.play(self.game, place, &mut self.help, &mut self.output);
        }

        /// Makes steps until something holds.
        fn until(&mut self, holds: impl Fn(&Table, &Help) -> bool) {
            for _ in 0..2000 {
                if holds(&self.table, &self.help) {
                    return;
                }
                self.step();
            }
            panic!("it never came: {:?}", self.table);
        }

        fn page(&self) -> Option<(u32, Option<u32>, PazaakSpot)> {
            self.help.view().map(|PazaakHelp { text, back, spot, .. }| (text, back, spot))
        }

        /// Presses the first button of the box.
        fn agree(&mut self) {
            if let Some(closed) = self.help.go_on() {
                self.table.help_closed(closed, &mut self.help, &mut self.output);
            }
        }

        fn refuse(&mut self) {
            if let Some(closed) = self.help.go_back() {
                self.table.help_closed(closed, &mut self.help, &mut self.output);
            }
        }

        fn sounds(&self) -> Vec<String> {
            let names = self.output.sounds.iter().filter_map(|sound| match sound {
                SoundEvent::Play(sound) => Some(sound.name.to_string()),
                _ => None,
            });
            names.collect()
        }

        /// Plays until the game is over, and gives back who had laid cards when each set began.
        fn play_on(&mut self) -> Vec<(usize, usize)> {
            let mut openings = Vec::new();
            let laid = |table: &Table| (table.player.laid.len(), table.opponent.laid.len());
            for _ in 0..60_000 {
                let before = laid(&self.table);
                if self.table.may_end() {
                    if self.table.player.total() < 16 {
                        self.table.end_turn(&mut self.help);
                    } else {
                        self.table.stand(&mut self.help);
                    }
                }
                if self.table.shows_message() {
                    self.table.close_message(&mut self.help);
                }
                if self.step() {
                    return openings;
                }
                if before == (0, 0) && laid(&self.table) != (0, 0) {
                    openings.push(laid(&self.table));
                }
            }
            panic!("the game doesn't end: {:?}", self.table);
        }
    }

    #[test]
    fn the_player_draws_first_after_a_short_wait() {
        let mut room = Room::new(Game::K1, false);
        for _ in 0..25 {
            room.step();
            assert_eq!((room.table.turn, room.table.player.laid.len()), (Some(PazaakTurn::Player), 0));
        }
        room.step();
        assert_eq!((room.table.player.laid.len(), room.table.opponent.laid.len()), (1, 0));
        assert_eq!(room.table.deck.len(), 39);
        assert!(room.table.may_end());
        assert_eq!(room.sounds(), ["mgs_startturn", "mgs_drawmain"]);
    }

    #[test]
    fn one_card_of_the_hand_can_be_played_in_a_turn() {
        let mut room = Room::thinking(Game::K1, &[5], &[3]);
        room.hold(&[PazaakCard::Plus(2), PazaakCard::Plus(3)]);
        room.play(2);
        room.play(9);
        assert_eq!(room.table.player.total(), 5, "nothing is there");
        room.play(0);
        room.play(1);
        assert_eq!((room.table.player.total(), room.table.player.hand[0]), (7, None));
        assert!(room.table.player.hand[1].is_some() && room.table.may_end());
        room.table.end_turn(&mut room.help);
        assert!(!room.table.may_end());
        room.until(|table, _| table.turn == Some(PazaakTurn::Opponent));
        assert_eq!(room.sounds(), ["mgs_playside", "mgs_startturn"]);
    }

    #[test]
    fn a_card_of_the_hand_turns_at_any_time() {
        let mut room = Room::thinking(Game::K2, &[5], &[3]);
        room.hold(&[PazaakCard::Either(3), PazaakCard::Plus(3), PazaakCard::OneOrTwo]);
        room.table.phase = Phase::Opponent(None);
        for place in [0, 1, 2, 9] {
            room.table.flip(place);
            room.table.change(place);
        }
        let values = room.table.player.hand.map(|held| held.map(Held::value));
        assert_eq!(values, [Some(-3), Some(3), Some(-2), None]);
    }

    /// K1 0x00680030: going over 20 costs nothing before the turn is over.
    #[test]
    fn a_card_can_bring_the_player_back_under_twenty() {
        let mut room = Room::thinking(Game::K1, &[10, 10, 5], &[3]);
        room.hold(&[PazaakCard::Minus(6)]);
        room.step();
        assert!(room.table.may_end());
        room.play(0);
        room.table.end_turn(&mut room.help);
        room.until(|table, _| table.turn == Some(PazaakTurn::Opponent));
        assert_eq!((room.table.player.total(), room.table.player.stands, room.table.opponent.sets), (19, false, 0));
    }

    #[test]
    fn too_much_at_the_end_of_the_turn_loses_the_set() {
        let mut room = Room::thinking(Game::K1, &[10, 10, 5], &[3]);
        room.table.end_turn(&mut room.help);
        room.until(|table, _| table.shows_message());
        let view = room.table.view();
        assert_eq!((view.message, view.opponent.sets, view.player.sets), (Some(0x7e4f), 1, 0));
        assert_eq!(room.sounds(), ["mgs_loseset"], "the opponent had no turn any more");
    }

    #[test]
    fn nine_cards_win_only_in_k2() {
        for (game, sets) in [(Game::K1, (0, 1)), (Game::K2, (1, 0))] {
            let mut room = Room::thinking(game, &[1; 8], &[10, 9]);
            room.table.opponent.stands = true;
            room.hold(&[PazaakCard::Plus(1)]);
            room.play(0);
            assert!(room.table.player.stands);
            room.until(|table, _| table.shows_message());
            assert_eq!((room.table.player.sets, room.table.opponent.sets), sets, "{game:?}");
        }
        let mut room = Room::thinking(Game::K2, &[3; 8], &[10, 9]);
        room.table.opponent.stands = true;
        room.table.player.lay(PazaakCard::Main(1), 1);
        room.until(|table, _| table.shows_message());
        assert_eq!(room.table.opponent.sets, 1, "nine cards with too much win nothing");
    }

    #[test]
    fn a_tie_counts_for_nobody_unless_one_has_the_card_for_it() {
        for (card, sets) in [(PazaakCard::Plus(1), 0), (PazaakCard::TieBreaker, 1)] {
            let mut room = Room::thinking(Game::K2, &[10, 7], &[10, 8]);
            room.table.opponent.stands = true;
            room.hold(&[card]);
            room.play(0);
            room.table.stand(&mut room.help);
            room.until(|table, _| table.shows_message());
            assert_eq!((room.table.player.sets, room.table.opponent.sets), (sets, 0), "{card:?}");
        }
    }

    #[test]
    fn k2_stops_a_player_who_is_ahead_of_an_opponent_who_stands() {
        for (game, stands) in [(Game::K1, false), (Game::K2, true)] {
            let mut room = Room::thinking(game, &[10, 6], &[10, 7]);
            room.table.opponent.stands = true;
            room.hold(&[PazaakCard::Plus(2)]);
            room.play(0);
            assert_eq!(room.table.player.stands, stands, "{game:?}");
        }
    }

    #[test]
    fn three_sets_win_the_game() {
        for game in [Game::K1, Game::K2] {
            for seed in 0..40 {
                let mut room = Room::new(game, false);
                room.random = Random::new(seed);
                room.hold(&[PazaakCard::Plus(2), PazaakCard::Minus(3)]);
                room.table.opponent.hand = room.table.player.hand;
                let openings = room.play_on();
                let sets = [room.table.player.sets, room.table.opponent.sets];
                assert!(sets.contains(&SETS) && sets.iter().sum::<u8>() < 2 * SETS, "{game:?} {seed}: {sets:?}");
                assert_eq!(room.table.is_won(), sets[0] == SETS);
                let by_turns = |(set, opening): (usize, &(usize, usize))| match game {
                    Game::K2 if set % 2 == 1 => *opening == (0, 1),
                    _ => *opening == (1, 0),
                };
                assert!(openings.iter().enumerate().all(by_turns), "{game:?} {seed}: {openings:?}");
            }
        }
    }

    #[test]
    fn a_new_set_clears_the_table_but_not_the_hands() {
        let mut room = Room::thinking(Game::K1, &[10, 9], &[10, 8]);
        room.hold(&[PazaakCard::Plus(2)]);
        (room.table.player.stands, room.table.opponent.stands) = (true, true);
        room.until(|table, _| table.shows_message());
        assert_eq!(room.table.view().message, Some(0x7e4e));
        room.table.close_message(&mut room.help);
        room.until(|table, _| table.phase == Phase::Think);
        assert_eq!((room.table.player.laid.len(), room.table.opponent.laid.len()), (1, 0));
        assert!(room.table.player.hand[0].is_some() && !room.table.opponent.stands);
    }

    #[test]
    fn the_tutorial_explains_the_table_and_the_first_card() {
        let mut room = Room::new(Game::K1, true);
        assert_eq!(room.page(), Some((0x96e7, None, PazaakSpot::Middle)));
        room.step();
        assert_eq!(room.table.phase, Phase::Start, "the table waits");
        room.agree();
        assert_eq!(room.page(), Some((0x96e8, Some(text::BACK), PazaakSpot::Middle)));
        room.refuse();
        assert_eq!(room.page(), Some((0x96e7, None, PazaakSpot::Middle)));
        room.agree();
        room.agree();
        room.until(|_, help| help.is_open());
        assert_eq!(room.page(), Some((0x96e9, None, PazaakSpot::BesideFirstCard)));
        assert_eq!(room.table.player.laid.len(), 1);
        room.agree();
        assert_eq!(room.page(), Some((0x96ea, None, PazaakSpot::AboveHand)));
        (0..5).for_each(|_| room.agree());
        assert_eq!(room.page(), Some((0x96ed, None, PazaakSpot::AboveEndTurn)));
        (0..3).for_each(|_| room.agree());
        assert!(!room.help.is_open() && room.table.may_end());
    }

    #[test]
    fn the_tutorial_asks_before_a_bad_move() {
        let mut room = Room::new(Game::K1, true);
        (0..2).for_each(|_| room.agree());
        let asks = |room: &Room| room.help.view().map(|page| (page.text, page.on, page.back));
        room.think(&[10, 7], &[4]);
        room.table.end_turn(&mut room.help);
        assert_eq!(asks(&room), Some((0x96f1, 0x7e4c, Some(text::CANCEL))));
        room.refuse();
        assert!(!room.help.is_open() && room.table.may_end());
        room.table.end_turn(&mut room.help);
        room.agree();
        assert_eq!(room.table.phase, Phase::TurnOver);
        room.think(&[5], &[4]);
        room.table.stand(&mut room.help);
        assert_eq!(asks(&room), Some((0x96f0, 0x7e4d, Some(text::CANCEL))));
        room.agree();
        assert!(room.table.player.stands && room.table.phase == Phase::TurnOver);
        room.think(&[5], &[4]);
        room.hold(&[PazaakCard::Plus(1), PazaakCard::Plus(2)]);
        room.play(1);
        assert_eq!(asks(&room), Some((0x96f2, 0x7e4a, Some(text::CANCEL))));
        assert_eq!(room.table.player.total(), 5);
        room.agree();
        assert_eq!((room.table.player.total(), room.table.phase, room.table.wait), (7, Phase::Played, 0));
    }

    #[test]
    fn the_tutorial_explains_results_and_can_be_ended() {
        let mut room = Room::new(Game::K1, true);
        (0..2).for_each(|_| room.agree());
        room.think(&[10, 10, 2], &[4]);
        room.table.phase = Phase::TurnOver;
        room.step();
        assert_eq!(room.page(), Some((0x96f7, None, PazaakSpot::Middle)));
        room.agree();
        room.until(|table, _| table.shows_message());
        room.table.close_message(&mut room.help);
        assert_eq!(room.page(), Some((0x96f8, Some(text::END_TUTORIAL), PazaakSpot::Middle)));
        room.refuse();
        assert!(room.step(), "the game is over");
        assert!(!room.table.is_won());
    }

    #[test]
    fn the_tutorial_explains_twenty_and_the_opponents_turn_once() {
        let mut room = Room::new(Game::K1, true);
        (0..2).for_each(|_| room.agree());
        room.think(&[10, 10], &[4]);
        room.table.player.stands = true;
        room.until(|_, help| help.is_open());
        assert_eq!(room.page().map(|page| page.0), Some(0x96f5), "it takes the place of the page about 20");
        room.think(&[10, 10], &[4]);
        room.help = Help::new(true);
        room.table.phase = Phase::TurnOver;
        room.step();
        assert!(!room.help.is_open(), "both were explained");
    }
}
