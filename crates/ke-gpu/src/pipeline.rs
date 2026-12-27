use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::{Arc, RwLock, RwLockReadGuard};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::core::Interface;

use crate::device::{Dropped, set_name};
use crate::error::Context;
use crate::pipeline_cache::PipelineKey;
use crate::{Device, Format, Result, Shader, ShaderStage};

/// Which half of the command list a pipeline belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PipelineKind {
    /// Mesh or vertex shaders with a pixel shader.
    Graphics,
    /// A compute shader.
    Compute,
}

/// How a draw combines with what is already in the target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BlendMode {
    /// Replace it.
    #[default]
    Opaque,
    /// Mix by the source's alpha.
    Alpha,
    /// Mix by alpha, with colour already multiplied by it.
    Premultiplied,
    /// Add the source, scaled by its alpha.
    Additive,
}

/// How a draw uses the depth attachment. Depth is reversed: 1 is near and 0 is far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DepthTest {
    /// No depth attachment, or ignore it.
    #[default]
    Off,
    /// Draw what is nearer or equal, and write its depth.
    Write,
    /// Draw what is nearer or equal, and leave the depth alone.
    ReadOnly,
    /// Draw only what has exactly the stored depth.
    Equal,
    /// Draw only what is behind the stored depth, and leave that alone.
    Behind,
}

/// A compute pipeline to create.
#[derive(Clone, Copy, Debug)]
pub struct ComputeDesc<'a> {
    /// Name shown by the debug layer and capture tools.
    pub name: &'a str,
    /// The compute shader.
    pub shader: &'a Shader,
}

/// A mesh shader pipeline to create.
#[derive(Clone, Copy, Debug)]
pub struct MeshDesc<'a> {
    /// Name shown by the debug layer and capture tools.
    pub name: &'a str,
    /// Decides which mesh shader groups run, if there is one.
    pub amplification: Option<&'a Shader>,
    /// Makes the triangles.
    pub mesh: &'a Shader,
    /// Colours the pixels. `None` for depth-only passes.
    pub pixel: Option<&'a Shader>,
    /// Formats of the colour attachments.
    pub colors: &'a [Format],
    /// Format of the depth attachment.
    pub depth_format: Option<Format>,
    /// How the depth attachment is used.
    pub depth: DepthTest,
    /// How colours combine with the attachments.
    pub blend: BlendMode,
    /// Draw triangles seen from behind too.
    pub two_sided: bool,
}

/// Compiled shaders with their fixed state. Clones share it.
#[derive(Clone, Debug)]
pub struct Pipeline(Arc<PipelineInner>);

#[derive(Debug)]
pub(crate) struct PipelineInner {
    pub(crate) name: Box<str>,
    kind: PipelineKind,
    device: Device,
    /// Only a development build ever replaces it.
    state: RwLock<PipelineState>,
}

/// What a pipeline is now, and what it was made from.
#[derive(Debug)]
pub(crate) struct PipelineState {
    pub(crate) raw: ID3D12PipelineState,
    pub(crate) recipe: Recipe,
}

/// Everything a pipeline is made from.
#[derive(Clone, Debug)]
pub(crate) enum Recipe {
    Compute(Shader),
    Mesh(Box<MeshRecipe>),
}

/// The same as [`MeshDesc`], but nothing in it is borrowed.
#[derive(Clone, Debug)]
pub(crate) struct MeshRecipe {
    amplification: Option<Shader>,
    mesh: Shader,
    pixel: Option<Shader>,
    colors: Vec<Format>,
    depth_format: Option<Format>,
    depth: DepthTest,
    blend: BlendMode,
    two_sided: bool,
    samples: u8,
}

impl Recipe {
    pub(crate) fn shaders_mut(&mut self) -> impl Iterator<Item = &mut Shader> {
        let shaders = match self {
            Self::Compute(shader) => [Some(shader), None, None],
            Self::Mesh(recipe) => [recipe.amplification.as_mut(), Some(&mut recipe.mesh), recipe.pixel.as_mut()],
        };
        shaders.into_iter().flatten()
    }
}

