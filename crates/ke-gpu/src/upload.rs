use std::collections::VecDeque;
use std::sync::Mutex;

use crate::{Buffer, BufferDesc, Device, GpuError, MemoryKind, Result, ShaderData};

/// Memory for data that lives for one frame: constants, instance lists, dynamic geometry.
///
/// Any thread may allocate. The ring reuses space once the GPU has finished the frame it was written in.
#[derive(Debug)]
pub struct UploadRing {
    buffer: Buffer,
    device: Device,
    state: Mutex<Ring>,
}

/// Positions count up forever; a byte lies at its position modulo the size.
#[derive(Debug, Default)]
struct Ring {
    head: u64,
    tail: u64,
    /// The last submissions of each queue in a frame, and where its data ends.
    frames: VecDeque<([u64; 3], u64)>,
}

/// A piece of an [`UploadRing`], valid for the frame it was allocated in.
#[derive(Clone, Debug)]
#[must_use]
pub struct UploadSlice {
    buffer: Buffer,
    offset: u64,
    size: u64,
}

impl UploadRing {
    /// Creates a ring of `size` bytes, which must hold the data of every frame the GPU can lag behind.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out.
    pub fn new(device: &Device, size: u64) -> Result<Self> {
        let memory = if device.caps().gpu_upload_heap { MemoryKind::GpuUpload } else { MemoryKind::Upload };
        let buffer = device.create_buffer(&BufferDesc { name: "upload ring", size, memory, shader_writes: false })?;
        Ok(Self { buffer, device: device.clone(), state: Mutex::default() })
    }

    /// Copies `bytes` into the ring at a multiple of 256, which suits constants and every other use.
    ///
    /// # Errors
    ///
    /// Fails when the frames in flight fill the ring.
    pub fn push(&self, bytes: &[u8]) -> Result<UploadSlice> {
        let (capacity, size) = (self.buffer.size(), bytes.len() as u64);
        let offset = {
            let mut ring = self.state.lock().expect("ring lock is never poisoned");
            ring.retire(&self.device.completed());
            ring.reserve(size, capacity).ok_or(GpuError::Exhausted("per-frame upload memory"))?
        };
        self.buffer.write_at(offset, bytes);
        Ok(UploadSlice { buffer: self.buffer.clone(), offset, size })
    }

    /// Copies constants into the ring.
    ///
    /// # Errors
    ///
    /// Fails when the frames in flight fill the ring.
    pub fn push_data<T: ShaderData>(&self, data: &T) -> Result<UploadSlice> {
        const MOST: usize = 1024;
        if T::SIZE <= MOST {
            let mut bytes = [0; MOST];
            data.write(&mut bytes[..T::SIZE]);
            self.push(&bytes[..T::SIZE])
        } else {
            let mut bytes = vec![0; T::SIZE];
            data.write(&mut bytes);
            self.push(&bytes)
        }
    }

    /// Keeps everything pushed since the last call until the GPU has finished all work submitted so far.
    pub fn end_frame(&self) {
        let submitted = self.device.submitted();
        let mut ring = self.state.lock().expect("ring lock is never poisoned");
        let head = ring.head;
        ring.frames.push_back((submitted, head));
    }
}

impl Ring {
    fn retire(&mut self, completed: &[u64; 3]) {
        let is_done = |submitted: &[u64; 3]| submitted.iter().zip(completed).all(|(want, have)| have >= want);
        while self.frames.front().is_some_and(|(submitted, _)| is_done(submitted)) {
            self.tail = self.frames.pop_front().map_or(self.tail, |(_, end)| end);
        }
    }

    /// Reserves `size` contiguous bytes and returns where they lie in the buffer.
    fn reserve(&mut self, size: u64, capacity: u64) -> Option<u64> {
        let mut start = self.head.next_multiple_of(256);
        if start % capacity + size > capacity {
            start = start.next_multiple_of(capacity);
        }
        let end = start + size;
        if size > capacity || end - self.tail > capacity {
            return None;
        }
        self.head = end;
        Some(start % capacity)
    }
}

impl UploadSlice {
    /// GPU address of its first byte.
    pub fn address(&self) -> u64 {
        self.buffer.address() + self.offset
    }

    /// The buffer it lies in.
    pub fn buffer(&self) -> &Buffer {
        &self.buffer
    }

    /// Where it starts in the buffer.
    pub fn offset(&self) -> u64 {
        self.offset
    }

    /// Its length in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slices_never_straddle_the_end() {
        let mut ring = Ring::default();
        assert_eq!(ring.reserve(600, 1024), Some(0));
        assert_eq!(ring.reserve(300, 1024), None, "768..1068 would straddle the end, and the start is still in use");
        ring.frames.push_back(([1, 0, 0], ring.head));
        ring.retire(&[1, 0, 0]);
        assert_eq!(ring.reserve(300, 1024), Some(0), "wraps to the start once the first frame is done");
    }

    #[test]
    fn space_comes_back_in_frame_order() {
        let mut ring = Ring::default();
        for value in 1..=4 {
            assert!(ring.reserve(256, 1024).is_some());
            ring.frames.push_back(([value, 1, 0], ring.head));
        }
        assert_eq!(ring.reserve(256, 1024), None, "all four frames are in flight");
        ring.retire(&[4, 0, 0]);
        assert_eq!(ring.reserve(256, 1024), None, "the other queue still reads the first frame");
        ring.retire(&[2, 1, 0]);
        assert_eq!(ring.reserve(512, 1024), Some(0));
        assert_eq!(ring.reserve(256, 1024), None);
    }
}
