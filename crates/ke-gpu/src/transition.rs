use windows::Win32::Graphics::Direct3D12::*;

use crate::barrier::borrowed;
use crate::flags::flags;
use crate::{Buffer, QueueKind, Texture};

flags! {
    /// What GPU work does with a resource. Reads go together in any mix; a write goes alone.
    pub struct Uses: u16 {
        /// Read by amplification and mesh shaders.
        const GEOMETRY_READ = 0x0001;
        /// Read by pixel shaders.
        const PIXEL_READ = 0x0002;
        /// Read by compute shaders.
        const COMPUTE_READ = 0x0004;
        /// Depth and stencil that draws are tested against and don't change.
        const DEPTH_READ = 0x0008;
        /// Copied from.
        const COPY_SOURCE = 0x0010;
        /// Arguments of indirect draws and dispatches.
        const INDIRECT_ARGS = 0x0020;
        /// The shading rate image of draws.
        const SHADING_RATE = 0x0040;
        /// Colour drawn into.
        const RENDER_TARGET = 0x0100;
        /// Depth and stencil drawn into.
        const DEPTH_WRITE = 0x0200;
        /// Written by amplification and mesh shaders, in no order.
        const GEOMETRY_WRITE = 0x0400;
        /// Written by pixel shaders, in no order.
        const PIXEL_WRITE = 0x0800;
        /// Written by compute shaders, in no order.
        const COMPUTE_WRITE = 0x1000;
        /// Copied into.
        const COPY_DEST = 0x2000;
    }
}

/// Every use with the work that does it and the access it needs.
const MEANINGS: [(Uses, D3D12_BARRIER_SYNC, D3D12_BARRIER_ACCESS); 13] = [
    (Uses::GEOMETRY_READ, D3D12_BARRIER_SYNC_VERTEX_SHADING, D3D12_BARRIER_ACCESS_SHADER_RESOURCE),
    (Uses::PIXEL_READ, D3D12_BARRIER_SYNC_PIXEL_SHADING, D3D12_BARRIER_ACCESS_SHADER_RESOURCE),
    (Uses::COMPUTE_READ, D3D12_BARRIER_SYNC_COMPUTE_SHADING, D3D12_BARRIER_ACCESS_SHADER_RESOURCE),
    (Uses::DEPTH_READ, D3D12_BARRIER_SYNC_DEPTH_STENCIL, D3D12_BARRIER_ACCESS_DEPTH_STENCIL_READ),
    (Uses::COPY_SOURCE, D3D12_BARRIER_SYNC_COPY, D3D12_BARRIER_ACCESS_COPY_SOURCE),
    (Uses::INDIRECT_ARGS, D3D12_BARRIER_SYNC_EXECUTE_INDIRECT, D3D12_BARRIER_ACCESS_INDIRECT_ARGUMENT),
    (Uses::SHADING_RATE, D3D12_BARRIER_SYNC_PIXEL_SHADING, D3D12_BARRIER_ACCESS_SHADING_RATE_SOURCE),
    (Uses::RENDER_TARGET, D3D12_BARRIER_SYNC_RENDER_TARGET, D3D12_BARRIER_ACCESS_RENDER_TARGET),
    (Uses::DEPTH_WRITE, D3D12_BARRIER_SYNC_DEPTH_STENCIL, D3D12_BARRIER_ACCESS_DEPTH_STENCIL_WRITE),
    (Uses::GEOMETRY_WRITE, D3D12_BARRIER_SYNC_VERTEX_SHADING, D3D12_BARRIER_ACCESS_UNORDERED_ACCESS),
    (Uses::PIXEL_WRITE, D3D12_BARRIER_SYNC_PIXEL_SHADING, D3D12_BARRIER_ACCESS_UNORDERED_ACCESS),
    (Uses::COMPUTE_WRITE, D3D12_BARRIER_SYNC_COMPUTE_SHADING, D3D12_BARRIER_ACCESS_UNORDERED_ACCESS),
    (Uses::COPY_DEST, D3D12_BARRIER_SYNC_COPY, D3D12_BARRIER_ACCESS_COPY_DEST),
];

impl Uses {
    /// Read by any shader.
    pub const SHADER_READ: Self = Self(Self::GEOMETRY_READ.0 | Self::PIXEL_READ.0 | Self::COMPUTE_READ.0);
    /// Written by any shader.
    pub const SHADER_WRITE: Self = Self(Self::GEOMETRY_WRITE.0 | Self::PIXEL_WRITE.0 | Self::COMPUTE_WRITE.0);

    /// Whether the GPU changes the resource.
    pub const fn writes(self) -> bool {
        self.0 >= Self::RENDER_TARGET.0
    }

