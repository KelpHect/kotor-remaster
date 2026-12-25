use ke_frame::{PazaakCard, ShownCard};
use ke_reflect::Reflect;

use crate::random::Random;

/// Whoever has more than this has lost the set.
pub(super) const LIMIT: i32 = 20;

/// How many cards a side can lay in a set.
pub(super) const PLACES: usize = 9;

/// What a total over the limit is worth.
pub(super) const BUST: i32 = -1_000_000;

/// What a total is worth beside another one (K1 0x006e48a0).
pub(super) fn worth(total: i32) -> i32 {
    if total > LIMIT { BUST } else { total }
}

/// The side cards by the numbers that saves, `pazaakdecks.2da` and the party's collection have for them. K1 has the first
/// 18 (K1 0x007a26b8, K2 0x00a11ca0).
pub(crate) const SIDE_CARDS: [PazaakCard; 23] = [
    PazaakCard::Plus(1),
    PazaakCard::Plus(2),
    PazaakCard::Plus(3),
    PazaakCard::Plus(4),
    PazaakCard::Plus(5),
    PazaakCard::Plus(6),
    PazaakCard::Minus(1),
    PazaakCard::Minus(2),
    PazaakCard::Minus(3),
    PazaakCard::Minus(4),
    PazaakCard::Minus(5),
    PazaakCard::Minus(6),
    PazaakCard::Either(1),
    PazaakCard::Either(2),
    PazaakCard::Either(3),
    PazaakCard::Either(4),
    PazaakCard::Either(5),
    PazaakCard::Either(6),
    PazaakCard::TieBreaker,
    PazaakCard::Double,
    PazaakCard::TwosAndFours,
    PazaakCard::ThreesAndSixes,
    PazaakCard::OneOrTwo,
];

/// The number of a side card.
pub(super) fn number(card: PazaakCard) -> Option<usize> {
    SIDE_CARDS.iter().position(|other| *other == card)
}

/// Ten side cards, by place.
pub(crate) type SideDeck = [Option<PazaakCard>; 10];

/// A side card in a hand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Held {
    /// The card.
    pub card: PazaakCard,
    /// Whether it takes away. Only cards with a minus side can.
    pub minus: bool,
    /// Whether it counts 2. Only [`PazaakCard::OneOrTwo`] can.
    pub two: bool,
}

impl Held {
    /// A card as it is dealt.
    pub(super) fn new(card: PazaakCard) -> Self {
        Self { card, minus: false, two: false }
    }

    /// Whether it has a minus side.
    pub(super) fn has_two_sides(self) -> bool {
        matches!(self.card, PazaakCard::Either(_) | PazaakCard::TieBreaker | PazaakCard::OneOrTwo)
    }

    /// What it counts by itself.
    pub(super) fn value(self) -> i32 {
        let value = match self.card {
            PazaakCard::Main(value) | PazaakCard::Plus(value) | PazaakCard::Either(value) => value.into(),
            PazaakCard::Minus(value) => -i32::from(value),
            PazaakCard::TieBreaker => 1,
            PazaakCard::OneOrTwo => 1 + i32::from(self.two),
            PazaakCard::Double | PazaakCard::TwosAndFours | PazaakCard::ThreesAndSixes => 0,
        };
        if self.minus { -value } else { value }
    }
}

/// One side of the table.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Side {
    /// What it holds. A card that was played leaves its place empty for the rest of the game.
    pub hand: [Option<Held>; 4],
    /// What it has laid in this set, and what each card counts.
    pub laid: Vec<ShownCard>,
    /// Whether it draws no more cards in this set.
    pub stands: bool,
    /// The sets it has won.
    pub sets: u8,
}

impl Side {
    /// What its cards count together.
    pub(super) fn total(&self) -> i32 {
        self.laid.iter().map(|card| card.value).sum()
    }

    /// Lays a card. With the ninth one and with a total of 20 it is done for this set (K1 0x006e45f0).
    pub(super) fn lay(&mut self, card: PazaakCard, value: i32) {
        if self.laid.len() < PLACES {
            self.laid.push(ShownCard { card, value });
        }
        self.stands |= self.laid.len() == PLACES || self.total() == LIMIT;
    }

    /// Plays the card at a place of the hand (K1 0x006e4860, K2 0x008fee40). Whether there was one.
    pub(super) fn play(&mut self, place: usize) -> bool {
        let Some(held) = self.hand.get_mut(place).and_then(Option::take) else { return false };
        for card in &mut self.laid {
            card.value = turned(card.value, held.card);
        }
        self.lay(held.card, self.value_of(held));
        true
    }

    /// What its cards would count together after it has played a card (K2 0x008ff720, 0x008ff910).
    pub(super) fn total_with(&self, held: Held) -> i32 {
        self.laid.iter().map(|card| turned(card.value, held.card)).sum::<i32>() + self.value_of(held)
    }

    /// What a card counts when it is laid now. A double takes the value of the last card on the table.
    fn value_of(&self, held: Held) -> i32 {
        match held.card {
            PazaakCard::Double => self.laid.last().map_or(0, |last| last.value),
            _ => held.value(),
        }
    }

