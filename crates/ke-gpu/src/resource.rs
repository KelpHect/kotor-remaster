use std::ptr::NonNull;
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R32_TYPELESS, DXGI_FORMAT_UNKNOWN, DXGI_SAMPLE_DESC};
use windows::core::Interface;

use crate::device::{Dropped, set_name};
use crate::error::Context;
use crate::flags::flags;
use crate::heap::{Heap, MemoryNeed};
use crate::memory::{Allocation, MemoryUse, Request};
use crate::rest::Rest;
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
    /// How many places in each texel are drawn, so that edges can be smoothed. Only for targets with one layer and mip
    /// level, and only as many as [`Caps::samples`](crate::Caps::samples) says. Shaders read it as a `Texture2DMS`.
    pub samples: u8,
    /// The colour it is cleared to. Clearing to another one is slower. Depth is always cleared to 0, the far plane.
    pub clear: [f32; 4],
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
            samples: 1,
            clear: [0.0; 4],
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
    home: Home,
    size: u64,
    address: u64,
    mapped: Option<Mapping>,
    read: ViewIndex,
    write: Option<ViewIndex>,
    rest: Mutex<Rest>,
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
    home: Home,
    /// Without the name.
    desc: TextureDesc<'static>,
    sampled: Option<ViewIndex>,
    storage: Vec<ViewIndex>,
    target: Option<u32>,
    depth: Option<u32>,
    depth_read_only: Option<u32>,
    rest: Mutex<Rest>,
}

/// The memory a resource lies in, unless it is the swap chain's.
#[derive(Debug, Default)]
struct Home {
    /// Its part of our own heaps.
    allocation: Option<Allocation>,
    /// A heap whose owner decides what lies where. It has to outlive the resource.
    _heap: Option<Heap>,
}

/// Where to put a new resource.
#[derive(Clone, Copy)]
enum Place<'a> {
    Anywhere(MemoryKind, MemoryUse),
    In(&'a Heap, u64),
}

/// A shader's view of a resource.
#[derive(Clone, Copy)]
pub(crate) enum ViewOf<'a> {
    Sampled(&'a TextureDesc<'a>),
    Storage(&'a TextureDesc<'a>, u16),
    ReadBuffer(u64),
    WriteBuffer(u64),
}

impl Device {
    /// Creates a buffer. Its contents are undefined until written.
    ///
    /// # Errors
    ///
    /// Fails when memory or descriptors run out, or the device was removed.
    pub fn create_buffer(&self, desc: &BufferDesc<'_>) -> Result<Buffer> {
        let what = match desc.memory {
            MemoryKind::Gpu => MemoryUse::Buffers,
            MemoryKind::Upload | MemoryKind::GpuUpload => MemoryUse::Upload,
            MemoryKind::Readback => MemoryUse::Readback,
        };
        self.make_buffer(desc, Place::Anywhere(desc.memory, what))
    }

    /// Creates a texture. Its contents are undefined and its first [`Use`](crate::Use) is `Undefined`.
    ///
    /// # Errors
    ///
    /// Fails when memory or descriptors run out, or the device was removed.
    pub fn create_texture(&self, desc: &TextureDesc<'_>) -> Result<Texture> {
        let written = desc.usage.intersects(TextureUsage::STORAGE | TextureUsage::RENDER_TARGET | TextureUsage::DEPTH);
        let what = if written { MemoryUse::Targets } else { MemoryUse::Textures };
        self.make_texture(desc, Place::Anywhere(MemoryKind::Gpu, what))
    }

    /// Creates a buffer at an offset of a heap. Other resources may lie in the same bytes; the one used last owns them.
    ///
    /// # Errors
    ///
    /// Fails when descriptors run out, the device was removed, or the heap has no such place.
    pub fn place_buffer(&self, heap: &Heap, offset: u64, desc: &BufferDesc<'_>) -> Result<Buffer> {
        self.make_buffer(desc, Place::In(heap, offset))
    }

    /// Creates a texture at an offset of a heap. Other resources may lie in the same bytes; the one used last owns them.
    /// Every turn starts with a barrier from [`Layout::Undefined`](crate::Layout::Undefined).
    ///
    /// # Errors
    ///
    /// Fails when descriptors run out, the device was removed, or the heap has no such place.
    pub fn place_texture(&self, heap: &Heap, offset: u64, desc: &TextureDesc<'_>) -> Result<Texture> {
        self.make_texture(desc, Place::In(heap, offset))
    }

