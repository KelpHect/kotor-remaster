use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::ops::Range;
use std::sync::Mutex;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;

use crate::barrier::{NativeBarriers, borrowed};
use crate::device::set_name;
use crate::error::Context;
use crate::pipeline::PipelineKind;
use crate::queue::QueueKind;
use crate::transition::NativeTransitions;
use crate::{Barrier, Buffer, Device, Pipeline, Result, Texture, Timestamps, Transition, UploadSlice};

/// Root signature slots, in the order of `hlsl/root.hlsli`.
const ROOT_PUSH: u32 = 0;
const ROOT_FRAME: u32 = 1;
const ROOT_PASS: u32 = 2;

/// Bytes of push constants a draw or dispatch can carry.
pub const PUSH_BYTES: usize = 64;

/// Command allocators and lists that wait to be used again.
#[derive(Default)]
pub(crate) struct ListPool {
    allocators: [Mutex<VecDeque<(ID3D12CommandAllocator, u64)>>; 3],
    lists: [Mutex<Vec<ID3D12GraphicsCommandList7>>; 3],
    ready: [Mutex<Vec<ID3D12CommandAllocator>>; 3],
}

impl ListPool {
    /// Takes back submitted lists; their allocators rest until the queue has passed `value`.
    pub(crate) fn recycle(&self, kind: QueueKind, value: u64, recorded: Vec<RecordedList>) {
        let mut allocators = self.allocators[kind as usize].lock().expect("list pool lock is never poisoned");
        let mut lists = self.lists[kind as usize].lock().expect("list pool lock is never poisoned");
        for list in recorded {
            allocators.push_back((list.allocator, value));
            lists.push(list.raw);
        }
    }

    /// Makes allocators whose work is finished available again.
    pub(crate) fn collect(&self, completed: &[u64; 3]) {
        for (kind, done) in completed.iter().enumerate() {
            let mut resting = self.allocators[kind].lock().expect("list pool lock is never poisoned");
            let mut ready = self.ready[kind].lock().expect("list pool lock is never poisoned");
            while resting.front().is_some_and(|(_, value)| value <= done) {
                ready.extend(resting.pop_front().map(|(allocator, _)| allocator));
            }
        }
    }
}

/// What happens to an attachment's contents when drawing starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LoadOp<T> {
    /// Keep them.
    Keep,
    /// Overwrite them.
    Clear(T),
}

/// A colour texture to draw into.
#[derive(Clone, Copy, Debug)]
pub struct Attachment<'a> {
    /// The texture, in [`Use::RenderTarget`](crate::Use::RenderTarget).
    pub texture: &'a Texture,
    /// What happens to its contents first.
    pub load: LoadOp<[f32; 4]>,
}

/// A depth texture to test against and maybe write.
#[derive(Clone, Copy, Debug)]
pub struct DepthAttachment<'a> {
    /// The texture, in [`Use::DepthWrite`](crate::Use::DepthWrite), or `DepthRead` when `writes` is off.
    pub texture: &'a Texture,
    /// What happens to its depth and stencil first.
    pub load: LoadOp<(f32, u8)>,
    /// Whether drawing changes it.
    pub writes: bool,
}

/// Commands being recorded. Recording takes place on one thread at a time; different lists record in parallel.
#[derive(Debug)]
pub struct CommandList {
    device: Device,
    raw: ID3D12GraphicsCommandList7,
    allocator: ID3D12CommandAllocator,
    kind: QueueKind,
    /// Kept between calls for its memory.
    transitions: NativeTransitions,
}

/// Commands ready for [`Queue::submit`](crate::Queue::submit).
#[derive(Debug)]
pub struct RecordedList {
    pub(crate) raw: ID3D12GraphicsCommandList7,
    pub(crate) allocator: ID3D12CommandAllocator,
    pub(crate) kind: QueueKind,
}

