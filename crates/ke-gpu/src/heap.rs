use std::sync::Arc;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use crate::device::Dropped;
use crate::memory::Allocation;
use crate::{Device, Result};

/// Video memory whose owner decides what lies where. Resources placed in it may overlap.
///
/// Clones share it. It is freed after the last clone, the last resource in it and the GPU's work with them are gone.
#[derive(Clone, Debug)]
pub struct Heap(Arc<HeapInner>);

#[derive(Debug)]
struct HeapInner {
    raw: ID3D12Heap,
    allocation: Option<Allocation>,
    device: Device,
    size: u64,
}

/// The memory a resource takes in a [`Heap`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryNeed {
    /// Bytes.
    pub size: u64,
    /// It has to start on a multiple of this power of two.
    pub align: u64,
}

impl Device {
    /// Reserves `size` bytes of video memory for buffers and textures of every kind.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out or the device was removed.
    pub fn create_heap(&self, name: &str, size: u64) -> Result<Heap> {
        let align = u64::from(D3D12_DEFAULT_RESOURCE_PLACEMENT_ALIGNMENT);
        let size = size.max(1).next_multiple_of(align);
        let (raw, allocation) = self.0.memory.reserve(&self.0.raw, name, size)?;
        Ok(Heap(Arc::new(HeapInner { raw, allocation: Some(allocation), device: self.clone(), size })))
    }
}

impl Heap {
    /// Its size in bytes.
    pub fn size(&self) -> u64 {
        self.0.size
    }

    pub(crate) fn raw(&self) -> &ID3D12Heap {
        &self.0.raw
    }
}

impl Drop for HeapInner {
    fn drop(&mut self) {
        // The resources in it were dropped before, so the device frees them first.
        self.device.discard(Dropped {
            object: self.raw.cast().ok(),
            allocation: self.allocation.take(),
            ..Default::default()
        });
    }
}
