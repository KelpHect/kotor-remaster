use std::ptr::NonNull;
use std::sync::Arc;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::core::Interface;

use crate::device::Dropped;
use crate::error::Context;
use crate::flags::flags;
use crate::memory::{Allocation, Placement};
use crate::{Device, Format, GpuError, Result, ViewIndex};

/// Where a buffer's memory lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryKind {
    /// Video memory, filled by copies.
    Gpu,
    /// Main memory the CPU writes and the GPU reads.
    Upload,
    /// Main memory the GPU writes and the CPU reads.
    Readback,
    /// Video memory the CPU writes directly. Only when [`Caps::gpu_upload_heap`](crate::Caps::gpu_upload_heap) is set.
    GpuUpload,
}

impl MemoryKind {
    pub(crate) fn heap_properties(self) -> D3D12_HEAP_PROPERTIES {
        D3D12_HEAP_PROPERTIES {
            Type: match self {
                Self::Gpu => D3D12_HEAP_TYPE_DEFAULT,
                Self::Upload => D3D12_HEAP_TYPE_UPLOAD,
                Self::Readback => D3D12_HEAP_TYPE_READBACK,
                Self::GpuUpload => D3D12_HEAP_TYPE_GPU_UPLOAD,
            },
            ..Default::default()
        }
    }

    pub(crate) fn heap_flags(self) -> D3D12_HEAP_FLAGS {
        match self {
            Self::Gpu => D3D12_HEAP_FLAG_CREATE_NOT_ZEROED | D3D12_HEAP_FLAG_ALLOW_SHADER_ATOMICS,
            Self::Upload | Self::Readback | Self::GpuUpload => D3D12_HEAP_FLAG_CREATE_NOT_ZEROED,
        }
    }

    fn is_mapped(self) -> bool {
        self != Self::Gpu
    }
}

/// A buffer to create.
#[derive(Clone, Debug)]
pub struct BufferDesc<'a> {
    /// Name shown by the debug layer and capture tools.
    pub name: &'a str,
    /// Size in bytes, rounded up to a multiple of 4.
    pub size: u64,
    /// Where its memory lies.
    pub memory: MemoryKind,
    /// Shaders may write it.
    pub shader_writes: bool,
}

flags! {
    /// What a texture may be used for.
    pub struct TextureUsage: u8 {
        /// Shaders sample or load it.
        const SAMPLED = 1;
        /// Shaders write it.
        const STORAGE = 2;
        /// Colour output.
        const RENDER_TARGET = 4;
        /// Depth and stencil output.
        const DEPTH = 8;
    }
}

/// A texture to create.
#[derive(Clone, Debug)]
pub struct TextureDesc<'a> {
    /// Name shown by the debug layer and capture tools.
    pub name: &'a str,
    /// Texel format.
    pub format: Format,
    /// Width in texels.
    pub width: u32,
    /// Height in texels.
    pub height: u32,
    /// Array slices; 6 for a cube.
    pub layers: u16,
    /// Mip levels.
    pub mips: u16,
    /// Read as a cube map. Needs a multiple of 6 layers.
    pub cube: bool,
    /// What it is used for.
    pub usage: TextureUsage,
}

impl Default for TextureDesc<'_> {
    fn default() -> Self {
        Self {
            name: "texture",
            format: Format::Rgba8Unorm,
            width: 1,
            height: 1,
            layers: 1,
            mips: 1,
            cube: false,
            usage: TextureUsage::SAMPLED,
        }
    }
}

/// A linear piece of GPU memory. Clones share it; the last one frees it once the GPU is done with it.
#[derive(Clone, Debug)]
pub struct Buffer(Arc<BufferInner>);

#[derive(Debug)]
struct BufferInner {
    raw: ID3D12Resource,
    device: Device,
    allocation: Option<Allocation>,
    size: u64,
    address: u64,
    mapped: Option<Mapping>,
    read: ViewIndex,
    write: Option<ViewIndex>,
}

/// Start of a persistently mapped buffer.
#[derive(Clone, Copy, Debug)]
struct Mapping(NonNull<u8>);

// SAFETY: the pointer is an address of memory that stays mapped as long as the buffer lives. All access goes through
// `Buffer::write_at` and `Buffer::read_at`, whose documented contract covers overlapping access.
unsafe impl Send for Mapping {}
// SAFETY: as above.
unsafe impl Sync for Mapping {}

