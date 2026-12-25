//! Direct3D 12 device layer.
//!
//! Everything the renderer needs from the GPU goes through this crate: a [`Device`] with its three [`Queue`]s, pooled
//! memory, one bindless descriptor heap, uploads, readback, pipelines and presentation. It is the only engine crate
//! that contains `unsafe`.
//!
//! # What "safe" means here
//!
//! Safe functions of this crate cannot break CPU memory safety. They can record work the GPU refuses, such as an index
//! past the end of a buffer in a shader. The debug layer reports that ([`Validation`]), and in the worst case the
//! device is removed and later calls return [`GpuError::DeviceRemoved`].

mod barrier;
mod command;
mod descriptor;
mod device;
mod dump;
mod error;
mod flags;
mod format;
mod memory;
mod pipeline;
mod pipeline_cache;
mod present;
mod queue;
mod removal;
mod resource;
mod shader;
mod suballoc;
mod upload;

pub use barrier::{Barrier, Stages, Use};
pub use command::{Attachment, CommandList, DepthAttachment, LoadOp, PUSH_BYTES, RecordedList};
pub use descriptor::{Filter, Outside, SamplerDesc, SamplerIndex, Sampling, ViewIndex};
pub use device::{AdapterChoice, Caps, Device, DeviceDesc, Message, Validation};
pub use dump::DumpFiles;
pub use error::GpuError;
pub use format::Format;
pub use pipeline::{BlendMode, ComputeDesc, DepthTest, MeshDesc, Pipeline, PipelineKind};
pub use present::{OutputMode, Pacing, SwapChain};
pub use queue::{Queue, QueueKind, SyncPoint};
pub use removal::{Command, PageFault, Removal, UnfinishedList};
pub use resource::{Buffer, BufferDesc, MemoryKind, Texture, TextureDesc, TextureUsage};
pub use shader::{Shader, ShaderStage};
pub use upload::{UploadRing, UploadSlice};

/// Shorthand for results of this crate.
pub type Result<T> = std::result::Result<T, GpuError>;
