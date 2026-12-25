use std::error::Error;
use std::{fmt, io};

use ke_gpu::GpuError;
use ke_graph::GraphError;

/// Why a frame couldn't be drawn.
///
/// Something that is wrong with the content is no error here: it goes to the log, and the rest is drawn.
#[derive(Debug)]
#[non_exhaustive]
pub enum RenderError {
    /// The graphics card refused something or is gone.
    Gpu(GpuError),
    /// A mistake in the passes of the frame.
    Graph(GraphError),
    /// Windows refused to start a thread.
    Thread(io::Error),
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gpu(error) => error.fmt(f),
            Self::Graph(error) => error.fmt(f),
            Self::Thread(error) => write!(f, "no thread for the Remaster: {error}"),
        }
    }
}

impl Error for RenderError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Gpu(error) => error.source(),
            Self::Graph(error) => error.source(),
            Self::Thread(error) => Some(error),
        }
    }
}

impl From<GpuError> for RenderError {
    fn from(error: GpuError) -> Self {
        Self::Gpu(error)
    }
}

impl From<GraphError> for RenderError {
    fn from(error: GraphError) -> Self {
        Self::Graph(error)
    }
}
