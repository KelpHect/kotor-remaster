use std::collections::HashMap;

use windows::Win32::Graphics::Direct3D12::*;

use crate::Result;
use crate::error::Context;
use crate::resource::MemoryKind;
use crate::suballoc::SubAllocator;

/// Size of a pooled heap. Anything over half of it gets a heap of its own.
const BLOCK_SIZE: u64 = 64 << 20;

/// Pools of GPU heaps, one list of blocks per kind of memory.
#[derive(Default)]
pub(crate) struct Memory {
    blocks: HashMap<(MemoryKind, u32), Block>,
    next_block: u32,
}

struct Block {
    heap: ID3D12Heap,
    ranges: SubAllocator,
}

/// A range of a pooled heap. Goes back through [`Memory::release`].
#[derive(Debug)]
pub(crate) struct Allocation {
    kind: MemoryKind,
    block: u32,
    offset: u64,
    size: u64,
}

/// Where a new resource goes.
pub(crate) enum Placement {
    /// Into this heap at this offset.
    Pooled { heap: ID3D12Heap, offset: u64, allocation: Allocation },
    /// Into a heap of its own.
    Dedicated,
}

impl Memory {
    pub(crate) fn place(
        &mut self,
        device: &ID3D12Device10,
        kind: MemoryKind,
        size: u64,
        align: u64,
    ) -> Result<Placement> {
        if size > BLOCK_SIZE / 2 || align > u64::from(D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT) {
            return Ok(Placement::Dedicated);
        }
        let fits = self.blocks.iter_mut().filter(|((of, _), _)| *of == kind).find_map(|((_, id), block)| {
            let offset = block.ranges.allocate(size, align)?;
            Some((block.heap.clone(), *id, offset))
        });
        let (heap, block, offset) = match fits {
            Some(found) => found,
            None => self.grow(device, kind, size)?,
        };
        Ok(Placement::Pooled { heap, offset, allocation: Allocation { kind, block, offset, size } })
    }

    fn grow(&mut self, device: &ID3D12Device10, kind: MemoryKind, size: u64) -> Result<(ID3D12Heap, u32, u64)> {
        let desc = D3D12_HEAP_DESC {
            SizeInBytes: BLOCK_SIZE,
            Properties: kind.heap_properties(),
            Alignment: u64::from(D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT),
            Flags: kind.heap_flags(),
        };
        let mut heap: Option<ID3D12Heap> = None;
        // SAFETY: the description is valid for the call; `heap` receives an owned interface.
        unsafe { device.CreateHeap(&desc, &mut heap) }.during("ID3D12Device::CreateHeap")?;
        let heap = heap.ok_or(crate::GpuError::Exhausted("video memory"))?;
        let mut ranges = SubAllocator::new(BLOCK_SIZE);
        let offset = ranges.allocate(size, 1).ok_or(crate::GpuError::Exhausted("a new heap"))?;
        let id = self.next_block;
        self.next_block += 1;
        self.blocks.insert((kind, id), Block { heap: heap.clone(), ranges });
        Ok((heap, id, offset))
    }

    pub(crate) fn release(&mut self, allocation: Allocation) {
        let key = (allocation.kind, allocation.block);
        let block = self.blocks.get_mut(&key).expect("a block lives until its last allocation is released");
        block.ranges.release(allocation.offset, allocation.size);
        let spare =
            self.blocks.iter().filter(|((kind, _), block)| *kind == allocation.kind && block.ranges.is_empty()).count();
        // One empty block per kind stays, so a resource that comes and goes doesn't make heaps come and go.
        if spare > 1 {
            self.blocks.remove(&key);
        }
    }
}