    fn sync(self) -> D3D12_BARRIER_SYNC {
        let of_these = MEANINGS.iter().filter(|(use_, ..)| self.contains(*use_));
        of_these.fold(D3D12_BARRIER_SYNC_NONE, |all, (_, sync, _)| all | *sync)
    }

    fn access(self) -> D3D12_BARRIER_ACCESS {
        let of_these = MEANINGS.iter().filter(|(use_, ..)| self.contains(*use_)).map(|(.., access)| *access);
        of_these.reduce(|all, access| all | access).unwrap_or(D3D12_BARRIER_ACCESS_NO_ACCESS)
    }
}

/// Which queues use a texture while it keeps one layout. For a single one, the card can leave more of it compressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reach {
    /// The direct queue alone.
    Direct,
    /// The compute queue alone.
    Compute,
    /// Both.
    Both,
}

/// How the texels of a texture lie in memory. Buffers have no layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Layout {
    /// Nobody knows, and the contents are lost.
    #[default]
    Undefined,
    /// Shown on screen, or used by the copy queue. Every queue can read it or copy into it.
    Common,
    /// Colour output.
    RenderTarget,
    /// Depth and stencil output.
    DepthWrite,
    /// Depth and stencil tests alone.
    DepthRead,
    /// Shading rate image alone.
    ShadingRate,
    /// Read by shaders.
    ShaderRead(Reach),
    /// Read and written by shaders.
    ShaderWrite(Reach),
    /// Source of copies.
    CopySource(Reach),
    /// Destination of copies.
    CopyDest(Reach),
    /// Every kind of reading the queue knows. For both queues that is shaders and copies.
    AnyRead(Reach),
    /// Every kind of reading on the direct queue, while shaders of the compute queue read it too.
    DirectReadShared,
}

/// In the headers of the runtime we ship, but not in the bindings.
const DIRECT_QUEUE_GENERIC_READ_COMPUTE_QUEUE_ACCESSIBLE: D3D12_BARRIER_LAYOUT = D3D12_BARRIER_LAYOUT(31);

impl Layout {
    /// The layout in which `uses` work, either one write or a mix of reads.
    pub fn of(uses: Uses, reach: Reach) -> Self {
        let only = |some: Uses| !uses.is_empty() && some.contains(uses);
        if uses.intersects(Uses::RENDER_TARGET) {
            Self::RenderTarget
        } else if uses.intersects(Uses::DEPTH_WRITE) {
            Self::DepthWrite
        } else if uses.intersects(Uses::SHADER_WRITE) {
            Self::ShaderWrite(reach)
        } else if uses.intersects(Uses::COPY_DEST) {
            Self::CopyDest(reach)
        } else if only(Uses::SHADER_READ) {
            Self::ShaderRead(reach)
        } else if only(Uses::COPY_SOURCE) {
            Self::CopySource(reach)
        } else if only(Uses::DEPTH_READ) {
            Self::DepthRead
        } else if only(Uses::SHADING_RATE) {
            Self::ShadingRate
        } else if reach == Reach::Both && uses.intersects(Uses::DEPTH_READ | Uses::SHADING_RATE) {
            Self::DirectReadShared
        } else {
            Self::AnyRead(reach)
        }
    }

    /// Whether a barrier on this queue may move a texture into or out of this layout.
    pub fn can_change_on(self, queue: QueueKind) -> bool {
        match (queue, self) {
            (_, Self::Undefined | Self::Common) => true,
            (QueueKind::Copy, _) => false,
            (
                QueueKind::Direct,
                Self::ShaderRead(reach)
                | Self::ShaderWrite(reach)
                | Self::CopySource(reach)
                | Self::CopyDest(reach)
                | Self::AnyRead(reach),
            ) => reach != Reach::Compute,
            (QueueKind::Direct, _) => true,
            (
                QueueKind::Compute,
                Self::ShaderRead(reach)
                | Self::ShaderWrite(reach)
                | Self::CopySource(reach)
                | Self::CopyDest(reach)
                | Self::AnyRead(reach),
            ) => reach != Reach::Direct,
            (QueueKind::Compute, _) => false,
        }
    }

