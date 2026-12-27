use std::error::Error;
use std::fmt;
use std::io;
use std::path::PathBuf;

use fsr_sys::FsrError;
use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET};

/// Why a GPU operation failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum GpuError {
    /// This Windows can't load a Direct3D of our own. It lacks updates that came out in September 2023.
    OldWindows,
    /// The Direct3D that belongs to the program is missing or damaged.
    Runtime {
        /// Its folder.
        folder: PathBuf,
        /// The system's error.
        source: windows::core::Error,
    },
    /// No graphics card in the machine can run the renderer. The text says what each one lacks.
    NoAdapter(String),
    /// The adapter was found but lacks something the renderer always needs.
    Unsupported(&'static str),
    /// The driver stopped the device: a hang, a driver update or an unplugged card.
    DeviceRemoved {
        /// The call that noticed it.
        during: &'static str,
        /// The driver's reason.
        reason: windows::core::Error,
    },
    /// A heap of descriptors or memory has no room left.
    Exhausted(&'static str),
    /// AMD's upscaler can't be used.
    Upscaler(FsrError),
    /// A file could not be written.
    File {
        /// The file.
        path: PathBuf,
        /// The system's error.
        source: io::Error,
    },
    /// A Direct3D or DXGI call failed.
    Api {
        /// The call that failed.
        call: &'static str,
        /// The system's error.
        source: windows::core::Error,
    },
}

impl fmt::Display for GpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::OldWindows => write!(f, "this Windows can't load the Direct3D of the program"),
            Self::Runtime { folder, source } => {
                write!(f, "the Direct3D in {} is missing or damaged: {source}", folder.display())
            }
            Self::NoAdapter(reasons) => write!(f, "no graphics adapter meets the requirements ({reasons})"),
            Self::Unsupported(what) => write!(f, "the graphics adapter lacks {what}"),
            Self::DeviceRemoved { during, reason } => {
                write!(f, "the graphics device was removed during {during}: {reason}")
            }
            Self::Exhausted(what) => write!(f, "out of {what}"),
            Self::Upscaler(source) => source.fmt(f),
            Self::File { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Api { call, source } => write!(f, "{call} failed: {source}"),
        }
    }
}

impl Error for GpuError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::File { source, .. } => Some(source),
            Self::Upscaler(source) => source.source(),
            Self::DeviceRemoved { reason: source, .. } | Self::Api { source, .. } | Self::Runtime { source, .. } => {
                Some(source)
            }
            Self::OldWindows | Self::NoAdapter(_) | Self::Unsupported(_) | Self::Exhausted(_) => None,
        }
    }
}

impl From<FsrError> for GpuError {
    fn from(error: FsrError) -> Self {
        Self::Upscaler(error)
    }
}

/// Names the failing call on a system error.
pub(crate) trait Context<T> {
    fn during(self, call: &'static str) -> Result<T, GpuError>;
}

impl<T> Context<T> for windows::core::Result<T> {
    fn during(self, call: &'static str) -> Result<T, GpuError> {
        self.map_err(|source| {
            let lost = [DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_RESET];
            if lost.contains(&source.code()) {
                GpuError::DeviceRemoved { during: call, reason: source }
            } else {
                GpuError::Api { call, source }
            }
        })
    }
}
