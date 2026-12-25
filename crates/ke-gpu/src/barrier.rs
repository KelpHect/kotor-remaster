use std::mem::ManuallyDrop;

use windows::Win32::Graphics::Direct3D12::*;

use crate::{Buffer, Texture};

bitflags::bitflags! {
    /// Shader stages that touch a resource.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct Stages: u8 {
        /// Amplification, mesh and vertex shaders.
        const GEOMETRY = 1;
        /// Pixel shaders.
        const PIXEL = 2;
        /// Compute shaders.
        const COMPUTE = 4;
    }
}

/// How a pass uses a resource. The pair of uses around a pass boundary decides the barrier between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Use {
    /// Not used yet, or its contents may be thrown away.
    Undefined,
    /// Colour output.
    RenderTarget,
    /// Depth and stencil output.
    DepthWrite,
    /// Depth test without writes, and shader reads of the same depth.
    DepthRead,
    /// Read by shaders.
    ShaderRead(Stages),
    /// Read and written by shaders without order between invocations.
    ShaderWrite(Stages),
    /// Source of a copy.
    CopySource,
    /// Destination of a copy.
    CopyDest,
    /// Arguments of an indirect draw or dispatch.
    IndirectArgs,
    /// The shading rate image.
    ShadingRate,
    /// Shown on screen, or handed to another queue.
    Common,
}

impl Use {
    /// Whether the GPU changes the resource in this use.
    pub fn writes(self) -> bool {
        matches!(self, Self::RenderTarget | Self::DepthWrite | Self::ShaderWrite(_) | Self::CopyDest)
    }

    fn sync(self) -> D3D12_BARRIER_SYNC {
        match self {
            Self::Undefined | Self::Common => D3D12_BARRIER_SYNC_NONE,
            Self::RenderTarget => D3D12_BARRIER_SYNC_RENDER_TARGET,
            Self::DepthWrite => D3D12_BARRIER_SYNC_DEPTH_STENCIL,
            Self::DepthRead => D3D12_BARRIER_SYNC_DEPTH_STENCIL | D3D12_BARRIER_SYNC_ALL_SHADING,
            Self::ShaderRead(stages) | Self::ShaderWrite(stages) => stages.sync(),
            Self::CopySource | Self::CopyDest => D3D12_BARRIER_SYNC_COPY,
            Self::IndirectArgs => D3D12_BARRIER_SYNC_EXECUTE_INDIRECT,
            Self::ShadingRate => D3D12_BARRIER_SYNC_PIXEL_SHADING,
        }
    }

    fn access(self) -> D3D12_BARRIER_ACCESS {
        match self {
            Self::Undefined => D3D12_BARRIER_ACCESS_NO_ACCESS,
            Self::Common => D3D12_BARRIER_ACCESS_NO_ACCESS,
            Self::RenderTarget => D3D12_BARRIER_ACCESS_RENDER_TARGET,
            Self::DepthWrite => D3D12_BARRIER_ACCESS_DEPTH_STENCIL_WRITE,
            Self::DepthRead => D3D12_BARRIER_ACCESS_DEPTH_STENCIL_READ | D3D12_BARRIER_ACCESS_SHADER_RESOURCE,
            Self::ShaderRead(_) => D3D12_BARRIER_ACCESS_SHADER_RESOURCE,
            Self::ShaderWrite(_) => D3D12_BARRIER_ACCESS_UNORDERED_ACCESS,
            Self::CopySource => D3D12_BARRIER_ACCESS_COPY_SOURCE,
            Self::CopyDest => D3D12_BARRIER_ACCESS_COPY_DEST,
            Self::IndirectArgs => D3D12_BARRIER_ACCESS_INDIRECT_ARGUMENT,
            Self::ShadingRate => D3D12_BARRIER_ACCESS_SHADING_RATE_SOURCE,
        }
    }

    pub(crate) fn layout(self) -> D3D12_BARRIER_LAYOUT {
        match self {
            Self::Undefined => D3D12_BARRIER_LAYOUT_UNDEFINED,
            Self::RenderTarget => D3D12_BARRIER_LAYOUT_RENDER_TARGET,
            Self::DepthWrite => D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE,
            Self::DepthRead => D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_READ,
            Self::ShaderRead(_) => D3D12_BARRIER_LAYOUT_SHADER_RESOURCE,
            Self::ShaderWrite(_) => D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS,
            Self::CopySource => D3D12_BARRIER_LAYOUT_COPY_SOURCE,
            Self::CopyDest => D3D12_BARRIER_LAYOUT_COPY_DEST,
            Self::ShadingRate => D3D12_BARRIER_LAYOUT_SHADING_RATE_SOURCE,
            Self::IndirectArgs | Self::Common => D3D12_BARRIER_LAYOUT_COMMON,
        }
    }
}

