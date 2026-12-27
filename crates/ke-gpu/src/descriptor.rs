use std::collections::HashMap;
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::*;

use crate::device::Dropped;
use crate::error::Context;
use crate::{GpuError, Result};

const VIEW_CAPACITY: u32 = 262_144;
const SAMPLER_CAPACITY: u32 = 256;
const TARGET_CAPACITY: u32 = 4096;

/// Position of a view in the program's one descriptor heap. Shaders use it as `ResourceDescriptorHeap[index]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct ViewIndex(pub(crate) u32);

impl ViewIndex {
    /// Shows nothing. Shaders compare with `0xffffffff` before they use an index that may be this one.
    pub const NONE: Self = Self(u32::MAX);

    /// The number to hand to a shader.
    pub fn raw(self) -> u32 {
        self.0
    }
}

/// Position of a sampler in the sampler heap. Shaders use it as `SamplerDescriptorHeap[index]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct SamplerIndex(pub(crate) u32);

impl SamplerIndex {
    /// The number to hand to a shader.
    pub fn raw(self) -> u32 {
        self.0
    }
}

/// How texels are blended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Filter {
    /// The nearest texel of the nearest mip level.
    Nearest,
    /// Blended between texels and mip levels.
    Linear,
    /// Blended along the direction the surface is stretched in, with up to this many samples (2 to 16).
    Anisotropic(u8),
    /// The same with as many samples as [`Device::set_anisotropy`](crate::Device::set_anisotropy) says, and before that like
    /// `Linear`.
    Surface,
}

/// What lies outside a texture's edges.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Outside {
    /// The texture again.
    Repeat,
    /// Its edge, stretched.
    Clamp,
}

/// What sampling returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sampling {
    /// The texels.
    Value,
    /// How much of the footprint is as near as a reference depth or nearer. Depth is reversed.
    DepthCompare,
}

/// How a shader reads a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SamplerDesc {
    /// How texels are blended.
    pub filter: Filter,
    /// What lies outside the edges, across and down.
    pub outside: [Outside; 2],
    /// What sampling returns.
    pub sampling: Sampling,
}

/// A descriptor heap with a list of free slots.
struct Heap {
    raw: ID3D12DescriptorHeap,
    cpu: usize,
    stride: usize,
    slots: Mutex<Slots>,
}

struct Slots {
    free: Vec<u32>,
    used: u32,
    capacity: u32,
}

impl Heap {
    fn new(device: &ID3D12Device10, kind: D3D12_DESCRIPTOR_HEAP_TYPE, capacity: u32) -> Result<Self> {
        let visible = kind == D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV || kind == D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER;
        let desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: kind,
            NumDescriptors: capacity,
            Flags: if visible { D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE } else { D3D12_DESCRIPTOR_HEAP_FLAG_NONE },
            NodeMask: 0,
        };
        // SAFETY: the description is valid for the call; the queries take no pointers.
        unsafe {
            let raw: ID3D12DescriptorHeap =
                device.CreateDescriptorHeap(&desc).during("ID3D12Device::CreateDescriptorHeap")?;
            let cpu = raw.GetCPUDescriptorHandleForHeapStart().ptr;
            let stride = device.GetDescriptorHandleIncrementSize(kind) as usize;
            Ok(Self { raw, cpu, stride, slots: Mutex::new(Slots { free: Vec::new(), used: 0, capacity }) })
        }
    }

    fn acquire(&self, what: &'static str) -> Result<u32> {
        let mut slots = self.slots.lock().expect("descriptor lock is never poisoned");
        if let Some(index) = slots.free.pop() {
            return Ok(index);
        }
        if slots.used == slots.capacity {
            return Err(GpuError::Exhausted(what));
        }
        slots.used += 1;
        Ok(slots.used - 1)
    }

    fn release(&self, indices: &[u32]) {
        if !indices.is_empty() {
            self.slots.lock().expect("descriptor lock is never poisoned").free.extend_from_slice(indices);
        }
    }

    fn cpu(&self, index: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.cpu + index as usize * self.stride }
    }
}

/// Every descriptor heap of the program.
pub(crate) struct Descriptors {
    views: Heap,
    samplers: Heap,
    targets: Heap,
    depths: Heap,
    known_samplers: Mutex<KnownSamplers>,
}

/// The samplers that somebody has asked for.
struct KnownSamplers {
    all: HashMap<SamplerDesc, SamplerIndex>,
    /// What [`Filter::Surface`] is now.
    surface: Filter,
}