impl CommandList {
    pub(crate) fn begin(device: &Device, kind: QueueKind) -> Result<Self> {
        let shared = &device.0;
        let pool = &shared.lists;
        let ready = pool.ready[kind as usize].lock().expect("list pool lock is never poisoned").pop();
        let allocator = match ready {
            // SAFETY: `ListPool::collect` only hands out allocators whose work the GPU has finished.
            Some(allocator) => unsafe { allocator.Reset() }.during("ID3D12CommandAllocator::Reset").map(|()| allocator),
            // SAFETY: plain creation call.
            None => unsafe { shared.raw.CreateCommandAllocator(kind.native()) }
                .during("ID3D12Device::CreateCommandAllocator"),
        }?;
        let idle = pool.lists[kind as usize].lock().expect("list pool lock is never poisoned").pop();
        let raw: ID3D12GraphicsCommandList7 = match idle {
            Some(list) => list,
            None => {
                // SAFETY: plain creation call; the list starts closed.
                let list: ID3D12GraphicsCommandList7 =
                    unsafe { shared.raw.CreateCommandList1(0, kind.native(), D3D12_COMMAND_LIST_FLAG_NONE) }
                        .during("ID3D12Device4::CreateCommandList1")?;
                set_name(&list, kind.name());
                list
            }
        };
        // SAFETY: the list is closed, and the allocator is not in use by another list.
        unsafe { raw.Reset(&allocator, None) }.during("ID3D12GraphicsCommandList::Reset")?;
        let list = Self { device: device.clone(), raw, allocator, kind, transitions: NativeTransitions::default() };
        list.bind_shared();
        Ok(list)
    }

    /// Selects the heaps and the root signature that all shaders share.
    pub(crate) fn bind_shared(&self) {
        if self.kind == QueueKind::Copy {
            return;
        }
        let shared = &self.device.0;
        // SAFETY: the heaps and the root signature live as long as the device, which this list keeps alive.
        unsafe {
            self.raw.SetDescriptorHeaps(&shared.descriptors.visible());
            self.raw.SetComputeRootSignature(&shared.root_signature);
            if self.kind == QueueKind::Direct {
                self.raw.SetGraphicsRootSignature(&shared.root_signature);
                self.raw.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            }
        }
    }

    pub(crate) fn raw(&self) -> &ID3D12GraphicsCommandList7 {
        &self.raw
    }

    /// Ends recording.
    ///
    /// # Errors
    ///
    /// Fails when a recorded command was invalid.
    pub fn finish(self) -> Result<RecordedList> {
        // SAFETY: the list is recording.
        unsafe { self.raw.Close() }.during("ID3D12GraphicsCommandList::Close")?;
        Ok(RecordedList { raw: self.raw, allocator: self.allocator, kind: self.kind })
    }

    /// Orders uses of resources.
    pub fn barriers(&mut self, barriers: &[Barrier<'_>]) {
        // SAFETY: the groups point into `NativeBarriers`, which lives until the call returns, and the resources are
        // borrowed from the caller.
        NativeBarriers::new(barriers).with_groups(|groups| unsafe { self.raw.Barrier(groups) });
    }

    /// Orders uses of resources by barriers that are spelled out, and takes effect in the order given.
    pub fn transitions<'a>(&mut self, transitions: impl IntoIterator<Item = Transition<'a>>) {
        self.transitions.record(&self.raw, transitions);
    }

    /// Notes when the GPU gets here as moment number `moment`.
    pub fn timestamp(&mut self, stamps: &Timestamps, moment: u32) {
        // SAFETY: the heap lives until the GPU is done with this list; the runtime checks the number.
        unsafe { self.raw.EndQuery(stamps.raw(), D3D12_QUERY_TYPE_TIMESTAMP, moment) };
    }

    /// Hands noted moments to the CPU, for [`Timestamps::read`].
    pub fn collect_timestamps(&mut self, stamps: &Timestamps, moments: Range<u32>) {
        if moments.is_empty() {
            return;
        }
        let (start, count) = (moments.start, moments.len() as u32);
        let to = stamps.results().raw();
        // SAFETY: as above, and the results have 8 bytes for every moment of the heap.
        unsafe {
            self.raw.ResolveQueryData(stamps.raw(), D3D12_QUERY_TYPE_TIMESTAMP, start, count, to, u64::from(start) * 8);
        }
    }

    /// Starts a named part, for capture tools and the record of a crash. Parts can lie inside each other.
    pub fn begin_event(&mut self, name: &str) {
        /// Says that the data is text of single bytes with a zero at the end.
        const TEXT: u32 = 1;
        const LONGEST: usize = 63;
        let mut text = [0_u8; LONGEST + 1];
        let length = name.len().min(LONGEST);
        text[..length].copy_from_slice(&name.as_bytes()[..length]);
        // SAFETY: the pointer covers as many bytes as it says, and the call copies them.
        unsafe { self.raw.BeginEvent(TEXT, Some(text.as_ptr().cast()), length as u32 + 1) };
    }

