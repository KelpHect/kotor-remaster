use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::Arc;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::core::Interface;

use crate::device::Dropped;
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
struct PipelineInner {
    raw: ID3D12PipelineState,
    kind: PipelineKind,
    device: Device,
}

impl Pipeline {
    /// Which half of the command list it belongs to.
    pub fn kind(&self) -> PipelineKind {
        self.0.kind
    }

    pub(crate) fn raw(&self) -> &ID3D12PipelineState {
        &self.0.raw
    }
}

impl Drop for PipelineInner {
    fn drop(&mut self) {
        self.device.discard(Dropped {
            object: self.raw.cast().expect("pipelines are pageable objects"),
            allocation: None,
            views: Vec::new(),
            targets: Vec::new(),
            depths: Vec::new(),
        });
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
        let mut stream = ComputeStream {
            root: self.root_entry(),
            shader: Entry {
                kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_CS,
                data: bytecode(desc.shader, ShaderStage::Compute),
            },
        };
        let key = PipelineKey::of(&PipelineKind::Compute, &[desc.shader.dxil]);
        self.create_pipeline(desc.name, PipelineKind::Compute, key, &mut stream)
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
        assert!(desc.colors.len() <= 8, "{} colour formats", desc.colors.len());
        let mut formats = D3D12_RT_FORMAT_ARRAY { NumRenderTargets: desc.colors.len() as u32, ..Default::default() };
        for (slot, format) in formats.RTFormats.iter_mut().zip(desc.colors) {
            *slot = format.dxgi();
        }
        let optional = |shader: Option<&Shader>, stage| shader.map_or_else(Default::default, |s| bytecode(s, stage));
        let mut stream = MeshStream {
            root: self.root_entry(),
            amplification: Entry {
                kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_AS,
                data: optional(desc.amplification, ShaderStage::Amplification),
            },
            mesh: Entry { kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_MS, data: bytecode(desc.mesh, ShaderStage::Mesh) },
            pixel: Entry {
                kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_PS,
                data: optional(desc.pixel, ShaderStage::Pixel),
            },
            blend: Entry { kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_BLEND, data: desc.blend.native() },
            rasterizer: Entry {
                kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RASTERIZER,
                data: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: if desc.two_sided { D3D12_CULL_MODE_NONE } else { D3D12_CULL_MODE_BACK },
                    FrontCounterClockwise: true.into(),
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
            },
            depth: Entry { kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL1, data: desc.depth.native() },
            depth_format: Entry {
                kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_DEPTH_STENCIL_FORMAT,
                data: desc.depth_format.map_or(DXGI_FORMAT_UNKNOWN, Format::dxgi),
            },
            formats: Entry { kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_RENDER_TARGET_FORMATS, data: formats },
            samples: Entry {
                kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_SAMPLE_DESC,
                data: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            },
        };
        let state = (PipelineKind::Graphics, desc.colors, desc.depth_format, desc.depth, desc.blend, desc.two_sided);
        let dxil = |shader: Option<&Shader>| shader.map_or(&[][..], |s| s.dxil);
        let key = PipelineKey::of(&state, &[dxil(desc.amplification), desc.mesh.dxil, dxil(desc.pixel)]);
        self.create_pipeline(desc.name, PipelineKind::Graphics, key, &mut stream)
    }

    fn root_entry(&self) -> RootEntry {
        Entry {
            kind: D3D12_PIPELINE_STATE_SUBOBJECT_TYPE_ROOT_SIGNATURE,
            // SAFETY: the root signature is a transparent COM pointer, so its bits are a valid `Option` of it. The copy
            // is never dropped, and the stream it goes into doesn't outlive the device.
            data: unsafe { std::mem::transmute_copy(&self.0.root_signature) },
        }
    }

    fn create_pipeline<S>(&self, name: &str, kind: PipelineKind, key: PipelineKey, stream: &mut S) -> Result<Pipeline> {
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
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` is terminated and lives for the call. A failure only loses the debug name.
        let _ = unsafe { raw.SetName(windows::core::PCWSTR(wide.as_ptr())) };
        Ok(Pipeline(Arc::new(PipelineInner { raw, kind, device: self.clone() })))
    }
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
            DepthFunc: if self == Self::Equal {
                D3D12_COMPARISON_FUNC_EQUAL
            } else {
                D3D12_COMPARISON_FUNC_GREATER_EQUAL
            },
            FrontFace: keep,
            BackFace: keep,
            ..Default::default()
        }
    }
}
