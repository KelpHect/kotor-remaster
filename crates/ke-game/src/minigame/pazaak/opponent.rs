//! How the opponent plays (K1 0x006e4c60, K2 0x008ff080).
//!
//! It doesn't cheat: it knows its own hand and both sides of the table, and nothing else.

use ke_formats::Game;
use ke_frame::PazaakCard;
use ke_reflect::Reflect;

use super::card::{BUST, Held, LIMIT, PLACES, Side, worth};

/// Something the opponent does in its turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "PazaakAct")]
pub enum Act {
    /// It drew a card.
    Drew,
    /// It played a card of its hand.
    Played,
    /// It stands.
    Stood,
    /// It ended its turn.
    Ended,
}

/// Does the next thing in the opponent's turn, after what it did `last` in it. `None` when the turn is over.
pub(super) fn act(
    game: Game,
    own: &mut Side,
    rival: &mut Side,
    last: Option<Act>,
    draw: impl FnOnce() -> u8,
) -> Option<Act> {
    let to_beat = worth(rival.total());
    rival.stands |= to_beat == BUST;
    match last {
        None if own.stands => None,
        None => {
            let value = draw();
            own.lay(PazaakCard::Main(value), value.into());
            Some(Act::Drew)
        }
        Some(Act::Drew) => Some(use_hand(game, own, rival, to_beat)),
        Some(Act::Played) => Some(settle(game, own, rival, to_beat)),
        Some(Act::Stood | Act::Ended) => None,
    }
}

/// After drawing it may play a card.
fn use_hand(game: Game, own: &mut Side, rival: &Side, to_beat: i32) -> Act {
    let total = own.total();
    let is_ahead = to_beat < total && total <= LIMIT;
    // Nine cards win in K2, so there is nothing left to do.
    if rival.stands && (is_ahead || game == Game::K2 && own.laid.len() == PLACES) {
        own.stands = true;
        return Act::Stood;
    }
    let (lowest, _) = reach(game, own, Goal::Lowest);
    let (highest, card) = reach(game, own, Goal::Highest);
    let is_worth_a_card = highest >= to_beat
        && match highest {
            20.. => true,
            19 => lowest > 11,
            18 => lowest > 13,
            _ => false,
        };
    if let Some(card) = card.filter(|_| is_worth_a_card) {
        return play(own, card);
    }
    if total > LIMIT {
        // The set is lost, and so it saves its cards, unless that would lose the game.
        let can_lose = rival.sets + 1 < super::table::SETS;
        if can_lose && to_beat >= 18 && highest < to_beat {
            return Act::Ended;
        }
        if let Some(card) = card {
            return play(own, card);
        }
    }
    settle(game, own, rival, to_beat)
}

/// It stands on 18, or on less when even its lowest reach is close to that. It never stands on less than a rival who
/// stands.
fn settle(game: Game, own: &mut Side, rival: &Side, to_beat: i32) -> Act {
    let total = worth(own.total());
    if rival.stands && total < to_beat || total < 18 && reach(game, own, Goal::Lowest).0 < 16 {
        return Act::Ended;
    }
    own.stands = true;
    Act::Stood
}

/// What the opponent looks for among its cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Goal {
    /// The highest total up to 20.
    Highest,
    /// The lowest total.
    Lowest,
}

/// The total that one card of the hand reaches, and that card with its place, turned as it has to be played. Without a card
/// that helps it is the total as it is (K1 0x006e4910, K2 0x008ff430).
fn reach(game: Game, own: &Side, goal: Goal) -> (i32, Option<(usize, Held)>) {
    let mut best = worth(own.total());
    let mut found: Option<(usize, Held)> = None;
    for (place, held) in own.hand.iter().enumerate() {
        let ways = held.map(|held| ways(own, held, goal)).unwrap_or_default();
        for way in ways.into_iter().flatten() {
            let total = worth(own.total_with(way));
            let is_better = match goal {
                Goal::Highest => total > best,
                Goal::Lowest => total > BUST && (total < best || game == Game::K2 && best == BUST),
            };
            // It would rather give away any other card than one with a choice.
            let has_choice = found.is_some_and(|(_, held)| matches!(held.card, PazaakCard::Either(_)));
            if is_better || total == best && has_choice {
                (best, found) = (total, Some((place, way)));
            }
        }
    }
    (best, found)
}

/// The ways to play a card that it looks at, one after the other.
fn ways(own: &Side, held: Held, goal: Goal) -> [Option<Held>; 2] {
    let way = |minus, two| Held { minus, two, ..held };
    match held.card {
        PazaakCard::Either(_) | PazaakCard::TieBreaker => [Some(way(true, false)), Some(way(false, false))],
        // The first of these that fits, or else -2 (K2 0x008ff9a0).
        PazaakCard::OneOrTwo => {
            let mut high = [way(false, true), way(false, false), way(true, false)].into_iter();
            let fits = high.find(|way| goal == Goal::Highest && own.total_with(*way) <= LIMIT);
            [Some(fits.unwrap_or(way(true, true))), None]
        }
        _ => [Some(held), None],
    }
}

/// Plays a card of the hand the way it was found to help.
fn play(own: &mut Side, (place, held): (usize, Held)) -> Act {
    own.hand[place] = Some(held);
    own.play(place);
    Act::Played
}