/// An image in GPU memory. Clones share it; the last one frees it once the GPU is done with it.
#[derive(Clone, Debug)]
pub struct Texture(Arc<TextureInner>);

#[derive(Debug)]
struct TextureInner {
    raw: ID3D12Resource,
    device: Device,
    allocation: Option<Allocation>,
    format: Format,
    width: u32,
    height: u32,
    layers: u16,
    mips: u16,
    sampled: Option<ViewIndex>,
    storage: Vec<ViewIndex>,
    target: Option<u32>,
    depth: Option<u32>,
    depth_read_only: Option<u32>,
}

impl Device {
    /// Creates a buffer. Its contents are undefined until written.
    ///
    /// # Errors
    ///
    /// Fails when memory or descriptors run out, or the device was removed.
    pub fn create_buffer(&self, desc: &BufferDesc<'_>) -> Result<Buffer> {
        let size = desc.size.max(4).next_multiple_of(4);
        let native = D3D12_RESOURCE_DESC1 {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_UNKNOWN,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: if desc.shader_writes {
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
            } else {
                D3D12_RESOURCE_FLAG_NONE
            },
            ..Default::default()
        };
        let (raw, allocation) = self.create_resource(desc.name, desc.memory, &native, None)?;
        let mapped = desc.memory.is_mapped().then(|| map(&raw)).transpose()?;
        let raw_view = |handle| {
            let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R32_TYPELESS,
                ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_SRV {
                        NumElements: (size / 4) as u32,
                        Flags: D3D12_BUFFER_SRV_FLAG_RAW,
                        ..Default::default()
                    },
                },
            };
            // SAFETY: the description matches the buffer, and the handle points into the view heap.
            unsafe { self.0.raw.CreateShaderResourceView(&raw, Some(&view), handle) };
        };
        let read = self.0.descriptors.view(raw_view)?;
        let write = desc
            .shader_writes
            .then(|| {
                self.0.descriptors.view(|handle| {
                    let view = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                        Format: DXGI_FORMAT_R32_TYPELESS,
                        ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                        Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                            Buffer: D3D12_BUFFER_UAV {
                                NumElements: (size / 4) as u32,
                                Flags: D3D12_BUFFER_UAV_FLAG_RAW,
                                ..Default::default()
                            },
                        },
                    };
                    // SAFETY: as above.
                    unsafe { self.0.raw.CreateUnorderedAccessView(&raw, None, Some(&view), handle) };
                })
            })
            .transpose()?;
        // SAFETY: a query without arguments.
        let address = unsafe { raw.GetGPUVirtualAddress() };
        Ok(Buffer(Arc::new(BufferInner { raw, device: self.clone(), allocation, size, address, mapped, read, write })))
    }

    /// Creates a texture. Its contents are undefined and its first [`Use`](crate::Use) is `Undefined`.
    ///
    /// # Errors
    ///
    /// Fails when memory or descriptors run out, or the device was removed.
    pub fn create_texture(&self, desc: &TextureDesc<'_>) -> Result<Texture> {
        let mut flags = D3D12_RESOURCE_FLAG_NONE;
        if desc.usage.contains(TextureUsage::STORAGE) {
            flags |= D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS;
        }
        if desc.usage.contains(TextureUsage::RENDER_TARGET) {
            flags |= D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET;
        }
        if desc.usage.contains(TextureUsage::DEPTH) {
            flags |= D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL;
        }
        let native = D3D12_RESOURCE_DESC1 {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(desc.width),
            Height: desc.height,
            DepthOrArraySize: desc.layers,
            MipLevels: desc.mips,
            Format: desc.format.resource_dxgi(),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: flags,
            ..Default::default()
        };
        // Clears run fastest with the value a target was made for: black, or the far plane of reversed depth.
        let clear =
            desc.usage.intersects(TextureUsage::RENDER_TARGET | TextureUsage::DEPTH).then(|| D3D12_CLEAR_VALUE {
                Format: desc.format.dxgi(),
                Anonymous: if desc.format.is_depth() {
                    D3D12_CLEAR_VALUE_0 { DepthStencil: D3D12_DEPTH_STENCIL_VALUE { Depth: 0.0, Stencil: 0 } }
                } else {
                    D3D12_CLEAR_VALUE_0 { Color: [0.0; 4] }
                },
            });
        let (raw, allocation) = self.create_resource(desc.name, MemoryKind::Gpu, &native, clear.as_ref())?;
        let sampled = desc.usage.contains(TextureUsage::SAMPLED).then(|| self.sampled_view(&raw, desc)).transpose()?;
        let storage = if desc.usage.contains(TextureUsage::STORAGE) {
            (0..desc.mips).map(|mip| self.storage_view(&raw, desc, mip)).collect::<Result<Vec<_>>>()?
        } else {
            Vec::new()
        };
        let target = desc.usage.contains(TextureUsage::RENDER_TARGET).then(|| {
            // SAFETY: a null description means the whole resource in its own format; the handle is a render target slot.
            self.0.descriptors.target(|handle| unsafe { self.0.raw.CreateRenderTargetView(&raw, None, handle) })
        });
        let depth_view = |flags| {
            self.0.descriptors.depth(|handle| {
                let view = D3D12_DEPTH_STENCIL_VIEW_DESC {
                    Format: desc.format.dxgi(),
                    ViewDimension: D3D12_DSV_DIMENSION_TEXTURE2D,
                    Flags: flags,
                    ..Default::default()
                };
                // SAFETY: the description matches the depth texture; the handle is a depth slot.
                unsafe { self.0.raw.CreateDepthStencilView(&raw, Some(&view), handle) };
            })
        };
        let is_depth = desc.usage.contains(TextureUsage::DEPTH);
        let depth = is_depth.then(|| depth_view(D3D12_DSV_FLAG_NONE)).transpose()?;
        let depth_read_only = is_depth.then(|| depth_view(D3D12_DSV_FLAG_READ_ONLY_DEPTH)).transpose()?;
        Ok(Texture(Arc::new(TextureInner {
            raw,
            device: self.clone(),
            allocation,
            format: desc.format,
            width: desc.width,
            height: desc.height,
            layers: desc.layers,
            mips: desc.mips,
            sampled,
            storage,
            target: target.transpose()?,
            depth,
            depth_read_only,
        })))
    }

    fn create_resource(
        &self,
        name: &str,
        kind: MemoryKind,
        desc: &D3D12_RESOURCE_DESC1,
        clear: Option<&D3D12_CLEAR_VALUE>,
    ) -> Result<(ID3D12Resource, Option<Allocation>)> {
        let device = &self.0.raw;
        // SAFETY: one valid description and no other pointers.
        let info = unsafe { device.GetResourceAllocationInfo2(0, 1, desc, None) };
        if info.SizeInBytes == u64::MAX {
            return Err(GpuError::Unsupported("a resource of that size and format"));
        }
        let placement = self.0.memory.lock().expect("memory lock is never poisoned").place(
            device,
            kind,
            info.SizeInBytes,
            info.Alignment,
        )?;
        let clear = clear.map(std::ptr::from_ref);
        let is_buffer = desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER;
        let layout = if is_buffer { D3D12_BARRIER_LAYOUT_UNDEFINED } else { D3D12_BARRIER_LAYOUT_COMMON };
        let mut raw: Option<ID3D12Resource> = None;
        let allocation = match placement {
            Placement::Pooled { heap, offset, allocation } => {
                // SAFETY: the range was just reserved in this heap, so nothing else lies there.
                let made = unsafe { device.CreatePlacedResource2(&heap, offset, desc, layout, clear, None, &mut raw) }
                    .during("ID3D12Device10::CreatePlacedResource2");
                if let Err(error) = made {
                    self.0.memory.lock().expect("memory lock is never poisoned").release(allocation);
                    return Err(error);
                }
                Some(allocation)
            }
            Placement::Dedicated => {
                let properties = kind.heap_properties();
                // Direct3D refuses the flag for a resource that shaders can't write.
                let written = desc.Flags & D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS != D3D12_RESOURCE_FLAG_NONE;
                let flags =
                    if written { kind.heap_flags() } else { kind.heap_flags() & !D3D12_HEAP_FLAG_ALLOW_SHADER_ATOMICS };
                // SAFETY: both descriptions are valid for the call.
                unsafe {
                    device.CreateCommittedResource3(&properties, flags, desc, layout, clear, None, None, &mut raw)
                }
                .during("ID3D12Device10::CreateCommittedResource3")?;
                None
            }
        };
        let raw = raw.ok_or(GpuError::Exhausted("video memory"))?;
        let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
        // SAFETY: `wide` is terminated and lives for the call. A failure only loses the debug name.
        let _ = unsafe { raw.SetName(windows::core::PCWSTR(wide.as_ptr())) };
        Ok((raw, allocation))
    }

    fn sampled_view(&self, raw: &ID3D12Resource, desc: &TextureDesc<'_>) -> Result<ViewIndex> {
        let mips = u32::from(desc.mips);
        let layers = u32::from(desc.layers);
        let (dimension, shape) = if desc.cube {
            let cubes = D3D12_TEXCUBE_ARRAY_SRV { MipLevels: mips, NumCubes: layers / 6, ..Default::default() };
            (D3D12_SRV_DIMENSION_TEXTURECUBEARRAY, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { TextureCubeArray: cubes })
        } else if layers > 1 {
            let array = D3D12_TEX2D_ARRAY_SRV { MipLevels: mips, ArraySize: layers, ..Default::default() };
            (D3D12_SRV_DIMENSION_TEXTURE2DARRAY, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2DArray: array })
        } else {
            let single = D3D12_TEX2D_SRV { MipLevels: mips, ..Default::default() };
            (D3D12_SRV_DIMENSION_TEXTURE2D, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: single })
        };
        let view = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: desc.format.sampled_dxgi(),
            ViewDimension: dimension,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: shape,
        };
        // SAFETY: the description matches the texture; the handle points into the view heap.
        self.0.descriptors.view(|handle| unsafe { self.0.raw.CreateShaderResourceView(raw, Some(&view), handle) })
    }

    fn storage_view(&self, raw: &ID3D12Resource, desc: &TextureDesc<'_>, mip: u16) -> Result<ViewIndex> {
        let mip = u32::from(mip);
        let (dimension, shape) = if desc.layers > 1 {
            let array =
                D3D12_TEX2D_ARRAY_UAV { MipSlice: mip, ArraySize: u32::from(desc.layers), ..Default::default() };
            (D3D12_UAV_DIMENSION_TEXTURE2DARRAY, D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2DArray: array })
        } else {
            let single = D3D12_TEX2D_UAV { MipSlice: mip, ..Default::default() };
            (D3D12_UAV_DIMENSION_TEXTURE2D, D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: single })
        };
        let view =
            D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: desc.format.dxgi(), ViewDimension: dimension, Anonymous: shape };
        // SAFETY: the description matches the texture; the handle points into the view heap.
        self.0
            .descriptors
            .view(|handle| unsafe { self.0.raw.CreateUnorderedAccessView(raw, None, Some(&view), handle) })
    }
}