    /// The size and alignment of a buffer in a heap.
    ///
    /// # Errors
    ///
    /// Fails when the card has no buffers of that size.
    pub fn buffer_memory(&self, desc: &BufferDesc<'_>) -> Result<MemoryNeed> {
        self.memory_need(&native_buffer(desc))
    }

    /// The size and alignment of a texture in a heap.
    ///
    /// # Errors
    ///
    /// Fails when the card has no textures of that size and format.
    pub fn texture_memory(&self, desc: &TextureDesc<'_>) -> Result<MemoryNeed> {
        self.memory_need(&native_texture(desc))
    }

    fn make_buffer(&self, desc: &BufferDesc<'_>, place: Place<'_>) -> Result<Buffer> {
        let native = native_buffer(desc);
        let size = native.Width;
        let (raw, home) = self.create_resource(desc.name, place, &native, None)?;
        let mapped = matches!(place, Place::Anywhere(kind, _) if kind.is_mapped()).then(|| map(&raw)).transpose()?;
        let read = self.view(&raw, ViewOf::ReadBuffer(size))?;
        let write = desc.shader_writes.then(|| self.view(&raw, ViewOf::WriteBuffer(size))).transpose()?;
        // SAFETY: a query without arguments.
        let address = unsafe { raw.GetGPUVirtualAddress() };
        let device = self.clone();
        let rest = Mutex::default();
        Ok(Buffer(Arc::new(BufferInner { raw, device, home, size, address, mapped, read, write, rest })))
    }