impl Stages {
    fn sync(self) -> D3D12_BARRIER_SYNC {
        let mut sync = D3D12_BARRIER_SYNC_NONE;
        if self.contains(Self::GEOMETRY) {
            sync |= D3D12_BARRIER_SYNC_VERTEX_SHADING;
        }
        if self.contains(Self::PIXEL) {
            sync |= D3D12_BARRIER_SYNC_PIXEL_SHADING;
        }
        if self.contains(Self::COMPUTE) {
            sync |= D3D12_BARRIER_SYNC_COMPUTE_SHADING;
        }
        sync
    }
}

/// Orders two uses of one resource and moves a texture into the layout the second one needs.
#[derive(Clone, Copy, Debug)]
pub enum Barrier<'a> {
    /// Between two uses of a buffer.
    Buffer {
        /// The buffer.
        buffer: &'a Buffer,
        /// What happened before.
        before: Use,
        /// What happens next.
        after: Use,
    },
    /// Between two uses of a whole texture.
    Texture {
        /// The texture.
        texture: &'a Texture,
        /// What happened before; [`Use::Undefined`] throws the contents away.
        before: Use,
        /// What happens next.
        after: Use,
    },
}

/// Barriers in the form the command list takes them. Holds borrowed resource pointers without counting references.
pub(crate) struct NativeBarriers {
    buffers: Vec<D3D12_BUFFER_BARRIER>,
    textures: Vec<D3D12_TEXTURE_BARRIER>,
}

impl NativeBarriers {
    pub(crate) fn new(barriers: &[Barrier<'_>]) -> Self {
        let mut this = Self { buffers: Vec::new(), textures: Vec::new() };
        for barrier in barriers {
            match *barrier {
                Barrier::Buffer { buffer, before, after } => this.buffers.push(D3D12_BUFFER_BARRIER {
                    SyncBefore: before.sync(),
                    SyncAfter: after.sync(),
                    AccessBefore: before.access(),
                    AccessAfter: after.access(),
                    pResource: borrowed(buffer.raw()),
                    Offset: 0,
                    Size: u64::MAX,
                }),
                Barrier::Texture { texture, before, after } => this.textures.push(D3D12_TEXTURE_BARRIER {
                    SyncBefore: before.sync(),
                    SyncAfter: after.sync(),
                    AccessBefore: before.access(),
                    AccessAfter: after.access(),
                    LayoutBefore: before.layout(),
                    LayoutAfter: after.layout(),
                    pResource: borrowed(texture.raw()),
                    Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE {
                        IndexOrFirstMipLevel: u32::MAX,
                        ..Default::default()
                    },
                    Flags: if before == Use::Undefined {
                        D3D12_TEXTURE_BARRIER_FLAG_DISCARD
                    } else {
                        D3D12_TEXTURE_BARRIER_FLAG_NONE
                    },
                }),
            }
        }
        this
    }

    /// Runs `record` with the barrier groups, unless there are none.
    pub(crate) fn with_groups(&self, record: impl FnOnce(&[D3D12_BARRIER_GROUP])) {
        let mut groups = Vec::with_capacity(2);
        if !self.buffers.is_empty() {
            groups.push(D3D12_BARRIER_GROUP {
                Type: D3D12_BARRIER_TYPE_BUFFER,
                NumBarriers: self.buffers.len() as u32,
                Anonymous: D3D12_BARRIER_GROUP_0 { pBufferBarriers: self.buffers.as_ptr() },
            });
        }
        if !self.textures.is_empty() {
            groups.push(D3D12_BARRIER_GROUP {
                Type: D3D12_BARRIER_TYPE_TEXTURE,
                NumBarriers: self.textures.len() as u32,
                Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: self.textures.as_ptr() },
            });
        }
        if !groups.is_empty() {
            record(&groups);
        }
    }
}

/// A resource pointer for a descriptor struct, without taking a reference: the struct never outlives the borrow it was
/// made from, and `ManuallyDrop` keeps it from releasing one.
pub(crate) fn borrowed(resource: &ID3D12Resource) -> ManuallyDrop<Option<ID3D12Resource>> {
    // SAFETY: `ID3D12Resource` is a transparent COM pointer, so its bits are a valid `Option<ID3D12Resource>`. The copy
    // is never dropped, so the reference count stays right.
    unsafe { std::mem::transmute_copy(resource) }
}