impl Texture {
    /// Wraps an image that belongs to a swap chain.
    pub(crate) fn of_swap_chain(device: &Device, raw: ID3D12Resource, format: Format, size: [u32; 2]) -> Result<Self> {
        // SAFETY: a null description means the whole image in its own format; the handle is a render target slot.
        let target =
            device.0.descriptors.target(|handle| unsafe { device.0.raw.CreateRenderTargetView(&raw, None, handle) })?;
        Ok(Self(Arc::new(TextureInner {
            raw,
            device: device.clone(),
            allocation: None,
            format,
            width: size[0],
            height: size[1],
            layers: 1,
            mips: 1,
            sampled: None,
            storage: Vec::new(),
            target: Some(target),
            depth: None,
            depth_read_only: None,
        })))
    }

    /// Whether no other clone of this texture exists.
    pub(crate) fn is_last_clone(&self) -> bool {
        Arc::strong_count(&self.0) == 1
    }
}

fn map(raw: &ID3D12Resource) -> Result<Mapping> {
    let mut start = std::ptr::null_mut();
    // SAFETY: the buffer lies in CPU-visible memory and `start` receives its address.
    unsafe { raw.Map(0, None, Some(&mut start)) }.during("ID3D12Resource::Map")?;
    NonNull::new(start.cast()).map(Mapping).ok_or(GpuError::Exhausted("address space"))
}

