//! The menu of a running game: the pages behind the row of buttons at the top, and what they open.
//!
//! A page shows what [`MenuView`](ke_frame::MenuView) says and asks for changes with commands. It knows no rules.

mod abilities;
mod bar;
mod character;
mod equipment;
mod foot;
mod habits;
mod inventory;
mod journal;
mod map;
mod messages;
mod options;
mod party_selection;
mod people;
mod quest_items;
mod style;

/// What the pages explain when they come up for the first time, by the rows of `tutorial.2da`. The callers of K1 0x005edf40
/// know when.
mod lessons {
    use ke_frame::Lesson;

    pub const EQUIP: Lesson = Lesson(11);
    pub const MESSAGES: Lesson = Lesson(12);
    pub const MAP: Lesson = Lesson(13);
    pub const INVENTORY: Lesson = Lesson(20);
    pub const SKILLS: Lesson = Lesson(36);
    pub const FEATS: Lesson = Lesson(37);
    pub const POWERS: Lesson = Lesson(38);
    pub const WAY_HOME: Lesson = Lesson(39);
    pub const PARTY: Lesson = Lesson(41);
}

pub use abilities::Abilities;
pub use bar::{Page, page_of_key};
pub use character::Character;
pub use equipment::Equipment;
pub(crate) use habits::Habits;
pub use inventory::Inventory;
pub use journal::Journal;
pub use map::Map;
pub use messages::Messages;
pub use options::Options;
pub use party_selection::PartySelection;
pub use quest_items::QuestItems;
pub use style::Style;