impl Pipeline {
    /// Which half of the command list it belongs to.
    pub fn kind(&self) -> PipelineKind {
        self.0.kind
    }

    pub(crate) fn state(&self) -> RwLockReadGuard<'_, PipelineState> {
        self.0.state()
    }
}

impl PipelineInner {
    pub(crate) fn state(&self) -> RwLockReadGuard<'_, PipelineState> {
        self.state.read().expect("nothing panics while a pipeline is replaced")
    }

    /// Notes what the pipeline should be made from by now, although the driver refused it.
    pub(crate) fn note(&self, recipe: Recipe) {
        self.state.write().expect("nothing panics while a pipeline is replaced").recipe = recipe;
    }

    /// Uses another state from now on. The GPU may still be working with the old one.
    pub(crate) fn replace(&self, state: PipelineState) {
        let old = {
            let mut current = self.state.write().expect("nothing panics while a pipeline is replaced");
            std::mem::replace(&mut *current, state)
        };
        self.device.discard(Dropped { object: old.raw.cast().ok(), ..Default::default() });
    }
}

impl Drop for PipelineInner {
    fn drop(&mut self) {
        self.device.discard(Dropped { object: self.state().raw.cast().ok(), ..Default::default() });
    }
}

/// One entry of a pipeline state stream: its type, then its data at pointer alignment.
#[repr(C, align(8))]
struct Entry<T> {
    kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE,
    data: T,
}

/// The root signature pointer in a stream, borrowed from the device.
type RootEntry = Entry<ManuallyDrop<Option<ID3D12RootSignature>>>;

#[repr(C)]
struct ComputeStream {
    root: RootEntry,
    shader: Entry<D3D12_SHADER_BYTECODE>,
}

#[repr(C)]
struct MeshStream {
    root: RootEntry,
    amplification: Entry<D3D12_SHADER_BYTECODE>,
    mesh: Entry<D3D12_SHADER_BYTECODE>,
    pixel: Entry<D3D12_SHADER_BYTECODE>,
    blend: Entry<D3D12_BLEND_DESC>,
    rasterizer: Entry<D3D12_RASTERIZER_DESC>,
    depth: Entry<D3D12_DEPTH_STENCIL_DESC1>,
    depth_format: Entry<DXGI_FORMAT>,
    formats: Entry<D3D12_RT_FORMAT_ARRAY>,
    samples: Entry<DXGI_SAMPLE_DESC>,
}

impl Device {
    /// Creates a compute pipeline.
    ///
    /// # Errors
    ///
    /// Fails when the driver rejects the shader.
    ///
    /// # Panics
    ///
    /// Panics when the shader isn't a compute shader.
    pub fn create_compute_pipeline(&self, desc: &ComputeDesc<'_>) -> Result<Pipeline> {
        self.create_pipeline(desc.name, PipelineKind::Compute, Recipe::Compute(*desc.shader))
    }

    /// Creates a mesh shader pipeline.
    ///
    /// # Errors
    ///
    /// Fails when the driver rejects the shaders or their combination with the formats.
    ///
    /// # Panics
    ///
    /// Panics when a shader is in the wrong slot or there are more than 8 colour formats.
    pub fn create_mesh_pipeline(&self, desc: &MeshDesc<'_>) -> Result<Pipeline> {
        self.create_multisampled_pipeline(desc, 1)
    }

    /// Creates a mesh shader pipeline that draws into targets with this many samples.
    ///
    /// # Errors
    ///
    /// Fails when the driver rejects the shaders or their combination with the formats and samples.
    ///
    /// # Panics
    ///
    /// Panics when a shader is in the wrong slot or there are more than 8 colour formats.
    pub fn create_multisampled_pipeline(&self, desc: &MeshDesc<'_>, samples: u8) -> Result<Pipeline> {
        let recipe = MeshRecipe {
            amplification: desc.amplification.copied(),
            mesh: *desc.mesh,
            pixel: desc.pixel.copied(),
            colors: desc.colors.to_vec(),
            depth_format: desc.depth_format,
            depth: desc.depth,
            blend: desc.blend,
            two_sided: desc.two_sided,
            samples,
        };
        self.create_pipeline(desc.name, PipelineKind::Graphics, Recipe::Mesh(Box::new(recipe)))
    }