impl Buffer {
    /// Size in bytes.
    pub fn size(&self) -> u64 {
        self.0.size
    }

    /// Address for constant buffers and indirect arguments.
    pub fn address(&self) -> u64 {
        self.0.address
    }

    /// The view shaders read it through, as a `ByteAddressBuffer`.
    pub fn read_view(&self) -> ViewIndex {
        self.0.read
    }

    /// The view shaders write it through, as a `RWByteAddressBuffer`. `None` unless created with `shader_writes`.
    pub fn write_view(&self) -> Option<ViewIndex> {
        self.0.write
    }

    /// Copies `bytes` into a CPU-visible buffer.
    ///
    /// The GPU must not be reading that range, and no other thread may be writing it: the result would be a mix of both,
    /// never a memory error.
    ///
    /// # Panics
    ///
    /// Panics when the buffer isn't CPU-visible or the range lies outside it.
    pub fn write_at(&self, offset: u64, bytes: &[u8]) {
        let start = self.range(offset, bytes.len());
        // SAFETY: `range` checked that the destination lies inside the mapping. The source is a separate Rust slice.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), start, bytes.len()) };
    }

    /// Copies a range of a CPU-visible buffer out. The GPU must have finished writing it.
    ///
    /// # Panics
    ///
    /// Panics when the buffer isn't CPU-visible or the range lies outside it.
    pub fn read_at(&self, offset: u64, length: usize) -> Vec<u8> {
        let start = self.range(offset, length);
        let mut bytes = vec![0; length];
        // SAFETY: `range` checked that the source lies inside the mapping. The destination was just made.
        unsafe { std::ptr::copy_nonoverlapping(start, bytes.as_mut_ptr(), length) };
        bytes
    }