#[cfg(test)]
mod tests {
    use ke_frame::ShownCard;

    use super::*;

    fn side(values: &[i32], hand: &[PazaakCard]) -> Side {
        let laid = values.iter().map(|value| ShownCard { card: PazaakCard::Main(1), value: *value }).collect();
        let mut side = Side { laid, ..Side::default() };
        side.hand.iter_mut().zip(hand).for_each(|(place, card)| *place = Some(Held::new(*card)));
        side
    }

    /// What it does after drawing, and what it has then.
    fn after_drawing(game: Game, own: &Side, rival: &Side) -> (Act, i32) {
        let (mut own, mut rival) = (own.clone(), rival.clone());
        let act = act(game, &mut own, &mut rival, Some(Act::Drew), || unreachable!("it has drawn"));
        (act.expect("the turn isn't over"), own.total())
    }

    #[test]
    fn it_draws_first_unless_it_stands() {
        let (mut own, mut rival) = (side(&[], &[]), side(&[5], &[]));
        assert_eq!(act(Game::K1, &mut own, &mut rival, None, || 7), Some(Act::Drew));
        assert_eq!(own.total(), 7);
        own.stands = true;
        assert_eq!(act(Game::K1, &mut own, &mut rival, None, || 7), None);
        assert_eq!(act(Game::K1, &mut own, &mut rival, Some(Act::Ended), || 7), None);
    }

    /// 18 is worth a card only when nothing brings it down to 13 or less.
    #[test]
    fn it_keeps_a_card_that_would_only_make_18() {
        let rival = side(&[10], &[]);
        let own = side(&[10, 6], &[PazaakCard::Plus(2), PazaakCard::Minus(5)]);
        assert_eq!(after_drawing(Game::K1, &own, &rival), (Act::Ended, 16));
        let own = side(&[10, 6], &[PazaakCard::Plus(2)]);
        assert_eq!(after_drawing(Game::K1, &own, &rival), (Act::Played, 18));
    }

    #[test]
    fn it_stands_on_16_when_its_hand_holds_no_way_down() {
        let own = side(&[10, 6], &[PazaakCard::Plus(1)]);
        assert_eq!(after_drawing(Game::K1, &own, &side(&[10], &[])), (Act::Stood, 16));
    }

    #[test]
    fn it_never_stands_on_less_than_a_rival_who_stands() {
        let rival = Side { stands: true, ..side(&[10, 9], &[]) };
        assert_eq!(after_drawing(Game::K1, &side(&[10, 7], &[]), &rival), (Act::Ended, 17));
        assert_eq!(after_drawing(Game::K1, &side(&[10, 10], &[]), &rival), (Act::Stood, 20));
    }

    #[test]
    fn a_rival_with_too_much_has_lost() {
        let rival = side(&[10, 10, 2], &[]);
        assert_eq!(after_drawing(Game::K1, &side(&[3], &[]), &rival), (Act::Stood, 3));
    }

    #[test]
    fn with_too_much_it_saves_its_card_only_while_it_can_lose_a_set() {
        let own = side(&[10, 10, 4], &[PazaakCard::Minus(6)]);
        let rival = Side { stands: true, ..side(&[10, 9], &[]) };
        assert_eq!(after_drawing(Game::K1, &own, &rival), (Act::Ended, 24), "18 doesn't beat 19");
        let rival = Side { sets: 2, ..rival };
        assert_eq!(after_drawing(Game::K1, &own, &rival), (Act::Played, 18));
    }

    #[test]
    fn it_gives_away_a_plain_card_before_one_with_a_choice() {
        let own = side(&[10, 6], &[PazaakCard::Either(4), PazaakCard::Plus(4)]);
        let (mut own, mut rival) = (own, side(&[10], &[]));
        assert_eq!(act(Game::K1, &mut own, &mut rival, Some(Act::Drew), || 1), Some(Act::Played));
        assert_eq!((own.total(), own.hand[1]), (20, None));
        assert!(own.hand[0].is_some());
    }

    #[test]
    fn a_card_with_a_choice_is_played_on_the_side_that_helps() {
        let own = side(&[10, 10, 3], &[PazaakCard::Either(3)]);
        assert_eq!(after_drawing(Game::K1, &own, &side(&[10], &[])), (Act::Played, 20));
    }

    #[test]
    fn it_knows_the_cards_of_k2() {
        let rival = side(&[10], &[]);
        let after = |values: &[i32], card| after_drawing(Game::K2, &side(values, &[card]), &rival);
        assert_eq!(after(&[10, 5], PazaakCard::Double), (Act::Played, 20));
        assert_eq!(after(&[10, 10, 2, 2], PazaakCard::TwosAndFours), (Act::Played, 16));
        assert_eq!(after(&[10, 8], PazaakCard::OneOrTwo), (Act::Played, 20));
        assert_eq!(after(&[10, 10, 1], PazaakCard::OneOrTwo), (Act::Played, 20));
    }

    #[test]
    fn nine_cards_are_enough_in_k2() {
        let rival = Side { stands: true, ..side(&[10, 9], &[]) };
        let own = side(&[1; 9], &[]);
        assert_eq!(after_drawing(Game::K2, &own, &rival), (Act::Stood, 9));
        assert_eq!(after_drawing(Game::K1, &own, &rival), (Act::Ended, 9));
    }
}