    /// Ends the part that was started last.
    pub fn end_event(&mut self) {
        // SAFETY: no arguments.
        unsafe { self.raw.EndEvent() };
    }

    /// Copies bytes between buffers.
    pub fn copy_buffer(&mut self, from: &Buffer, from_offset: u64, to: &Buffer, to_offset: u64, size: u64) {
        // SAFETY: both resources are live buffers; the runtime checks the ranges.
        unsafe { self.raw.CopyBufferRegion(to.raw(), to_offset, from.raw(), from_offset, size) };
    }

    /// Fills one mip level of one layer from rows that lie `row_pitch` bytes apart in a buffer.
    ///
    /// `row_pitch` must be a multiple of 256 and `offset` a multiple of 512.
    pub fn copy_to_texture(&mut self, from: &Buffer, offset: u64, row_pitch: u32, to: &Texture, mip: u16, layer: u16) {
        let source = footprint(from, offset, row_pitch, to, mip);
        let target = subresource(to, mip, layer);
        // SAFETY: both locations borrow live resources until the call returns.
        unsafe { self.raw.CopyTextureRegion(&target, 0, 0, 0, &source, None) };
    }

    /// Writes one mip level of one layer into a buffer, as rows `row_pitch` bytes apart (a multiple of 256).
    pub fn copy_from_texture(
        &mut self,
        from: &Texture,
        mip: u16,
        layer: u16,
        to: &Buffer,
        offset: u64,
        row_pitch: u32,
    ) {
        let source = subresource(from, mip, layer);
        let target = footprint(to, offset, row_pitch, from, mip);
        // SAFETY: as in `copy_to_texture`.
        unsafe { self.raw.CopyTextureRegion(&target, 0, 0, 0, &source, None) };
    }

    /// Copies a whole texture into another one of the same format and shape.
    pub fn copy_texture(&mut self, from: &Texture, to: &Texture) {
        // SAFETY: both resources are live textures; the runtime checks that they match.
        unsafe { self.raw.CopyResource(to.raw(), from.raw()) };
    }

    /// Selects the shaders and fixed state of the draws or dispatches that follow.
    pub fn set_pipeline(&mut self, pipeline: &Pipeline) {
        // SAFETY: the pipeline is kept alive by the device's trash until the GPU has passed this list.
        unsafe { self.raw.SetPipelineState(&pipeline.state().raw) };
    }

    /// Sets the constants of `kind`'s next draws or dispatches, at most [`PUSH_BYTES`].
    ///
    /// # Panics
    ///
    /// Panics when `bytes` is longer than [`PUSH_BYTES`] or not a multiple of 4.
    pub fn push_constants(&mut self, kind: PipelineKind, bytes: &[u8]) {
        assert!(bytes.len() <= PUSH_BYTES && bytes.len().is_multiple_of(4), "{} bytes of push constants", bytes.len());
        let count = (bytes.len() / 4) as u32;
        // SAFETY: the pointer covers `count` 32-bit values, and the slot holds at least that many.
        unsafe {
            match kind {
                PipelineKind::Graphics => {
                    self.raw.SetGraphicsRoot32BitConstants(ROOT_PUSH, count, bytes.as_ptr().cast(), 0);
                }
                PipelineKind::Compute => {
                    self.raw.SetComputeRoot32BitConstants(ROOT_PUSH, count, bytes.as_ptr().cast(), 0);
                }
            }
        }
    }

    /// Binds the constants every pass of a frame shares.
    pub fn set_frame_constants(&mut self, constants: &UploadSlice) {
        self.set_constants(ROOT_FRAME, constants.address());
    }

    /// Binds the constants of the current pass.
    pub fn set_pass_constants(&mut self, constants: &UploadSlice) {
        self.set_constants(ROOT_PASS, constants.address());
    }

    fn set_constants(&mut self, slot: u32, address: u64) {
        // SAFETY: the address lies in an upload buffer that outlives the frame.
        unsafe {
            self.raw.SetComputeRootConstantBufferView(slot, address);
            if self.kind == QueueKind::Direct {
                self.raw.SetGraphicsRootConstantBufferView(slot, address);
            }
        }
    }

