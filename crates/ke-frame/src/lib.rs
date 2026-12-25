//! The plain data that the threads of the engine exchange.
//!
//! Input and commands go to the game; snapshots, interface views and sound events come out. No logic lives here, so
//! that the game, the renderer, the interface and the audio don't depend on each other.

#![forbid(unsafe_code)]

mod command;
mod draw;
mod input;
mod object;
mod program;
mod settings;
mod snapshot;
mod sound;
mod view;
mod words;

pub use command::Command;
pub use draw::{
    Blend, DrawItem, DrawList, Filter, ImageId, Quad, Rect, Stage, StageCamera, StageClip, StageModel, StageView,
};
pub use input::StepInput;
pub use object::ObjectId;
pub use program::{LoadingView, ProgramCommand, ProgramView, SaveView};
pub use settings::{
    AutoPauseSettings, FeedbackSettings, GameplaySettings, GraphicsSettings, KeySetting, MouseSettings, Settings,
    SoundSettings,
};
pub use snapshot::{AreaSettings, Attachment, Camera, Emitter, Fog, Instance, Light, Motion, Place, Snapshot};
pub use sound::{
    AmbienceChange, AreaAmbience, AreaMusic, AreaSound, Bark, Footstep, Listener, Maker, MusicChange, Reach, Role,
    RoomSound, Sound, SoundChange, SoundEvent, SoundGroup, SoundId, SoundMode, SoundObject, SoundObjectChange,
    SoundTimes, TimeOfDay, Voice,
};
pub use view::{InterfaceView, MemberView};
pub use words::Words;
