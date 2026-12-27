//! The screens of both games: layout, focus, scaling.
//!
//! A screen gets a view of the values it shows and returns commands and a drawing list. It knows neither the game nor
//! the graphics card.
//!
//! - [`Interface`] holds the open screens and turns input into a picture, commands and sounds.
//! - [`Screen`] is what one screen has to say for itself. It works with a [`Ui`].
//! - [`Source`] is where layouts, fonts, pictures and texts come from.
//!
//! The controls are those of the original, with its rules for drawing, wrapping, lighting and scrolling. At the
//! original's sizes the picture is the original's.

#![forbid(unsafe_code)]

mod backdrop;
mod border;
mod both;
mod canvas;
pub mod color;
mod control;
pub mod creation;
mod cursor;
mod describe;
mod extent;
mod face;
pub mod figure;
mod fit;
mod font;
pub mod front;
mod hints;
mod image;
mod input;
mod interface;
pub mod item;
pub mod keys;
mod layout;
mod learned;
mod list;
mod mark;
pub mod menu;
mod message_box;
mod panel;
pub mod places;
pub mod play;
mod pulse;
mod row;
mod screen;
mod scroll_bar;
mod sight;
mod sound;
mod source;
mod text;
mod tooltip;

pub use border::{Border, FillStyle};
pub use both::Both;
pub use color::Color;
pub use cursor::Cursor;
pub use describe::{Node, Role};
pub use extent::Extent;
pub use face::Frame;
pub use fit::Placement;
pub use font::Font;
pub use image::Image;
pub use input::{Input, PadButton};
pub use interface::{Interface, View};
pub use keys::{KeyMap, of_keymap as key_of_keymap};
pub use learned::{About, Learned};
pub use mark::Spot;
pub use panel::Direction;
pub use pulse::Pulse;
pub use row::{Ability, AbilityState, ItemState, Row, RowHeight, RowLook};
pub use screen::{Adjust, Answer, Hum, Look, Output, Screen, Track, Ui};
pub use sight::{NoSight, Seen, Sight};
pub use sound::Sound;
pub use source::Source;
pub use text::{Across, Alignment, Down};
