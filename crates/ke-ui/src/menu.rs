//! The menu of a running game: the pages behind the row of buttons at the top, and what they open.
//!
//! A page shows what [`MenuView`](ke_frame::MenuView) says and asks for changes with commands. It knows no rules.

mod abilities;
mod bar;
mod character;
mod equipment;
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