    fn create_pipeline(&self, name: &str, kind: PipelineKind, recipe: Recipe) -> Result<Pipeline> {
        let state = RwLock::new(self.compile(name, recipe)?);
        let inner = Arc::new(PipelineInner { name: name.into(), kind, device: self.clone(), state });
        self.watch(&inner);
        Ok(Pipeline(inner))
    }

    /// Lets the driver compile a pipeline, or finds it in the cache.
    pub(crate) fn compile(&self, name: &str, recipe: Recipe) -> Result<PipelineState> {
        let raw = match &recipe {
            Recipe::Compute(shader) => {
                let mut stream = ComputeStream {
                    root: self.root_entry(),
                    shader: Entry {
                        kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS,
                        data: bytecode(shader, ShaderStage::Compute),
                    },
                };
                let key = PipelineKey::of(&PipelineKind::Compute, &[shader.dxil]);
                self.create_state(name, key, &mut stream)?
            }
            Recipe::Mesh(recipe) => {
                let MeshRecipe { amplification, mesh, pixel, colors, depth_format, depth, blend, two_sided, samples } =
                    &**recipe;
                let (amplification, pixel) = (amplification.as_ref(), pixel.as_ref());
                let mut stream = MeshStream {
                    root: self.root_entry(),
                    amplification: optional(
                        D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_AS,
                        amplification,
                        ShaderStage::Amplification,
                    ),
                    mesh: optional(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS, Some(mesh), ShaderStage::Mesh),
                    pixel: optional(D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS, pixel, ShaderStage::Pixel),
                    blend: Entry { kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND, data: blend.native() },
                    rasterizer: Entry {
                        kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER,
                        data: D3D12_RASTERIZER_DESC {
                            FillMode: D3D12_FILL_MODE_SOLID,
                            CullMode: if *two_sided { D3D12_CULL_MODE_NONE } else { D3D12_CULL_MODE_BACK },
                            FrontCounterClockwise: true.into(),
                            DepthClipEnable: true.into(),
                            ..Default::default()
                        },
                    },
                    depth: Entry { kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL1, data: depth.native() },
                    depth_format: Entry {
                        kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL_FORMAT,
                        data: depth_format.map_or(DXGI_FORMAT_UNKNOWN, Format::dxgi),
                    },
                    formats: Entry {
                        kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS,
                        data: target_formats(colors),
                    },
                    samples: Entry {
                        kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_DESC,
                        data: DXGI_SAMPLE_DESC { Count: (*samples).into(), Quality: 0 },
                    },
                };
                let state = (PipelineKind::Graphics, colors, depth_format, depth, blend, two_sided, samples);
                let dxil = |shader: Option<&Shader>| shader.map_or(&[][..], |s| s.dxil);
                let key = PipelineKey::of(&state, &[dxil(amplification), mesh.dxil, dxil(pixel)]);
                self.create_state(name, key, &mut stream)?
            }
        };
        Ok(PipelineState { raw, recipe })
    }

    fn root_entry(&self) -> RootEntry {
        Entry {
            kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE,
            // SAFETY: the root signature is a transparent COM pointer, so its bits are a valid `Option` of it. The copy
            // is never dropped, and the stream it goes into doesn't outlive the device.
            data: unsafe { std::mem::transmute_copy(&self.0.root_signature) },
        }
    }

    fn create_state<S>(&self, name: &str, key: PipelineKey, stream: &mut S) -> Result<ID3D12PipelineState> {
        let desc = D3D12_PIPELINE_STATE_STREAM_DESC {
            SizeInBytes: size_of::<S>(),
            pPipelineStateSubobjectStream: std::ptr::from_mut(stream).cast::<c_void>(),
        };
        let cache = self.0.pipelines.as_ref();
        let raw: ID3D12PipelineState = match cache.and_then(|cache| cache.load(key, &desc)) {
            Some(cached) => cached,
            None => {
                // SAFETY: both stream types are `repr(C)` sequences of `Entry`, which is the layout the runtime parses,
                // and the shader bytes they point to are static.
                let made: ID3D12PipelineState =
                    unsafe { self.0.raw.CreatePipelineState(&desc) }.during("ID3D12Device2::CreatePipelineState")?;
                if let Some(cache) = cache {
                    cache.store(key, &made);
                }
                made
            }
        };
        set_name(&raw, name);
        Ok(raw)
    }
}