    fn native(self) -> D3D12_BARRIER_LAYOUT {
        let by_reach = |reach, direct, compute, both| match reach {
            Reach::Direct => direct,
            Reach::Compute => compute,
            Reach::Both => both,
        };
        match self {
            Self::Undefined => D3D12_BARRIER_LAYOUT_UNDEFINED,
            Self::Common => D3D12_BARRIER_LAYOUT_COMMON,
            Self::RenderTarget => D3D12_BARRIER_LAYOUT_RENDER_TARGET,
            Self::DepthWrite => D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_WRITE,
            Self::DepthRead => D3D12_BARRIER_LAYOUT_DEPTH_STENCIL_READ,
            Self::ShadingRate => D3D12_BARRIER_LAYOUT_SHADING_RATE_SOURCE,
            Self::ShaderRead(reach) => by_reach(
                reach,
                D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_SHADER_RESOURCE,
                D3D12_BARRIER_LAYOUT_COMPUTE_QUEUE_SHADER_RESOURCE,
                D3D12_BARRIER_LAYOUT_SHADER_RESOURCE,
            ),
            Self::ShaderWrite(reach) => by_reach(
                reach,
                D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_UNORDERED_ACCESS,
                D3D12_BARRIER_LAYOUT_COMPUTE_QUEUE_UNORDERED_ACCESS,
                D3D12_BARRIER_LAYOUT_UNORDERED_ACCESS,
            ),
            Self::CopySource(reach) => by_reach(
                reach,
                D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_COPY_SOURCE,
                D3D12_BARRIER_LAYOUT_COMPUTE_QUEUE_COPY_SOURCE,
                D3D12_BARRIER_LAYOUT_COPY_SOURCE,
            ),
            Self::CopyDest(reach) => by_reach(
                reach,
                D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_COPY_DEST,
                D3D12_BARRIER_LAYOUT_COMPUTE_QUEUE_COPY_DEST,
                D3D12_BARRIER_LAYOUT_COPY_DEST,
            ),
            Self::AnyRead(reach) => by_reach(
                reach,
                D3D12_BARRIER_LAYOUT_DIRECT_QUEUE_GENERIC_READ,
                D3D12_BARRIER_LAYOUT_COMPUTE_QUEUE_GENERIC_READ,
                D3D12_BARRIER_LAYOUT_GENERIC_READ,
            ),
            Self::DirectReadShared => DIRECT_QUEUE_GENERIC_READ_COMPUTE_QUEUE_ACCESSIBLE,
        }
    }
}

/// A buffer or a texture.
#[derive(Clone, Copy, Debug)]
pub enum Resource<'a> {
    /// A buffer.
    Buffer(&'a Buffer),
    /// A texture, with all its mip levels and layers.
    Texture(&'a Texture),
}

/// A barrier with everything spelled out. The render graph works these out; other code uses
/// [`Barrier`](crate::Barrier).
///
/// What was done by an earlier submission is finished and visible, so `wait` and `flush` only name work of the same one,
/// and the same goes for `hold` and `reveal`.
#[derive(Clone, Copy, Debug)]
pub struct Transition<'a> {
    /// What changes.
    pub resource: Resource<'a>,
    /// Earlier work that has to finish first.
    pub wait: Uses,
    /// Uses of the resource by that work. [`Uses::NONE`] when its contents are dropped, or when it was another resource
    /// in the same memory.
    pub flush: Uses,
    /// Later work that has to wait.
    pub hold: Uses,
    /// Uses the resource is ready for afterwards. [`Uses::NONE`] when it gives up its memory.
    pub reveal: Uses,
    /// The layout until now. [`Layout::Undefined`] drops the contents. Buffers have none.
    pub from: Layout,
    /// The layout from now on.
    pub to: Layout,
}

/// Transitions in the form the command list takes them, in the order they were given.
#[derive(Debug, Default)]
pub(crate) struct NativeTransitions {
    buffers: Vec<D3D12_BUFFER_BARRIER>,
    textures: Vec<D3D12_TEXTURE_BARRIER>,
}

/// Neighbours of the same type go into one group. More changes of type than this go into another call.
const GROUPS: usize = 8;

