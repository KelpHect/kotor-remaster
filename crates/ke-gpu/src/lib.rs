//! Direct3D 12 device layer.
//!
//! Everything the renderer needs from the GPU goes through this crate: a [`Device`] with its three [`Queue`]s, pooled
//! memory within the budget that Windows grants ([`Device::memory`]), one bindless descriptor heap, uploads, readback,
//! pipelines and presentation. When the device is lost, [`Device::removal`] tells what is known about it.
//!
//! # What "safe" means here
//!
//! Safe functions of this crate cannot break CPU memory safety. They can record work the GPU refuses, such as an index
//! past the end of a buffer in a shader. The debug layer reports that ([`Validation`]), and in the worst case the
//! device is removed and later calls return [`GpuError::DeviceRemoved`].

mod anti_lag;
mod barrier;
mod command;
mod descriptor;
mod device;
mod dump;
mod error;
mod flags;
mod format;
mod heap;
mod memory;
mod pipeline;
mod pipeline_cache;
mod present;
mod queue;
mod reload;
mod removal;
mod resource;
mod rest;
mod shader;
mod shader_data;
mod suballoc;
mod timestamps;
mod transition;
mod upload;
mod upscale;
mod view_slots;

pub use fsr_sys::FsrError;

pub use anti_lag::AntiLag;
pub use barrier::{Barrier, Stages, Use};
pub use command::{Attachment, CommandList, DepthAttachment, LoadOp, PUSH_BYTES, RecordedList};
pub use descriptor::{Filter, Outside, SamplerDesc, SamplerIndex, Sampling, ViewIndex};
pub use device::{AdapterChoice, Caps, Device, DeviceDesc, Message, Validation};
pub use dump::DumpFiles;
pub use error::GpuError;
pub use format::Format;
pub use heap::{Heap, MemoryNeed};
pub use ke_hlsl::ShaderSource;
pub use memory::{MemoryStatus, MemoryUse, Segment};
pub use pipeline::{BlendMode, ComputeDesc, DepthTest, MeshDesc, Pipeline, PipelineKind};
pub use present::{OutputMode, Pacing, Presented, Shown, SwapChain};
pub use queue::{Queue, QueueKind, SyncPoint};
pub use reload::RemadePipelines;
pub use removal::{Command, PageFault, Removal, UnfinishedList};
pub use resource::{Buffer, BufferDesc, MemoryKind, Texture, TextureDesc, TextureUsage};
pub use rest::Rest;
pub use shader::{Shader, ShaderStage};
pub use shader_data::ShaderData;
#[doc(hidden)]
pub use shader_data::place;
pub use timestamps::Timestamps;
pub use transition::{Layout, Reach, Resource, Transition, Uses};
pub use upload::{UploadRing, UploadSlice};
pub use upscale::{UpscaleDesc, UpscaleView, Upscaler};
pub use view_slots::{View, ViewSlots};

/// Shorthand for results of this crate.
pub type Result<T> = std::result::Result<T, GpuError>;