fn optional(
    kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE,
    shader: Option<&Shader>,
    stage: ShaderStage,
) -> Entry<D3D12_SHADER_BYTECODE> {
    Entry { kind, data: shader.map_or_else(Default::default, |shader| bytecode(shader, stage)) }
}

fn target_formats(colors: &[Format]) -> D3D12_RT_FORMAT_ARRAY {
    assert!(colors.len() <= 8, "{} colour formats", colors.len());
    let mut formats = D3D12_RT_FORMAT_ARRAY { NumRenderTargets: colors.len() as u32, ..Default::default() };
    for (slot, format) in formats.RTFormats.iter_mut().zip(colors) {
        *slot = format.dxgi();
    }
    formats
}

fn bytecode(shader: &Shader, stage: ShaderStage) -> D3D12_SHADER_BYTECODE {
    assert_eq!(shader.stage, stage, "shader {} is in the wrong slot", shader.name);
    D3D12_SHADER_BYTECODE { pShaderBytecode: shader.dxil.as_ptr().cast(), BytecodeLength: shader.dxil.len() }
}

impl BlendMode {
    fn native(self) -> D3D12_BLEND_DESC {
        let (source, target) = match self {
            Self::Opaque => (D3D12_BLEND_ONE, D3D12_BLEND_ZERO),
            Self::Alpha => (D3D12_BLEND_SRC_ALPHA, D3D12_BLEND_INV_SRC_ALPHA),
            Self::Premultiplied => (D3D12_BLEND_ONE, D3D12_BLEND_INV_SRC_ALPHA),
            Self::Additive => (D3D12_BLEND_SRC_ALPHA, D3D12_BLEND_ONE),
        };
        let slot = D3D12_RENDER_TARGET_BLEND_DESC {
            BlendEnable: (self != Self::Opaque).into(),
            SrcBlend: source,
            DestBlend: target,
            BlendOp: D3D12_BLEND_OP_ADD,
            SrcBlendAlpha: D3D12_BLEND_ONE,
            DestBlendAlpha: if self == Self::Additive { D3D12_BLEND_ONE } else { D3D12_BLEND_INV_SRC_ALPHA },
            BlendOpAlpha: D3D12_BLEND_OP_ADD,
            LogicOp: D3D12_LOGIC_OP_NOOP,
            RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
            ..Default::default()
        };
        D3D12_BLEND_DESC { RenderTarget: [slot; 8], ..Default::default() }
    }
}

impl DepthTest {
    fn native(self) -> D3D12_DEPTH_STENCIL_DESC1 {
        let keep = D3D12_DEPTH_STENCILOP_DESC {
            StencilFailOp: D3D12_STENCIL_OP_KEEP,
            StencilDepthFailOp: D3D12_STENCIL_OP_KEEP,
            StencilPassOp: D3D12_STENCIL_OP_KEEP,
            StencilFunc: D3D12_COMPARISON_FUNC_ALWAYS,
        };
        D3D12_DEPTH_STENCIL_DESC1 {
            DepthEnable: (self != Self::Off).into(),
            DepthWriteMask: if self == Self::Write { D3D12_DEPTH_WRITE_MASK_ALL } else { D3D12_DEPTH_WRITE_MASK_ZERO },
            DepthFunc: match self {
                Self::Equal => D3D12_COMPARISON_FUNC_EQUAL,
                Self::Behind => D3D12_COMPARISON_FUNC_LESS,
                Self::Off | Self::Write | Self::ReadOnly => D3D12_COMPARISON_FUNC_GREATER_EQUAL,
            },
            FrontFace: keep,
            BackFace: keep,
            ..Default::default()
        }
    }
}