    /// Runs a compute shader over a grid of thread groups.
    pub fn dispatch(&mut self, groups: [u32; 3]) {
        // SAFETY: plain values.
        unsafe { self.raw.Dispatch(groups[0], groups[1], groups[2]) };
    }

    /// Runs amplification or mesh shader groups.
    pub fn dispatch_mesh(&mut self, groups: [u32; 3]) {
        // SAFETY: plain values.
        unsafe { self.raw.DispatchMesh(groups[0], groups[1], groups[2]) };
    }

    /// Starts drawing into the given textures. The viewport and scissor cover all of them.
    ///
    /// # Panics
    ///
    /// Panics with more than 8 colour attachments.
    pub fn begin_drawing(&mut self, colors: &[Attachment<'_>], depth: Option<DepthAttachment<'_>>) {
        assert!(colors.len() <= 8, "{} colour attachments", colors.len());
        let targets: Vec<_> = colors.iter().map(|c| c.texture.target_handle()).collect();
        let depth_handle = depth.map(|d| d.texture.depth_handle(d.writes));
        let size = colors
            .first()
            .map(|c| c.texture)
            .or(depth.map(|d| d.texture))
            .map_or((0, 0), |texture| (texture.width(), texture.height()));
        // SAFETY: the handles point at live views; the pointers cover `targets` and `depth_handle` for the calls.
        unsafe {
            self.raw.OMSetRenderTargets(
                targets.len() as u32,
                (!targets.is_empty()).then_some(targets.as_ptr()),
                false,
                depth_handle.as_ref().map(std::ptr::from_ref),
            );
            for (color, handle) in colors.iter().zip(&targets) {
                if let LoadOp::Clear(value) = color.load {
                    self.raw.ClearRenderTargetView(*handle, &value, None);
                }
            }
            if let (Some(DepthAttachment { load: LoadOp::Clear((depth, stencil)), texture, .. }), Some(handle)) =
                (depth, depth_handle)
            {
                let mut flags = D3D12_CLEAR_FLAG_DEPTH;
                if texture.format() == crate::Format::D32FloatS8 {
                    flags |= D3D12_CLEAR_FLAG_STENCIL;
                }
                self.raw.ClearDepthStencilView(handle, flags, depth, stencil, None);
            }
        }
        self.set_viewport([0, 0], [size.0, size.1]);
    }

    /// Limits drawing to a rectangle, given by its top left corner and size in pixels.
    pub fn set_viewport(&mut self, origin: [u32; 2], size: [u32; 2]) {
        let viewport = D3D12_VIEWPORT {
            TopLeftX: origin[0] as f32,
            TopLeftY: origin[1] as f32,
            Width: size[0] as f32,
            Height: size[1] as f32,
            MinDepth: 0.0,
            MaxDepth: 1.0,
        };
        let scissor = RECT {
            left: origin[0] as i32,
            top: origin[1] as i32,
            right: (origin[0] + size[0]) as i32,
            bottom: (origin[1] + size[1]) as i32,
        };
        // SAFETY: both slices live for the calls.
        unsafe {
            self.raw.RSSetViewports(&[viewport]);
            self.raw.RSSetScissorRects(&[scissor]);
        }
    }

    /// The device this list records for.
    pub fn device(&self) -> &Device {
        &self.device
    }
}

fn subresource(texture: &Texture, mip: u16, layer: u16) -> D3D12_TEXTURE_COPY_LOCATION {
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: borrowed(texture.raw()),
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            SubresourceIndex: u32::from(mip) + u32::from(layer) * u32::from(texture.mips()),
        },
    }
}

fn footprint(buffer: &Buffer, offset: u64, row_pitch: u32, texture: &Texture, mip: u16) -> D3D12_TEXTURE_COPY_LOCATION {
    let block = texture.format().block_size();
    let format: DXGI_FORMAT = texture.format().copied_dxgi();
    D3D12_TEXTURE_COPY_LOCATION {
        pResource: ManuallyDrop::new(ManuallyDrop::into_inner(borrowed(buffer.raw()))),
        Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
            PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: offset,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: format,
                    Width: (texture.width() >> mip).max(1).next_multiple_of(block),
                    Height: (texture.height() >> mip).max(1).next_multiple_of(block),
                    Depth: 1,
                    RowPitch: row_pitch,
                },
            },
        },
    }
}
