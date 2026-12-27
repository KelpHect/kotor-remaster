//! The games without hands: sessions that are recorded and repeated, a player made of code who follows route files, and a
//! look at every module.
//!
//! Everything here uses the game as a person does: it gives inputs and commands to [`ke_game::step`] and looks at the
//! world. The README of this crate says how to run it.

#![forbid(unsafe_code)]

mod files;
mod original;
mod player;
mod recording;
mod results;
pub mod route;
mod session;
mod start;
mod together;
mod troubles;
mod visit;

pub use files::{Files, Library, PlayError, make_step, open_module};
pub use original::{Comparison, OriginalRecording, RunDifference, ScriptComparison};
pub use player::{LineReport, Player, Sight};
pub use recording::{Checks, Difference, Recorder, Recording, Reload, Replay, ReplayError};
pub use results::{Results, Runs};
pub use session::{Journey, Session};
pub use start::{Folders, RouteStart, Routes, Start};
pub use troubles::{Trouble, TroubleKind, Troubles};
pub use visit::{Visit, visit_all};
