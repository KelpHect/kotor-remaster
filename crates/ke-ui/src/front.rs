//! The front end of both games: everything outside of a running game.

pub(crate) mod credits;
mod key_mapping;
mod loading;
mod main_menu;
mod movies;
mod music;
mod options;
mod resolution;
mod saves;

pub use credits::Credits;
pub use key_mapping::KeyMapping;
pub use loading::Loading;
pub use main_menu::MainMenu;
pub use movies::Movies;
pub use music::Music;
pub use options::Options;
pub use resolution::Resolution;
pub use saves::Saves;
