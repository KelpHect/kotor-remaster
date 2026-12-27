//! The sky of the Remaster: air, suns, moons and stars, all as light, and the light that they throw on the ground.
//!
//! | File | What it holds |
//! |---|---|
//! | `content` | the files `content/sky`: what a planet has in its sky, and which sky an area has |
//! | `air` | what the air does with light, worked out from what is in it (Hillaire 2020) |
//! | `course` | where the sun stands at an hour |
//! | `moment` | the sky at an hour: suns, moons, the light on the ground, and how far an eye gets used to the dark |
//! | `pass` | draws it |
//! | `glare` | what a lens makes of a sun, by how much of its disc can be seen |
//!
//! Light is counted as everywhere in the Remaster: 1 is what a white wall gives back in full light. A sun's disc is then
//! about forty thousand, as it really is.

mod air;
mod content;
mod course;
mod glare;
mod moment;
mod pass;

pub use air::Air;
pub use content::{AreaSky, Land, Moon, Planet, Star, SunPlace};
pub(crate) use glare::{Glare, GlareFrame};
pub(crate) use moment::Place;
pub use moment::{Luminary, SkyLight};
pub(crate) use pass::{Heaven, HeavenFrame};
