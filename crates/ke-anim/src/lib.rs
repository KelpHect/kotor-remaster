//! Builds poses from animation clips, as the original games do.
//!
//! The game says what plays and since which of its steps. From that alone a [`Pose`] works out where every node of a model
//! is at any moment, so many can be made at once, in any order and at any frame rate.
//!
//! The original changes a pose from frame to frame: each clip moves it a part of the way towards its own. How far a blend
//! has come then depends on the frame rate. Here it goes in the steps of the game, which gives what the original shows at
//! 60 frames per second.

#![forbid(unsafe_code)]

mod play;
mod playlist;
mod pose;
mod sample;
mod skeleton;

pub use play::{Layer, Play, STEPS_PER_SECOND, Speech};
pub use playlist::Playlist;
pub use pose::{Moment, Pose, attach, skin};
pub use skeleton::{ClipId, Skeleton};
