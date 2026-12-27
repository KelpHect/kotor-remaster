use std::collections::BTreeMap;
use std::fmt;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::*;

use crate::device::set_name;
use crate::error::Context;
use crate::heap::MemoryNeed;
use crate::resource::MemoryKind;
use crate::suballoc::SubAllocator;
use crate::{Device, GpuError, Result};

/// Size of a pooled heap. Anything over half of it gets a heap of its own.
const POOLED: u64 = 64 << 20;

/// What memory is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryUse {
    /// Textures that shaders only read.
    Textures,
    /// Buffers in video memory.
    Buffers,
    /// Textures that the GPU writes.
    Targets,
    /// Heaps whose owners place resources in them, such as the render graph.
    Heaps,
    /// What the processor writes for the GPU.
    Upload,
    /// What the GPU writes for the processor.
    Readback,
}

impl MemoryUse {
    /// Every use.
    pub const ALL: [Self; 6] =
        [Self::Textures, Self::Buffers, Self::Targets, Self::Heaps, Self::Upload, Self::Readback];
}

/// How much memory the graphics take, and how much Windows grants them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryStatus {
    /// Memory of the graphics card.
    pub video: Segment,
    /// Main memory that the graphics card reaches. All zero when the GPU has no memory of its own: then everything counts
    /// as `video`.
    pub main: Segment,
    live: [u64; MemoryUse::ALL.len()],
}

/// Memory of one kind, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Segment {
    /// What Windows grants the program at the moment. It changes with what other programs need.
    pub budget: u64,
    /// What the program takes, as Windows counts it. Swap chains and the driver's own memory are part of it.
    pub used: u64,
    /// Part of `used` that is room for new resources in pooled heaps.
    pub free: u64,
    /// Part of `used` that comes back when the GPU is done with what was dropped.
    pub returning: u64,
}

impl Segment {
    /// How many bytes to drop before `more` bytes fit into the budget; with 0, how far the program is over it.
    ///
    /// What was dropped already counts as gone, although it is still `returning`.
    pub fn lacks(&self, more: u64) -> u64 {
        (self.used + more).saturating_sub(self.free + self.returning).saturating_sub(self.budget)
    }

    /// Whether another heap of this size fits into the budget.
    fn fits(&self, heap: u64) -> bool {
        self.used + heap <= self.budget
    }
}

impl MemoryStatus {
    /// Bytes of the resources with this use, those that were dropped but not freed yet included.
    pub fn of(&self, what: MemoryUse) -> u64 {
        self.live[what as usize]
    }
}

/// One line for logs and reports.
impl fmt::Display for MemoryStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mb = |bytes: u64| bytes.div_ceil(1 << 20);
        let Self { video, main, .. } = self;
        write!(f, "video memory {} of {} MB, ", mb(video.used), mb(video.budget))?;
        write!(f, "main memory {} of {} MB (", mb(main.used), mb(main.budget))?;
        for (i, what) in MemoryUse::ALL.into_iter().enumerate() {
            let comma = if i == 0 { "" } else { ", " };
            write!(f, "{comma}{what:?} {}", mb(self.of(what)))?;
        }
        write!(f, ")")
    }
}

/// Heaps of GPU memory. Small resources share pooled ones, a large one gets its own.
pub(crate) struct Memory {
    adapter: IDXGIAdapter4,
    /// The GPU has no memory of its own.
    unified: bool,
    /// The budget for video memory, when Windows grants more than this.
    limit: u64,
    blocks: Mutex<Blocks>,
    counts: Counts,
}

#[derive(Default)]
struct Blocks {
    /// By number, so that new resources fill up the oldest heaps and the newest run empty.
    all: BTreeMap<u32, Block>,
    next: u32,
}

struct Block {
    heap: ID3D12Heap,
    kind: MemoryKind,
    size: u64,
    ranges: SubAllocator,
}

/// Sums in bytes. No lock guards them, because a crash report may read them on the thread that panicked.
#[derive(Default)]
struct Counts {
    live: [AtomicU64; MemoryUse::ALL.len()],
    /// For video memory and for main memory: all heaps, what lies in them, and what of that was dropped.
    heaps: [AtomicU64; 2],
    placed: [AtomicU64; 2],
    returning: [AtomicU64; 2],
}

/// Memory for a resource that is about to be made.
#[derive(Clone, Copy)]
pub(crate) struct Request<'a> {
    pub(crate) name: &'a str,
    pub(crate) kind: MemoryKind,
    pub(crate) what: MemoryUse,
    pub(crate) size: u64,
    pub(crate) align: u64,
}

/// Room in a heap.
struct Found {
    heap: ID3D12Heap,
    block: u32,
    offset: u64,
}

/// Memory of a resource. Goes back through [`Memory::release`].
#[derive(Debug)]
pub(crate) struct Allocation {
    kind: MemoryKind,
    what: MemoryUse,
    block: u32,
    pub(crate) offset: u64,
    size: u64,
}