    fn make_texture(&self, desc: &TextureDesc<'_>, place: Place<'_>) -> Result<Texture> {
        let clear =
            desc.usage.intersects(TextureUsage::RENDER_TARGET | TextureUsage::DEPTH).then(|| D3D12_CLEAR_VALUE {
                Format: desc.format.dxgi(),
                Anonymous: if desc.format.is_depth() {
                    D3D12_CLEAR_VALUE_0 { DepthStencil: D3D12_DEPTH_STENCIL_VALUE { Depth: 0.0, Stencil: 0 } }
                } else {
                    D3D12_CLEAR_VALUE_0 { Color: desc.clear }
                },
            });
        let (raw, home) = self.create_resource(desc.name, place, &native_texture(desc), clear.as_ref())?;
        let sampled = desc.usage.contains(TextureUsage::SAMPLED).then(|| self.view(&raw, ViewOf::Sampled(desc)));
        let storage = if desc.usage.contains(TextureUsage::STORAGE) {
            (0..desc.mips).map(|mip| self.view(&raw, ViewOf::Storage(desc, mip))).collect::<Result<Vec<_>>>()?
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
                    ViewDimension: if desc.samples > 1 {
                        D3D12_DSV_DIMENSION_TEXTURE2DMS
                    } else {
                        D3D12_DSV_DIMENSION_TEXTURE2D
                    },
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
            home,
            desc: TextureDesc { name: "", ..*desc },
            sampled: sampled.transpose()?,
            storage,
            target: target.transpose()?,
            depth,
            depth_read_only,
            rest: Mutex::default(),
        })))
    }

    fn memory_need(&self, desc: &D3D12_RESOURCE_DESC1) -> Result<MemoryNeed> {
        // SAFETY: one valid description and no other pointers.
        let info = unsafe { self.0.raw.GetResourceAllocationInfo2(0, 1, desc, None) };
        if info.SizeInBytes == u64::MAX {
            return Err(GpuError::Unsupported("a resource of that size and format"));
        }
        Ok(MemoryNeed { size: info.SizeInBytes, align: info.Alignment })
    }

    fn create_resource(
        &self,
        name: &str,
        place: Place<'_>,
        desc: &D3D12_RESOURCE_DESC1,
        clear: Option<&D3D12_CLEAR_VALUE>,
    ) -> Result<(ID3D12Resource, Home)> {
        let device = &self.0.raw;
        let clear = clear.map(std::ptr::from_ref);
        let is_buffer = desc.Dimension == D3D12_RESOURCE_DIMENSION_BUFFER;
        let layout = if is_buffer { D3D12_BARRIER_LAYOUT_UNDEFINED } else { D3D12_BARRIER_LAYOUT_COMMON };
        let mut raw: Option<ID3D12Resource> = None;
        let mut put = |heap: &ID3D12Heap, offset| {
            // SAFETY: the description is valid for the call. Whoever chose the offset decides what else lies there; the
            // runtime refuses one outside the heap.
            unsafe { device.CreatePlacedResource2(heap, offset, desc, layout, clear, None, &mut raw) }
                .during("ID3D12Device10::CreatePlacedResource2")
        };
        let home = match place {
            Place::In(heap, offset) => {
                put(heap.raw(), offset)?;
                Home { _heap: Some(heap.clone()), ..Default::default() }
            }
            Place::Anywhere(kind, what) => {
                let MemoryNeed { size, align } = self.memory_need(desc)?;
                let (heap, allocation) = self.0.memory.place(device, Request { name, kind, what, size, align })?;
                if let Err(error) = put(&heap, allocation.offset) {
                    self.0.memory.expect_back(&allocation);
                    self.0.memory.release(&allocation);
                    return Err(error);
                }
                Home { allocation: Some(allocation), ..Default::default() }
            }
        };
        let raw = raw.ok_or(GpuError::Exhausted("video memory"))?;
        set_name(&raw, name);
        Ok((raw, home))
    }

    fn view(&self, raw: &ID3D12Resource, view: ViewOf<'_>) -> Result<ViewIndex> {
        self.0.descriptors.view(|handle| self.write_view(raw, view, handle))
    }

    /// Writes a view that fits the resource into a slot of the view heap.
    pub(crate) fn write_view(&self, raw: &ID3D12Resource, view: ViewOf<'_>, handle: D3D12_CPU_DESCRIPTOR_HANDLE) {
        let device = &self.0.raw;
        // SAFETY: every caller passes the description the resource was made with, and a handle into the view heap.
        unsafe {
            match view {
                ViewOf::Sampled(desc) => {
                    device.CreateShaderResourceView(raw, Some(&sampled_view(desc)), handle);
                }
                ViewOf::Storage(desc, mip) => {
                    device.CreateUnorderedAccessView(raw, None, Some(&storage_view(desc, mip)), handle);
                }
                ViewOf::ReadBuffer(size) => {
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
                    device.CreateShaderResourceView(raw, Some(&view), handle);
                }
                ViewOf::WriteBuffer(size) => {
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
                    device.CreateUnorderedAccessView(raw, None, Some(&view), handle);
                }
            }
        }
    }
}

fn native_buffer(desc: &BufferDesc<'_>) -> D3D12_RESOURCE_DESC1 {
    D3D12_RESOURCE_DESC1 {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: desc.size.max(4).next_multiple_of(4),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_UNKNOWN,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: if desc.shader_writes { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
        ..Default::default()
    }
}

fn native_texture(desc: &TextureDesc<'_>) -> D3D12_RESOURCE_DESC1 {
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
    D3D12_RESOURCE_DESC1 {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(desc.width),
        Height: desc.height,
        DepthOrArraySize: desc.layers,
        MipLevels: desc.mips,
        Format: desc.format.resource_dxgi(),
        SampleDesc: DXGI_SAMPLE_DESC { Count: desc.samples.into(), Quality: 0 },
        Flags: flags,
        ..Default::default()
    }
}

fn sampled_view(desc: &TextureDesc<'_>) -> D3D12_SHADER_RESOURCE_VIEW_DESC {
    let mips = u32::from(desc.mips);
    let layers = u32::from(desc.layers);
    let (dimension, shape) = if desc.samples > 1 {
        (D3D12_SRV_DIMENSION_TEXTURE2DMS, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2DMS: Default::default() })
    } else if desc.cube {
        let cubes = D3D12_TEXCUBE_ARRAY_SRV { MipLevels: mips, NumCubes: layers / 6, ..Default::default() };
        (D3D12_SRV_DIMENSION_TEXTURECUBEARRAY, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { TextureCubeArray: cubes })
    } else if layers > 1 {
        let array = D3D12_TEX2D_ARRAY_SRV { MipLevels: mips, ArraySize: layers, ..Default::default() };
        (D3D12_SRV_DIMENSION_TEXTURE2DARRAY, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2DArray: array })
    } else {
        let single = D3D12_TEX2D_SRV { MipLevels: mips, ..Default::default() };
        (D3D12_SRV_DIMENSION_TEXTURE2D, D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: single })
    };
    D3D12_SHADER_RESOURCE_VIEW_DESC {
        Format: desc.format.sampled_dxgi(),
        ViewDimension: dimension,
        Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
        Anonymous: shape,
    }
}

