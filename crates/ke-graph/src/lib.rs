//! The render graph: a frame is a list of passes that declare what they read and write.
//!
//! From that the graph works out everything between the passes: which of them are needed at all, where the memory of
//! textures that live for one frame lies, all barriers, what runs beside the drawing on the compute queue, and how the
//! command lists are divided among the worker threads. It also times every pass, and can hand any resource to the CPU.
//!
//! For whoever works on a pass: [`Graph::watch_shaders`] draws with a changed shader as soon as its file is saved,
//! [`Frame::show`] puts any texture on the screen, and [`Graph::scramble_leftovers`] finds passes that read what they
//! should have written first.
//!
//! ```no_run
//! # use ke_gpu::{Device, Format, Pipeline, SwapChain, Pacing};
//! # use ke_graph::{Contents, Extent, Graph, GraphError};
//! # use ke_jobs::Workers;
//! ke_gpu::shader_data! {
//!     /// What `shrink.cs.hlsl` calls `Push`.
//!     struct Shrink { source: ke_gpu::ViewIndex, target: ke_gpu::ViewIndex, size: Extent }
//!     struct Show { source: ke_gpu::ViewIndex }
//! }
//!
//! # fn draw_scene(frame: &mut ke_graph::Frame<'_>) {}
//! fn draw(graph: &mut Graph, chain: &SwapChain, shrink: &Pipeline, show: &Pipeline, workers: &Workers)
//! -> Result<(), GraphError> {
//!     let mut frame = graph.begin(Extent::from(chain.size()))?;
//!     let size = frame.drawing();
//!     let scene = frame.texture("scene", Format::Rgba16Float, size);
//!     // ... passes that draw the scene ...
//!
//!     let half = size.divided_by(2);
//!     let small = frame.texture("small scene", Format::Rgba16Float, half);
//!     let mut pass = frame.pass("shrink");
//!     let push = Shrink { source: pass.read(scene), target: pass.write(small), size: half };
//!     pass.dispatch(shrink, &push, half.groups(8));
//!
//!     let output = frame.output(chain.current());
//!     let mut pass = frame.pass("show");
//!     let push = Show { source: pass.read(small) };
//!     pass.color(output, Contents::Replace);
//!     pass.fullscreen(show, &push);
//!
//!     frame.run(workers)?;
//!     chain.present(Pacing::VSync)?;
//!     Ok(())
//! }
//! ```

#![forbid(unsafe_code)]

mod capture;
mod commands;
mod declare;
mod error;
mod frame;
mod fullscreen;
mod graph;
mod handle;
mod history;
mod name;
mod pass;
mod plan;
mod pool;
mod record;
mod reload;
mod scramble;
mod show;
mod size;

mod shaders {
    include!(concat!(env!("OUT_DIR"), "/shaders.rs"));
}

pub use capture::{BufferCapture, Capture, Picture};
pub use commands::{Commands, Upscale};
pub use error::GraphError;
pub use frame::Frame;
pub use fullscreen::{fullscreen_pipeline, multisampled_fullscreen_pipeline};
pub use graph::{Graph, Overhead, PassTime, ResourceInfo};
pub use handle::{BufferId, ResourceId, TextureId};
pub use history::{History, Kept};
pub use name::Name;
pub use pass::{Contents, Pass};
pub use size::{Extent, FrameSize, Shape};
