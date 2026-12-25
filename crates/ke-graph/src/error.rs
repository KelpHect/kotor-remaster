use std::error::Error;
use std::fmt;

use ke_gpu::GpuError;

use crate::Name;

/// Why a frame could not be drawn. Nothing of it was sent to the GPU.
#[derive(Debug)]
#[non_exhaustive]
pub enum GraphError {
    /// A pass needs what is in a resource, and nothing was written into it.
    Unwritten {
        /// The pass.
        pass: Name,
        /// The resource.
        resource: Name,
    },
    /// Two passes each make the whole content of a resource, and nobody looks at the first one's. A pass that adds to
    /// what is there says so with `modify` or `Contents::Keep`.
    Overwritten {
        /// The pass whose work would be lost.
        first: Name,
        /// The pass that writes over it.
        second: Name,
        /// The resource.
        resource: Name,
    },
    /// A pass uses one resource in two ways that exclude each other, such as reading and drawing into it.
    Conflict {
        /// The pass.
        pass: Name,
        /// The resource.
        resource: Name,
    },
    /// A resource from outside the graph wasn't created for what a pass does with it.
    Usage {
        /// The pass.
        pass: Name,
        /// The resource.
        resource: Name,
        /// What is missing in its description.
        needs: &'static str,
    },
    /// A pass declares something its commands can't do, such as a compute pass that is read by pixel shaders.
    Stage {
        /// The pass.
        pass: Name,
        /// The resource.
        resource: Name,
    },
    /// The commands of a pass name a resource that the pass didn't declare for that use.
    Undeclared {
        /// The pass.
        pass: Name,
        /// The resource.
        resource: Name,
    },
    /// The attachments of a pass have different sizes.
    Sizes {
        /// The pass.
        pass: Name,
    },
    /// A pass was started and never given any work.
    NoWork {
        /// The pass.
        pass: Name,
    },
    /// Somebody waits for a picture of a frame that never went to the GPU.
    NotDrawn,
    /// The device layer failed.
    Gpu(GpuError),
}

impl fmt::Display for GraphError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unwritten { pass, resource } => write!(f, "pass {pass:?} needs {resource:?}, which nobody wrote"),
            Self::Overwritten { first, second, resource } => {
                write!(f, "pass {second:?} writes over {resource:?} of pass {first:?}, which nobody used")
            }
            Self::Conflict { pass, resource } => {
                write!(f, "pass {pass:?} uses {resource:?} in two ways that exclude each other")
            }
            Self::Usage { pass, resource, needs } => {
                write!(f, "pass {pass:?} needs {resource:?} to be created with {needs}")
            }
            Self::Stage { pass, resource } => {
                write!(f, "pass {pass:?} declares a use of {resource:?} that none of its commands can have")
            }
            Self::Undeclared { pass, resource } => {
                write!(f, "the commands of pass {pass:?} use {resource:?} in a way it didn't declare")
            }
            Self::Sizes { pass } => write!(f, "the attachments of pass {pass:?} have different sizes"),
            Self::NoWork { pass } => write!(f, "pass {pass:?} has no work"),
            Self::NotDrawn => f.write_str("the frame with this picture was never drawn"),
            Self::Gpu(error) => error.fmt(f),
        }
    }
}

impl Error for GraphError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        if let Self::Gpu(error) = self { error.source() } else { None }
    }
}

impl From<GpuError> for GraphError {
    fn from(error: GpuError) -> Self {
        Self::Gpu(error)
    }
}
