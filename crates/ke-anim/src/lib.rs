//! Builds poses from animation clips, as the original games do.
//!
//! The game says what plays and since which of its steps. From that alone a [`Pose`] works out where every node of a model
//! is at any moment, so many can be made at once, in any order and at any frame rate.
//!
//! The original changes a pose from frame to frame: each clip moves it a part of the way towards its own. How far a blend
//! has come then depends on the frame rate. Here it goes in the steps of the game, which gives what the original shows at
//! 60 frames per second.
//!
//! ```no_run
//! use std::sync::Arc;
//!
//! use ke_anim::{Layer, Moment, Play, Playlist, Pose, Skeleton};
//! use ke_formats::model::Model;
//! use ke_math::Affine3;
//!
//! fn wave_while_walking(creature: Arc<Model>, supermodels: &[Arc<Model>]) -> Option<Vec<Affine3>> {
//!     let skeleton = Skeleton::new(creature, supermodels);
//!     let (walk, wave) = (skeleton.find_clip("walk")?, skeleton.find_clip("greeting")?);
//!     // The game starts clips in its steps and keeps the list.
//!     let mut playlist = Playlist::default();
//!     playlist.start(&skeleton, Play { looping: true, ..skeleton.play(walk, 100) });
//!     playlist.start(&skeleton, Play { layer: Layer::Overlay, ..skeleton.play(wave, 130) });
//!     // The renderer asks for a moment between two steps.
//!     let mut places = vec![Affine3::IDENTITY; skeleton.model().nodes.len()];
//!     Pose::new(&skeleton, playlist.plays(), None, Moment { step: 141, fraction: 0.3 }).places(&mut places);
//!     Some(places)
//! }
//! ```

#![forbid(unsafe_code)]

mod look;
mod play;
mod playlist;
mod pose;
mod sample;
mod skeleton;

pub use look::Look;
pub use play::{Layer, Play, STEPS_PER_SECOND, Speech};
pub use playlist::Playlist;
pub use pose::{Moment, Pose, attach, skin};
pub use skeleton::{ClipId, Skeleton};

/// The poses of many creatures are made at the same time.
const _: () = {
    const fn can_be_shared<T: Send + Sync>() {}
    can_be_shared::<Skeleton>();
    can_be_shared::<Pose<'_>>();
};
