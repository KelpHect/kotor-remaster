//! Making a character, and giving one a new level.
//!
//! The pages show what the game says in [`InterfaceView::creation`] and ask it for every change. They follow it: the main
//! page shows the step that the game is at, and a page for a step closes when the game is at another one.

mod abilities;
mod choice;
mod class_selection;
mod idle;
mod learning;
mod main_page;
mod name;
mod news;
mod portrait;
mod skills;

pub use class_selection::ClassSelection;
pub(crate) use main_page::follow_levels;
