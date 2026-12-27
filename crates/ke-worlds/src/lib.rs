//! Moons and planets of our own, made from a few parameters.
//!
//! A file in `content/worlds` says what a world is made of and what happened to it: how large it is, which basins filled with
//! lava, how many craters fell when. [`Moon::build`] lets that happen, in the order of the ages, and gives maps of its colour
//! and its height. The same file gives the same maps, whatever the number of threads.

mod build;
mod globe;
mod maps;
mod moon;
mod noise;

pub use maps::Maps;
pub use moon::{Basin, Craters, Ground, Moon, Seas};