    fn range(&self, offset: u64, length: usize) -> *mut u8 {
        let mapped = self.0.mapped.expect("only upload and readback buffers are visible to the CPU");
        let end = offset.checked_add(length as u64);
        assert!(
            end.is_some_and(|end| end <= self.0.size),
            "{offset}+{length} is outside a buffer of {} bytes",
            self.0.size
        );
        // SAFETY: the offset was just checked against the size of the mapping.
        unsafe { mapped.0.as_ptr().add(offset as usize) }
    }

    pub(crate) fn raw(&self) -> &ID3D12Resource {
        &self.0.raw
    }
}

impl Texture {
    /// Texel format.
    pub fn format(&self) -> Format {
        self.0.format
    }

    /// Width in texels.
    pub fn width(&self) -> u32 {
        self.0.width
    }

    /// Height in texels.
    pub fn height(&self) -> u32 {
        self.0.height
    }

    /// Array slices.
    pub fn layers(&self) -> u16 {
        self.0.layers
    }

    /// Mip levels.
    pub fn mips(&self) -> u16 {
        self.0.mips
    }

    /// The view shaders sample it through. `None` unless created with [`TextureUsage::SAMPLED`].
    pub fn sampled_view(&self) -> Option<ViewIndex> {
        self.0.sampled
    }

    /// The view shaders write one mip level through. `None` unless created with [`TextureUsage::STORAGE`].
    pub fn storage_view(&self, mip: u16) -> Option<ViewIndex> {
        self.0.storage.get(usize::from(mip)).copied()
    }

    pub(crate) fn raw(&self) -> &ID3D12Resource {
        &self.0.raw
    }

    pub(crate) fn target_handle(&self) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        let index = self.0.target.expect("the texture was created as a render target");
        self.0.device.0.descriptors.target_handle(index)
    }

    pub(crate) fn depth_handle(&self, writes: bool) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        let index = if writes { self.0.depth } else { self.0.depth_read_only };
        self.0.device.0.descriptors.depth_handle(index.expect("the texture was created as a depth target"))
    }
}

impl Drop for BufferInner {
    fn drop(&mut self) {
        self.device.discard(Dropped {
            object: self.raw.cast().expect("resources are pageable objects"),
            allocation: self.allocation.take(),
            views: std::iter::once(self.read).chain(self.write).map(ViewIndex::raw).collect(),
            targets: Vec::new(),
            depths: Vec::new(),
        });
    }
}

impl Drop for TextureInner {
    fn drop(&mut self) {
        self.device.discard(Dropped {
            object: self.raw.cast().expect("resources are pageable objects"),
            allocation: self.allocation.take(),
            views: self.sampled.into_iter().chain(self.storage.drain(..)).map(ViewIndex::raw).collect(),
            targets: self.target.into_iter().collect(),
            depths: self.depth.into_iter().chain(self.depth_read_only).collect(),
        });
    }
}