impl NativeTransitions {
    /// Records `transitions` in their order: work that a later one depends on is not overtaken.
    pub(crate) fn record<'a>(
        &mut self,
        list: &ID3D12GraphicsCommandList7,
        transitions: impl IntoIterator<Item = Transition<'a>>,
    ) {
        // Whether each group holds textures, and how many.
        let mut groups = [(false, 0_u32); GROUPS];
        let mut used = 0;
        self.buffers.clear();
        self.textures.clear();
        for transition in transitions {
            let is_texture = matches!(transition.resource, Resource::Texture(_));
            if used == 0 || groups[used - 1].0 != is_texture {
                if used == GROUPS {
                    self.flush(list, &groups);
                    used = 0;
                }
                groups[used] = (is_texture, 0);
                used += 1;
            }
            groups[used - 1].1 += 1;
            self.push(&transition);
        }
        self.flush(list, &groups[..used]);
    }

    fn push(&mut self, transition: &Transition<'_>) {
        let Transition { resource, wait, flush, hold, reveal, from, to } = *transition;
        match resource {
            Resource::Buffer(buffer) => self.buffers.push(D3D12_BUFFER_BARRIER {
                SyncBefore: wait.sync(),
                SyncAfter: hold.sync(),
                AccessBefore: flush.access(),
                AccessAfter: reveal.access(),
                pResource: borrowed(buffer.raw()),
                Offset: 0,
                Size: u64::MAX,
            }),
            Resource::Texture(texture) => self.textures.push(D3D12_TEXTURE_BARRIER {
                SyncBefore: wait.sync(),
                SyncAfter: hold.sync(),
                AccessBefore: flush.access(),
                AccessAfter: reveal.access(),
                LayoutBefore: from.native(),
                LayoutAfter: to.native(),
                pResource: borrowed(texture.raw()),
                Subresources: D3D12_BARRIER_SUBRESOURCE_RANGE { IndexOrFirstMipLevel: u32::MAX, ..Default::default() },
                Flags: if from == Layout::Undefined && to != Layout::Undefined {
                    D3D12_TEXTURE_BARRIER_FLAG_DISCARD
                } else {
                    D3D12_TEXTURE_BARRIER_FLAG_NONE
                },
            }),
        }
    }

    fn flush(&mut self, list: &ID3D12GraphicsCommandList7, groups: &[(bool, u32)]) {
        if groups.is_empty() {
            return;
        }
        let mut native = [D3D12_BARRIER_GROUP::default(); GROUPS];
        let (mut buffers, mut textures) = (self.buffers.as_slice(), self.textures.as_slice());
        for (group, &(is_texture, count)) in native.iter_mut().zip(groups) {
            *group = if is_texture {
                let these;
                (these, textures) = textures.split_at(count as usize);
                D3D12_BARRIER_GROUP {
                    Type: D3D12_BARRIER_TYPE_TEXTURE,
                    NumBarriers: count,
                    Anonymous: D3D12_BARRIER_GROUP_0 { pTextureBarriers: these.as_ptr() },
                }
            } else {
                let these;
                (these, buffers) = buffers.split_at(count as usize);
                D3D12_BARRIER_GROUP {
                    Type: D3D12_BARRIER_TYPE_BUFFER,
                    NumBarriers: count,
                    Anonymous: D3D12_BARRIER_GROUP_0 { pBufferBarriers: these.as_ptr() },
                }
            };
        }
        // SAFETY: every group points at as many barriers as it says, in vectors that stay as they are until the call
        // returns. The barriers name resources that the caller of `record` borrows.
        unsafe { list.Barrier(&native[..groups.len()]) };
        self.buffers.clear();
        self.textures.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mix_of_reads_gets_a_layout_that_allows_all_of_them() {
        let both_ways = Uses::DEPTH_READ | Uses::PIXEL_READ;
        assert_eq!(Layout::of(Uses::PIXEL_READ | Uses::COMPUTE_READ, Reach::Direct), Layout::ShaderRead(Reach::Direct));
        assert_eq!(Layout::of(Uses::PIXEL_READ | Uses::COPY_SOURCE, Reach::Both), Layout::AnyRead(Reach::Both));
        assert_eq!(Layout::of(both_ways, Reach::Direct), Layout::AnyRead(Reach::Direct));
        assert_eq!(Layout::of(both_ways | Uses::COMPUTE_READ, Reach::Both), Layout::DirectReadShared);
        assert_eq!(Layout::of(Uses::DEPTH_READ, Reach::Both), Layout::DepthRead);
    }

    #[test]
    fn a_queue_only_changes_layouts_it_knows() {
        assert!(!Layout::RenderTarget.can_change_on(QueueKind::Compute));
        assert!(!Layout::DirectReadShared.can_change_on(QueueKind::Compute));
        assert!(!Layout::ShaderRead(Reach::Direct).can_change_on(QueueKind::Compute));
        assert!(!Layout::ShaderRead(Reach::Compute).can_change_on(QueueKind::Direct));
        assert!(Layout::ShaderWrite(Reach::Both).can_change_on(QueueKind::Compute));
        assert!(Layout::Undefined.can_change_on(QueueKind::Compute));
    }

    #[test]
    fn nothing_before_a_barrier_means_no_sync_and_no_access() {
        assert_eq!((Uses::NONE.sync(), Uses::NONE.access()), (D3D12_BARRIER_SYNC_NONE, D3D12_BARRIER_ACCESS_NO_ACCESS));
        let reads = Uses::PIXEL_READ | Uses::COPY_SOURCE;
        assert_eq!(reads.sync(), D3D12_BARRIER_SYNC_PIXEL_SHADING | D3D12_BARRIER_SYNC_COPY);
        assert_eq!(reads.access(), D3D12_BARRIER_ACCESS_SHADER_RESOURCE | D3D12_BARRIER_ACCESS_COPY_SOURCE);
    }
}