impl Memory {
    pub(crate) fn new(adapter: IDXGIAdapter4, unified: bool, limit: Option<u64>) -> Self {
        let limit = limit.unwrap_or(u64::MAX);
        Self { adapter, unified, limit, blocks: Mutex::default(), counts: Counts::default() }
    }

    pub(crate) fn status(&self) -> MemoryStatus {
        MemoryStatus {
            video: self.segment(0),
            main: self.segment(1),
            live: std::array::from_fn(|i| self.counts.live[i].load(Ordering::Relaxed)),
        }
    }

    fn segment(&self, index: usize) -> Segment {
        let group = [DXGI_MEMORY_SEGMENT_GROUP_LOCAL, DXGI_MEMORY_SEGMENT_GROUP_NON_LOCAL][index];
        let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
        // SAFETY: `info` is valid for the call. A failure leaves zeros in it.
        let _ = unsafe { self.adapter.QueryVideoMemoryInfo(0, group, &mut info) };
        let read = |count: &[AtomicU64; 2]| count[index].load(Ordering::Relaxed);
        Segment {
            budget: if index == 0 { info.Budget.min(self.limit) } else { info.Budget },
            used: info.CurrentUsage,
            free: read(&self.counts.heaps).saturating_sub(read(&self.counts.placed)),
            returning: read(&self.counts.returning),
        }
    }

    /// Which segment a kind of memory lies in: 0 is video memory, 1 is main memory.
    fn index(&self, kind: MemoryKind) -> usize {
        match kind {
            MemoryKind::Gpu | MemoryKind::GpuUpload => 0,
            MemoryKind::Upload | MemoryKind::Readback => usize::from(!self.unified),
        }
    }

    /// Finds room for a resource: in a pooled heap if it is small, otherwise in one of its own.
    pub(crate) fn place(&self, device: &ID3D12Device10, request: Request<'_>) -> Result<(ID3D12Heap, Allocation)> {
        let Request { kind, size, align, .. } = request;
        let mut blocks = self.blocks.lock().expect("memory lock is never poisoned");
        if let Some(found) = is_small(size, align).then(|| blocks.find_room(kind, size, align)).flatten() {
            return Ok(self.hand_out(request, found));
        }
        // Close to the end of the budget, a pooled heap that stays mostly empty would be too much.
        let pooled = is_small(size, align) && self.segment(self.index(kind)).fits(POOLED);
        let heap = if pooled { Request { name: "pool", size: POOLED, ..request } } else { request };
        let found = self.grow(&mut blocks, device, heap, size)?;
        Ok(self.hand_out(request, found))
    }

    /// Whether [`place`](Self::place) would stay within the budget.
    fn has_room(&self, kind: MemoryKind, need: MemoryNeed) -> bool {
        let MemoryNeed { size, align } = need;
        let blocks = self.blocks.lock().expect("memory lock is never poisoned");
        let mut pooled = blocks.all.values().filter(|block| block.kind == kind);
        is_small(size, align) && pooled.any(|block| block.ranges.has_room(size, align))
            || self.segment(self.index(kind)).fits(size)
    }

    /// Takes a heap whose owner decides what lies where.
    pub(crate) fn reserve(&self, device: &ID3D12Device10, name: &str, size: u64) -> Result<(ID3D12Heap, Allocation)> {
        // Targets with several samples lie on multiples of 4 MB, and so has their heap to.
        let align = D3D12_DEFAULT_MSAA_RESOURCE_PLACEMENT_ALIGNMENT.into();
        let request = Request { name, kind: MemoryKind::Gpu, what: MemoryUse::Heaps, size, align };
        let mut blocks = self.blocks.lock().expect("memory lock is never poisoned");
        let found = self.grow(&mut blocks, device, request, size)?;
        Ok(self.hand_out(request, found))
    }

    /// Adds a heap and allocates the first `size` bytes of it.
    fn grow(&self, blocks: &mut Blocks, device: &ID3D12Device10, heap: Request<'_>, size: u64) -> Result<Found> {
        let mut block = Block::new(device, heap)?;
        let offset = block.ranges.allocate(size, heap.align).ok_or(GpuError::Exhausted("a new heap"))?;
        self.counts.heaps[self.index(heap.kind)].fetch_add(block.size, Ordering::Relaxed);
        let found = Found { heap: block.heap.clone(), block: blocks.next, offset };
        blocks.next += 1;
        blocks.all.insert(found.block, block);
        Ok(found)
    }

    fn hand_out(&self, request: Request<'_>, found: Found) -> (ID3D12Heap, Allocation) {
        let Request { kind, what, size, .. } = request;
        let Found { heap, block, offset } = found;
        self.counts.placed[self.index(kind)].fetch_add(size, Ordering::Relaxed);
        self.counts.live[what as usize].fetch_add(size, Ordering::Relaxed);
        (heap, Allocation { kind, what, block, offset, size })
    }