impl Descriptors {
    pub(crate) fn new(device: &ID3D12Device10) -> Result<Self> {
        Ok(Self {
            views: Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, VIEW_CAPACITY)?,
            samplers: Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER, SAMPLER_CAPACITY)?,
            targets: Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_RTV, TARGET_CAPACITY)?,
            depths: Heap::new(device, D3D12_DESCRIPTOR_HEAP_TYPE_DSV, TARGET_CAPACITY)?,
            known_samplers: Mutex::new(KnownSamplers { all: HashMap::new(), surface: Filter::Linear }),
        })
    }

    /// The two heaps shaders index, in the form a command list takes them.
    pub(crate) fn visible(&self) -> [Option<ID3D12DescriptorHeap>; 2] {
        [Some(self.views.raw.clone()), Some(self.samplers.raw.clone())]
    }

    pub(crate) fn view(&self, write: impl FnOnce(D3D12_CPU_DESCRIPTOR_HANDLE)) -> Result<ViewIndex> {
        let index = self.views.acquire("shader views")?;
        write(self.views.cpu(index));
        Ok(ViewIndex(index))
    }

    pub(crate) fn view_handle(&self, index: ViewIndex) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        self.views.cpu(index.0)
    }

    pub(crate) fn target(&self, write: impl FnOnce(D3D12_CPU_DESCRIPTOR_HANDLE)) -> Result<u32> {
        let index = self.targets.acquire("render target views")?;
        write(self.targets.cpu(index));
        Ok(index)
    }

    pub(crate) fn depth(&self, write: impl FnOnce(D3D12_CPU_DESCRIPTOR_HANDLE)) -> Result<u32> {
        let index = self.depths.acquire("depth views")?;
        write(self.depths.cpu(index));
        Ok(index)
    }

    pub(crate) fn target_handle(&self, index: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        self.targets.cpu(index)
    }

    pub(crate) fn depth_handle(&self, index: u32) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        self.depths.cpu(index)
    }

    pub(crate) fn release(&self, dropped: &Dropped) {
        self.views.release(&dropped.views);
        self.targets.release(&dropped.targets);
        self.depths.release(&dropped.depths);
    }

    fn sampler(&self, device: &ID3D12Device10, desc: SamplerDesc) -> Result<SamplerIndex> {
        let mut known = self.known_samplers.lock().expect("sampler lock is never poisoned");
        if let Some(&index) = known.all.get(&desc) {
            return Ok(index);
        }
        let index = SamplerIndex(self.samplers.acquire("samplers")?);
        self.write_sampler(device, desc, known.surface, index);
        known.all.insert(desc, index);
        Ok(index)
    }

    fn write_sampler(&self, device: &ID3D12Device10, desc: SamplerDesc, surface: Filter, index: SamplerIndex) {
        let filter = if desc.filter == Filter::Surface { surface } else { desc.filter };
        // SAFETY: the description is valid for the call and the handle points into the sampler heap.
        unsafe { device.CreateSampler(&SamplerDesc { filter, ..desc }.native(), self.samplers.cpu(index.0)) };
    }
}

impl crate::Device {
    /// The sampler with these settings. Equal settings share one; samplers live as long as the device.
    ///
    /// # Errors
    ///
    /// Fails when the program uses more than 256 different samplers.
    pub fn sampler(&self, desc: SamplerDesc) -> Result<SamplerIndex> {
        self.0.descriptors.sampler(&self.0.raw, desc)
    }

    /// Reads textures through all samplers with [`Filter::Surface`] with up to this many samples from now on. 1 is the same
    /// as `Linear`. A change waits until the GPU has finished its work.
    ///
    /// # Errors
    ///
    /// Fails when the device was removed.
    pub fn set_anisotropy(&self, samples: u8) -> Result<()> {
        let surface = if samples > 1 { Filter::Anisotropic(samples) } else { Filter::Linear };
        let descriptors = &self.0.descriptors;
        let mut known = descriptors.known_samplers.lock().expect("sampler lock is never poisoned");
        if known.surface != surface {
            self.wait_idle()?;
            known.surface = surface;
            for (desc, index) in known.all.iter().filter(|(desc, _)| desc.filter == Filter::Surface) {
                descriptors.write_sampler(&self.0.raw, *desc, surface, *index);
            }
        }
        Ok(())
    }
}

impl SamplerDesc {
    fn native(self) -> D3D12_SAMPLER_DESC {
        let compares = self.sampling == Sampling::DepthCompare;
        let filter = match (self.filter, compares) {
            (Filter::Nearest, false) => D3D12_FILTER_MIN_MAG_MIP_POINT,
            (Filter::Nearest, true) => D3D12_FILTER_COMPARISON_MIN_MAG_MIP_POINT,
            (Filter::Linear | Filter::Surface, false) => D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            (Filter::Linear | Filter::Surface, true) => D3D12_FILTER_COMPARISON_MIN_MAG_LINEAR_MIP_POINT,
            (Filter::Anisotropic(_), false) => D3D12_FILTER_ANISOTROPIC,
            (Filter::Anisotropic(_), true) => D3D12_FILTER_COMPARISON_ANISOTROPIC,
        };
        let [across, down] = self.outside.map(|outside| match outside {
            Outside::Repeat => D3D12_TEXTURE_ADDRESS_MODE_WRAP,
            Outside::Clamp => D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
        });
        D3D12_SAMPLER_DESC {
            Filter: filter,
            AddressU: across,
            AddressV: down,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxAnisotropy: if let Filter::Anisotropic(samples) = self.filter {
                u32::from(samples.clamp(2, 16))
            } else {
                1
            },
            ComparisonFunc: if compares { D3D12_COMPARISON_FUNC_GREATER_EQUAL } else { D3D12_COMPARISON_FUNC_NONE },
            MaxLOD: f32::MAX,
            ..Default::default()
        }
    }
}