    /// Whether it has laid the card that wins a tie.
    pub(super) fn breaks_ties(&self) -> bool {
        self.laid.iter().any(|laid| laid.card == PazaakCard::TieBreaker)
    }
}

/// What a card on the table counts after a certain card was played (K2 0x008ffdb0). Values that already take away stay.
fn turned(value: i32, by: PazaakCard) -> i32 {
    match (by, value) {
        (PazaakCard::TwosAndFours, 2 | 4) | (PazaakCard::ThreesAndSixes, 3 | 6) => -value,
        _ => value,
    }
}

/// Deals four of ten side cards (K1 0x006e4580).
pub(super) fn deal(mut deck: SideDeck, random: &mut Random) -> [Option<Held>; 4] {
    let mut left = deck.len();
    [(); 4].map(|()| {
        let place = pick(left, random);
        left -= 1;
        let card = deck[place];
        deck[place] = deck[left];
        card.map(Held::new)
    })
}

/// The main deck: 1 to 10, four of each. The last one is drawn first (K1 0x006e4730).
pub(super) fn shuffled(random: &mut Random) -> Vec<u8> {
    let mut cards: Vec<u8> = (0..40).map(|card| card % 10 + 1).collect();
    (0..40).map(|_| cards.swap_remove(pick(cards.len(), random))).collect()
}

fn pick(count: usize, random: &mut Random) -> usize {
    random.below(count as i32) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn held(card: PazaakCard) -> Option<Held> {
        Some(Held::new(card))
    }

    fn side(values: &[i32], hand: [Option<Held>; 4]) -> Side {
        let laid = values.iter().map(|value| ShownCard { card: PazaakCard::Main(1), value: *value }).collect();
        Side { hand, laid, ..Side::default() }
    }

    #[test]
    fn a_card_counts_by_its_side() {
        let mut card = Held::new(PazaakCard::Either(3));
        assert_eq!((card.has_two_sides(), card.value()), (true, 3));
        card.minus = true;
        assert_eq!(card.value(), -3);
        assert!(!Held::new(PazaakCard::Plus(3)).has_two_sides());
        let choice = Held { minus: true, two: true, ..Held::new(PazaakCard::OneOrTwo) };
        assert_eq!(choice.value(), -2);
    }

    #[test]
    fn a_hand_card_goes_to_the_table_and_leaves_its_place_empty() {
        let mut side = side(&[7], [held(PazaakCard::Plus(4)), held(PazaakCard::Minus(2)), None, None]);
        assert!(side.play(1) && !side.play(1) && !side.play(9));
        assert_eq!((side.total(), side.hand[1], side.stands), (5, None, false));
    }

    #[test]
    fn twenty_and_the_ninth_card_end_the_set() {
        let mut twenty = side(&[10, 5], [held(PazaakCard::Plus(5)), None, None, None]);
        twenty.play(0);
        assert!(twenty.stands);
        let mut nine = side(&[1; 7], [None; 4]);
        nine.lay(PazaakCard::Main(1), 1);
        assert!(!nine.stands);
        nine.lay(PazaakCard::Main(1), 1);
        assert!(nine.stands);
    }

    #[test]
    fn a_double_repeats_the_last_card() {
        let double = held(PazaakCard::Double);
        let mut side = side(&[4, -3], [double, double, None, None]);
        assert_eq!(side.total_with(Held::new(PazaakCard::Double)), -2);
        side.play(0);
        side.play(1);
        assert_eq!(side.laid.iter().map(|card| card.value).collect::<Vec<_>>(), [4, -3, -3, -3]);
    }

    #[test]
    fn cards_that_turn_others_leave_what_already_takes_away() {
        let mut side = side(&[2, 4, 3, -2, 6], [held(PazaakCard::TwosAndFours), None, None, None]);
        let other = Held::new(PazaakCard::ThreesAndSixes);
        assert_eq!((side.total(), side.total_with(other)), (13, -5));
        side.play(0);
        assert_eq!(side.laid.iter().map(|card| card.value).collect::<Vec<_>>(), [-2, -4, 3, -2, 6, 0]);
    }

    #[test]
    fn four_different_places_of_ten_are_dealt() {
        let deck: SideDeck = std::array::from_fn(|place| Some(SIDE_CARDS[place]));
        for seed in 0..50 {
            let hand = deal(deck, &mut Random::new(seed));
            let mut numbers: Vec<_> = hand.iter().flatten().filter_map(|held| number(held.card)).collect();
            numbers.sort_unstable();
            numbers.dedup();
            assert_eq!(numbers.len(), 4, "seed {seed}");
        }
        assert_eq!(deal([None; 10], &mut Random::new(1)), [None; 4]);
    }

    #[test]
    fn the_main_deck_has_every_value_four_times() {
        let mut cards = shuffled(&mut Random::new(3));
        assert_ne!(cards, shuffled(&mut Random::new(4)));
        cards.sort_unstable();
        assert_eq!(cards, (1..=10).flat_map(|value| [value; 4]).collect::<Vec<u8>>());
    }
}