    /// Notes that a resource was dropped, whose memory comes back when the GPU is done with it.
    pub(crate) fn expect_back(&self, allocation: &Allocation) {
        self.counts.returning[self.index(allocation.kind)].fetch_add(allocation.size, Ordering::Relaxed);
    }

    /// Takes back the memory of a dropped resource.
    pub(crate) fn release(&self, allocation: &Allocation) {
        let Allocation { kind, what, block: number, offset, size } = *allocation;
        let mut blocks = self.blocks.lock().expect("memory lock is never poisoned");
        let block = blocks.all.get_mut(&number).expect("a heap lives until the last resource in it is released");
        block.ranges.release(offset, size);
        let index = self.index(kind);
        self.counts.returning[index].fetch_sub(size, Ordering::Relaxed);
        self.counts.placed[index].fetch_sub(size, Ordering::Relaxed);
        self.counts.live[what as usize].fetch_sub(size, Ordering::Relaxed);
        // One empty pooled heap of a kind stays, so that a resource that comes and goes doesn't make heaps come and go.
        let is_spare = |block: &Block| block.kind == kind && block.size == POOLED && block.ranges.is_empty();
        if block.ranges.is_empty() && (block.size != POOLED || blocks.all.values().filter(|b| is_spare(b)).count() > 1)
        {
            self.give_back(&mut blocks, number);
        }
    }

    /// Gives empty heaps back to Windows when memory is short.
    pub(crate) fn trim(&self) {
        let mut blocks = self.blocks.lock().expect("memory lock is never poisoned");
        let empty: Vec<(u32, usize)> = blocks
            .all
            .iter()
            .filter(|(_, block)| block.ranges.is_empty())
            .map(|(number, block)| (*number, self.index(block.kind)))
            .collect();
        for (number, index) in empty {
            // Asked again for each one, because the ones before may have been enough.
            let Segment { budget, used, .. } = self.segment(index);
            if used > budget {
                self.give_back(&mut blocks, number);
            }
        }
    }

    fn give_back(&self, blocks: &mut Blocks, number: u32) {
        if let Some(block) = blocks.all.remove(&number) {
            self.counts.heaps[self.index(block.kind)].fetch_sub(block.size, Ordering::Relaxed);
        }
    }
}

fn is_small(size: u64, align: u64) -> bool {
    size <= POOLED / 2 && align <= D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT.into()
}

impl Blocks {
    fn find_room(&mut self, kind: MemoryKind, size: u64, align: u64) -> Option<Found> {
        self.all.iter_mut().filter(|(_, block)| block.kind == kind).find_map(|(number, block)| {
            let offset = block.ranges.allocate(size, align)?;
            Some(Found { heap: block.heap.clone(), block: *number, offset })
        })
    }
}

impl Block {
    fn new(device: &ID3D12Device10, request: Request<'_>) -> Result<Self> {
        let Request { name, kind, size, align, .. } = request;
        let align = align.max(D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT.into());
        let size = size.next_multiple_of(D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT.into());
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: size,
            Properties: kind.heap_properties(),
            Alignment: align,
            Flags: kind.heap_flags(),
        };
        let mut heap: Option<ID3D12Heap> = None;
        // SAFETY: the description is valid for the call; `heap` receives an owned interface.
        unsafe { device.CreateHeap(&desc, &mut heap) }.during("ID3D12Device::CreateHeap")?;
        let heap = heap.ok_or(GpuError::Exhausted("GPU memory"))?;
        set_name(&heap, name);
        Ok(Self { heap, kind, size, ranges: SubAllocator::new(size) })
    }
}

impl Device {
    /// How much memory the graphics take, and how much Windows grants them.
    ///
    /// The owner of memory that can be loaded again, such as textures, asks this every frame. It drops as much as
    /// [`Segment::lacks`] says for what it wants to load, and loads it once [`has_room`](Self::has_room) agrees.
    pub fn memory(&self) -> MemoryStatus {
        self.0.memory.status()
    }

    /// Whether a texture or buffer with this need can be made in video memory now without going over the budget.
    ///
    /// When it can't although nothing lacks and nothing is returning, the free room is in pieces, and something more has to
    /// go.
    pub fn has_room(&self, need: MemoryNeed) -> bool {
        self.0.memory.has_room(MemoryKind::Gpu, need)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn what_lacks_counts_dropped_memory_as_gone() {
        let full = Segment { budget: 100 * MB, used: 100 * MB, free: 0, returning: 0 };
        assert_eq!((full.lacks(0), full.lacks(8 * MB)), (0, 8 * MB));
        assert_eq!(Segment { returning: 8 * MB, ..full }.lacks(8 * MB), 0, "nothing more has to go");
        assert_eq!(Segment { free: 8 * MB, ..full }.lacks(8 * MB), 0, "there is room in a pooled heap");
    }

    #[test]
    fn a_budget_that_shrinks_leaves_something_to_drop() {
        let segment = Segment { budget: 60 * MB, used: 100 * MB, free: 10 * MB, returning: 5 * MB };
        assert_eq!(segment.lacks(0), 25 * MB);
    }
}
