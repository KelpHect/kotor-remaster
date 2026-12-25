use ke_hlsl::ShaderSource;

/// Which stage a shader runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderStage {
    /// Decides which mesh shader groups run.
    Amplification,
    /// Makes triangles.
    Mesh,
    /// Colours pixels.
    Pixel,
    /// General computation.
    Compute,
}

/// A shader compiled at build time by `ke-hlsl`, against the program's one root signature.
#[derive(Clone, Copy, Debug)]
pub struct Shader {
    /// File name without extension.
    pub name: &'static str,
    /// The stage it was compiled for.
    pub stage: ShaderStage,
    /// Signed DXIL.
    pub dxil: &'static [u8],
    /// Its file, in a development build. See [`Device::watch_list`](crate::Device::watch_list).
    pub source: Option<ShaderSource>,
}
