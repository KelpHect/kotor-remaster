use std::ops::{Index, IndexMut};

use ke_reflect::{DecodeError, Decoder, Edit, Encoder, Reflect, Type};

/// One of the six abilities, in the order of the original's numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub enum Ability {
    Strength,
    Dexterity,
    Constitution,
    Intelligence,
    Wisdom,
    Charisma,
}

impl Ability {
    /// All six, by number.
    pub const ALL: [Self; 6] =
        [Self::Strength, Self::Dexterity, Self::Constitution, Self::Intelligence, Self::Wisdom, Self::Charisma];

    /// The ability with this number.
    pub fn from_number(number: i32) -> Option<Self> {
        usize::try_from(number).ok().and_then(|index| Self::ALL.get(index)).copied()
    }

    /// The ability with this three-letter name, as the tables write it.
    pub fn from_name(name: &str) -> Option<Self> {
        let index =
            ["STR", "DEX", "CON", "INT", "WIS", "CHA"].iter().position(|short| short.eq_ignore_ascii_case(name));
        index.map(|index| Self::ALL[index])
    }
}

/// A value for each ability.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Abilities<T = u8>([T; 6]);

impl<T> Abilities<T> {
    /// From the values in the order of the original's numbers.
    pub const fn new(values: [T; 6]) -> Self {
        Self(values)
    }

    /// The value that `value` gives for each ability.
    pub fn from_fn(mut value: impl FnMut(Ability) -> T) -> Self {
        Self(Ability::ALL.map(&mut value))
    }
}

impl<T> Index<Ability> for Abilities<T> {
    type Output = T;

    fn index(&self, ability: Ability) -> &T {
        &self.0[ability as usize]
    }
}

impl<T> IndexMut<Ability> for Abilities<T> {
    fn index_mut(&mut self, ability: Ability) -> &mut T {
        &mut self.0[ability as usize]
    }
}

/// The description of the scores: files and tools see them by name. Six numbers in a row are stored alike with and without
/// names.
#[derive(Reflect)]
#[reflect(name = "Abilities")]
struct Scores {
    strength: u8,
    dexterity: u8,
    constitution: u8,
    intelligence: u8,
    wisdom: u8,
    charisma: u8,
}

impl Reflect for Abilities {
    fn describe() -> &'static Type {
        Scores::describe()
    }

    fn encode(&self, out: &mut Encoder) {
        self.0.encode(out);
    }

    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        Reflect::decode(input).map(Self)
    }

    fn edit(&mut self, path: &[usize], edit: Edit, input: &mut Decoder<'_>) -> Result<(), DecodeError> {
        self.0.edit(path, edit, input)
    }
}

/// What a score adds to rolls: nothing at 10 and 11, one more for every two points. K1 0x005a5460.
pub fn modifier(score: i32) -> i32 {
    (score - 10).div_euclid(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modifiers_are_rounded_down_below_ten_too() {
        let scores = [3, 7, 8, 9, 10, 11, 12, 18, 19, 30];
        assert_eq!(scores.map(modifier), [-4, -2, -1, -1, 0, 0, 1, 4, 4, 10]);
    }

    #[test]
    fn numbers_and_names_find_the_ability() {
        for (number, ability) in Ability::ALL.into_iter().enumerate() {
            assert_eq!(Ability::from_number(number as i32), Some(ability));
        }
        assert_eq!([Ability::from_number(-1), Ability::from_number(6)], [None, None]);
        assert_eq!(Ability::from_name("wis"), Some(Ability::Wisdom));
        assert_eq!(Ability::from_name("LCK"), None);
    }

    #[test]
    fn tools_change_a_score_by_its_name() {
        let mut scores = Abilities::new([8, 9, 10, 11, 12, 13]);
        let eighteen = ke_reflect::json::Json::parse("18").expect("a number");
        let change = ke_reflect::write_part(&mut scores, "wisdom", &eighteen).expect("there is such a score");
        assert_eq!((scores[Ability::Wisdom], scores[Ability::Intelligence]), (18, 11));
        assert_eq!(change.to_string(), "wisdom: 12 -> 18");
        let stored = ke_reflect::binary::to_document(&scores);
        assert_eq!(ke_reflect::binary::from_document::<Abilities>(&stored), Ok(scores));
    }
}
