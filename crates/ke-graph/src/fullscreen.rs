use ke_gpu::{BlendMode, DepthTest, Device, Format, GpuError, MeshDesc, Pipeline, Shader};

use crate::shaders;

/// Creates a pipeline for [`Pass::fullscreen`](crate::Pass::fullscreen).
///
/// `pixel` runs for every pixel and gets `float4 position : SV_Position` and `float2 uv : UV`, which runs from 0 at the top
/// left to 1 at the bottom right. `colors` are the formats of the targets.
///
/// # Errors
///
/// Fails when the driver rejects the shader or its combination with the formats.
pub fn fullscreen_pipeline(
    device: &Device,
    name: &str,
    pixel: &Shader,
    colors: &[Format],
    blend: BlendMode,
) -> Result<Pipeline, GpuError> {
    multisampled_fullscreen_pipeline(device, name, pixel, colors, blend, 1)
}

/// The same for targets with this many samples.
///
/// # Errors
///
/// Fails when the driver rejects the shader or its combination with the formats and samples.
pub fn multisampled_fullscreen_pipeline(
    device: &Device,
    name: &str,
    pixel: &Shader,
    colors: &[Format],
    blend: BlendMode,
    samples: u8,
) -> Result<Pipeline, GpuError> {
    let desc = MeshDesc {
        name,
        amplification: None,
        mesh: &shaders::FULLSCREEN_MS,
        pixel: Some(pixel),
        colors,
        depth_format: None,
        depth: DepthTest::Off,
        blend,
        two_sided: true,
    };
    device.create_multisampled_pipeline(&desc, samples)
}
