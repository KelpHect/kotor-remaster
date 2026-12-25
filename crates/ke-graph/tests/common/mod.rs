//! What the tests on the software adapter share.

#![allow(dead_code, reason = "every test program uses another part of it")]

use std::path::{Path, PathBuf};

use ke_gpu::{
    AdapterChoice, BlendMode, ComputeDesc, Device, DeviceDesc, Format, Pipeline, Shader, Validation, ViewIndex,
    shader_data,
};
use ke_graph::{Contents, Extent, Frame, TextureId, fullscreen_pipeline};
use ke_jobs::Workers;

pub mod shaders {
    include!(concat!(env!("OUT_DIR"), "/shaders.rs"));
}

/// Opens the software adapter with every check that Direct3D has.
pub fn open() -> Device {
    let sdk = PathBuf::from(env!("KE_DIRECTX_SDK"));
    Device::new(&software(&sdk)).expect("the software adapter meets the requirements")
}

/// The software adapter from the folder of the DirectX packages, with every check.
pub fn software(sdk: &Path) -> DeviceDesc {
    DeviceDesc {
        adapter: AdapterChoice::Software(Some(sdk.join("microsoft.direct3d.warp/build/native/bin/x64/d3d10warp.dll"))),
        validation: Validation::CallsAndShaders,
        pipeline_cache: None,
        dump_folder: None,
        video_budget: None,
        agility: Some(sdk.join("microsoft.direct3d.d3d12/build/native/bin/x64")),
    }
}

pub fn assert_clean(device: &Device) {
    let problems: Vec<_> = device.take_messages().into_iter().filter(|m| m.is_problem).map(|m| m.text).collect();
    assert!(problems.is_empty(), "the debug layer complained:\n{}", problems.join("\n"));
}

pub fn workers(threads: usize) -> Workers {
    Workers::new(threads).expect("threads start")
}

pub fn compute(device: &Device, shader: &Shader) -> Pipeline {
    device.create_compute_pipeline(&ComputeDesc { name: shader.name, shader }).expect("compute pipeline")
}

pub fn floats(bytes: &[u8]) -> Vec<f32> {
    bytes.as_chunks().0.iter().map(|word| f32::from_le_bytes(*word)).collect()
}

shader_data! {
    pub struct Pattern {
        pub target: ViewIndex,
        pub seed: u32,
        pub size: Extent,
    }

    pub struct Blur {
        pub source: ViewIndex,
        pub target: ViewIndex,
        pub size: Extent,
    }

    pub struct Blend {
        pub source: ViewIndex,
        pub target: ViewIndex,
        pub size: Extent,
        pub share: f32,
    }

    pub struct Layers {
        pub target: ViewIndex,
        pub size: Extent,
    }

    pub struct Rows {
        pub source: ViewIndex,
        pub target: ViewIndex,
        pub size: Extent,
    }

    pub struct ShowRows {
        pub rows: ViewIndex,
        pub depth: ViewIndex,
        pub scale: f32,
    }

    pub struct ToneMap {
        pub source: ViewIndex,
        pub exposure: f32,
    }

    pub struct Quad {
        pub from: [f32; 2],
        pub to: [f32; 2],
        pub depth: f32,
    }
}

/// The pipelines of the passes below.
pub struct Pipelines {
    pub pattern: Pipeline,
    pub blur: Pipeline,
    pub blend: Pipeline,
    pub rows: Pipeline,
    pub tone_map: Pipeline,
}

impl Pipelines {
    pub fn new(device: &Device, output: Format) -> Self {
        let tone_map = &shaders::TEST_TONE_MAP_PS;
        Self {
            pattern: compute(device, &shaders::TEST_PATTERN_CS),
            blur: compute(device, &shaders::TEST_BLUR_CS),
            blend: compute(device, &shaders::TEST_BLEND_CS),
            rows: compute(device, &shaders::TEST_ROWS_CS),
            tone_map: fullscreen_pipeline(device, "tone map", tone_map, &[output], BlendMode::Opaque)
                .expect("full-screen pipeline"),
        }
    }
}

/// Fills a new texture with a pattern.
pub fn pattern<'f>(
    frame: &mut Frame<'f>,
    pipelines: &Pipelines,
    name: &'static str,
    size: Extent,
    seed: u32,
) -> TextureId<'f> {
    let target = frame.texture(name, Format::Rgba32Float, size);
    let mut pass = frame.pass("pattern");
    let push = Pattern { target: pass.write(target), seed, size };
    pass.dispatch(&pipelines.pattern, &push, size.groups(8));
    target
}

/// An everyday compute pass: a texture in, a new texture out.
pub fn blur<'f>(frame: &mut Frame<'f>, pipelines: &Pipelines, source: TextureId<'f>) -> TextureId<'f> {
    let size = frame.size_of(source);
    let target = frame.texture("blurred", Format::Rgba32Float, size);
    let mut pass = frame.pass("blur");
    let push = Blur { source: pass.read(source), target: pass.write(target), size };
    pass.dispatch(&pipelines.blur, &push, size.groups(8));
    target
}

/// An everyday full-screen pass: a texture in, every pixel of a target out.
pub fn tone_map<'f>(frame: &mut Frame<'f>, pipelines: &Pipelines, scene: TextureId<'f>, target: TextureId<'f>) {
    let mut pass = frame.pass("tone map");
    let push = ToneMap { source: pass.read(scene), exposure: 0.25 };
    pass.color(target, Contents::Replace);
    pass.fullscreen(&pipelines.tone_map, &push);
}
