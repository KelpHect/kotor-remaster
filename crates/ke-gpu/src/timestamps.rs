use std::ops::Range;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::Interface;

use crate::device::Dropped;
use crate::error::Context;
use crate::{Buffer, BufferDesc, Device, GpuError, MemoryKind, Queue, Result};

/// Moments on the GPU's clock, taken between the commands of a list.
#[derive(Debug)]
pub struct Timestamps {
    raw: ID3D12QueryHeap,
    device: Device,
    results: Buffer,
}

impl Device {
    /// Makes room for `count` moments of the direct and compute queues.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out or the device was removed.
    pub fn create_timestamps(&self, count: u32) -> Result<Timestamps> {
        let results = self.create_buffer(&BufferDesc {
            name: "timestamps",
            size: u64::from(count) * 8,
            memory: MemoryKind::Readback,
            shader_writes: false,
        })?;
        let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: count, NodeMask: 0 };
        let mut raw: Option<ID3D12QueryHeap> = None;
        // SAFETY: the description is valid for the call; `raw` receives an owned interface.
        unsafe { self.0.raw.CreateQueryHeap(&desc, &mut raw) }.during("ID3D12Device::CreateQueryHeap")?;
        let raw = raw.ok_or(GpuError::Exhausted("query heaps"))?;
        Ok(Timestamps { raw, device: self.clone(), results })
    }
}

impl Timestamps {
    /// The ticks at these moments, once the GPU has run the list that
    /// [collected](crate::CommandList::collect_timestamps) them.
    ///
    /// # Panics
    ///
    /// Panics when the range is larger than the room for them.
    pub fn read(&self, moments: Range<u32>) -> Vec<u64> {
        let bytes = self.results.read_at(u64::from(moments.start) * 8, moments.len() * 8);
        bytes.as_chunks().0.iter().map(|ticks| u64::from_le_bytes(*ticks)).collect()
    }

    pub(crate) fn raw(&self) -> &ID3D12QueryHeap {
        &self.raw
    }

    pub(crate) fn results(&self) -> &Buffer {
        &self.results
    }
}

impl Queue {
    /// Ticks of its timestamps in a second.
    ///
    /// # Errors
    ///
    /// Fails for a queue without timestamps.
    pub fn ticks_per_second(&self) -> Result<u64> {
        // SAFETY: a query without arguments.
        unsafe { self.raw.GetTimestampFrequency() }.during("ID3D12CommandQueue::GetTimestampFrequency")
    }
}

impl Drop for Timestamps {
    fn drop(&mut self) {
        self.device.discard(Dropped { object: self.raw.cast().ok(), ..Default::default() });
    }
}
