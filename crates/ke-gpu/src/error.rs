use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET};

/// Why a GPU operation failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum GpuError {
    /// No graphics card in the machine can run the renderer.
    #[error("no graphics adapter meets the requirements ({0})")]
    NoAdapter(String),
    /// The adapter was found but lacks something the renderer always needs.
    #[error("the graphics adapter lacks {0}")]
    Unsupported(&'static str),
    /// The driver stopped the device: a hang, a driver update or an unplugged card.
    #[error("the graphics device was removed during {during}: {reason}")]
    DeviceRemoved {
        /// The call that noticed it.
        during: &'static str,
        /// The driver's reason.
        reason: windows::core::Error,
    },
    /// A heap of descriptors or memory has no room left.
    #[error("out of {0}")]
    Exhausted(&'static str),
    /// A file could not be written.
    #[error("{}: {source}", path.display())]
    File {
        /// The file.
        path: std::path::PathBuf,
        /// The system's error.
        source: std::io::Error,
    },
    /// A Direct3D or DXGI call failed.
    #[error("{call} failed: {source}")]
    Api {
        /// The call that failed.
        call: &'static str,
        /// The system's error.
        source: windows::core::Error,
    },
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
