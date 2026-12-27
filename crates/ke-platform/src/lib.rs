//! What the engine needs from Windows apart from the graphics card, as safe functions and types.
//!
//! One module per device or service. Like `ke-gpu`, this crate may contain `unsafe`; the crates that use it may not.

mod audio;
mod cursor;
mod error;
mod fault;
mod file;
mod input;
mod message;
mod pad;
mod pipe;
#[cfg(feature = "test-util")]
mod player;
mod registry;
#[cfg(any(test, feature = "test-util"))]
pub mod testing;
mod thread;
mod watch;
mod window;

pub use audio::{SoundOutput, SoundTarget};
pub use cursor::{Cursor, CursorImage};
pub use error::Error;
pub use fault::{Fault, provoke_fault, watch_faults};
pub use file::{FileStamp, free_space};
pub use input::{Key, MouseButton};
pub use message::show_error;
pub use pad::{Pad, PadKey, Pads};
pub use pipe::{PipeListener, connect_pipe};
pub use registry::{Hive, registry_text};
pub use thread::{OnTime, run_on_time};
pub use watch::FolderWatch;
pub use window::{Event, Pointer, Window, WindowDesc, WindowHandle};

/// Shorthand for results of this crate.
pub type Result<T> = std::result::Result<T, Error>;