fn storage_view(desc: &TextureDesc<'_>, mip: u16) -> D3D12_UNORDERED_ACCESS_VIEW_DESC {
    let mip = u32::from(mip);
    let (dimension, shape) = if desc.layers > 1 {
        let array = D3D12_TEX2D_ARRAY_UAV { MipSlice: mip, ArraySize: u32::from(desc.layers), ..Default::default() };
        (D3D12_UAV_DIMENSION_TEXTURE2DARRAY, D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2DArray: array })
    } else {
        let single = D3D12_TEX2D_UAV { MipSlice: mip, ..Default::default() };
        (D3D12_UAV_DIMENSION_TEXTURE2D, D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: single })
    };
    D3D12_UNORDERED_ACCESS_VIEW_DESC { Format: desc.format.dxgi(), ViewDimension: dimension, Anonymous: shape }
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
            home: Home::default(),
            desc: TextureDesc {
                name: "",
                format,
                width: size[0],
                height: size[1],
                usage: TextureUsage::RENDER_TARGET,
                ..Default::default()
            },
            sampled: None,
            storage: Vec::new(),
            target: Some(target),
            depth: None,
            depth_read_only: None,
            rest: Mutex::default(),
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

/// Clones of the same buffer are equal.
impl PartialEq for Buffer {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Buffer {}

/// Clones of the same texture are equal.
impl PartialEq for Texture {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Texture {}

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

    /// How the work submitted so far leaves it.
    pub fn rest(&self) -> Rest {
        *self.0.rest.lock().expect("nothing panics while it is read or written")
    }

    /// Says how work outside of the render graph leaves it.
    pub fn set_rest(&self, rest: Rest) {
        *self.0.rest.lock().expect("nothing panics while it is read or written") = rest;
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
        self.0.desc.format
    }

    /// Width in texels.
    pub fn width(&self) -> u32 {
        self.0.desc.width
    }

    /// Height in texels.
    pub fn height(&self) -> u32 {
        self.0.desc.height
    }

    /// Array slices.
    pub fn layers(&self) -> u16 {
        self.0.desc.layers
    }

    /// Mip levels.
    pub fn mips(&self) -> u16 {
        self.0.desc.mips
    }

    /// How many places in each texel are drawn.
    pub fn samples(&self) -> u8 {
        self.0.desc.samples
    }

    /// Whether shaders read it as a cube map.
    pub fn is_cube(&self) -> bool {
        self.0.desc.cube
    }

    /// What it may be used for.
    pub fn usage(&self) -> TextureUsage {
        self.0.desc.usage
    }

    /// How the work submitted so far leaves it.
    pub fn rest(&self) -> Rest {
        *self.0.rest.lock().expect("nothing panics while it is read or written")
    }

    /// Says how work outside of the render graph leaves it.
    pub fn set_rest(&self, rest: Rest) {
        *self.0.rest.lock().expect("nothing panics while it is read or written") = rest;
    }

    pub(crate) fn desc(&self) -> &TextureDesc<'static> {
        &self.0.desc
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
            object: self.raw.cast().ok(),
            allocation: self.home.allocation.take(),
            views: std::iter::once(self.read).chain(self.write).map(ViewIndex::raw).collect(),
            ..Default::default()
        });
    }
}

impl Drop for TextureInner {
    fn drop(&mut self) {
        self.device.discard(Dropped {
            object: self.raw.cast().ok(),
            allocation: self.home.allocation.take(),
            views: self.sampled.into_iter().chain(self.storage.drain(..)).map(ViewIndex::raw).collect(),
            targets: self.target.into_iter().collect(),
            depths: self.depth.into_iter().chain(self.depth_read_only).collect(),
            ..Default::default()
        });
    }
}
