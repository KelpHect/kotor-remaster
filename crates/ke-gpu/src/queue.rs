use std::sync::Mutex;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::Interface;

use crate::command::RecordedList;
use crate::device::set_name;
use crate::error::Context;
use crate::{Device, Result};

/// What a queue can run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum QueueKind {
    /// Drawing, compute and copies.
    Direct = 0,
    /// Compute and copies, alongside the direct queue.
    Compute = 1,
    /// Copies only, for streaming.
    Copy = 2,
}

impl QueueKind {
    pub(crate) fn native(self) -> D3D12_COMMAND_LIST_TYPE {
        match self {
            Self::Direct => D3D12_COMMAND_LIST_TYPE_DIRECT,
            Self::Compute => D3D12_COMMAND_LIST_TYPE_COMPUTE,
            Self::Copy => D3D12_COMMAND_LIST_TYPE_COPY,
        }
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::Compute => "compute",
            Self::Copy => "copy",
        }
    }
}

/// A moment in a queue's work: reached when the GPU has finished what was submitted before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SyncPoint {
    /// The queue.
    pub queue: QueueKind,
    /// The number of the submission, counted from 1.
    pub value: u64,
}

/// A GPU queue with the timeline that numbers its submissions.
#[derive(Debug)]
pub struct Queue {
    pub(crate) raw: ID3D12CommandQueue,
    kind: QueueKind,
    fence: ID3D12Fence,
    /// Number of the last submission. The lock also keeps submissions and their signals in one order.
    last: Mutex<u64>,
}

impl Queue {
    pub(crate) fn new(device: &ID3D12Device10, kind: QueueKind) -> Result<Self> {
        let desc = D3D12_COMMAND_QUEUE_DESC { Type: kind.native(), ..Default::default() };
        // SAFETY: the description is valid for the call; results own their references.
        let raw: ID3D12CommandQueue =
            unsafe { device.CreateCommandQueue(&desc) }.during("ID3D12Device::CreateCommandQueue")?;
        // SAFETY: as above.
        let fence: ID3D12Fence =
            unsafe { device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.during("ID3D12Device::CreateFence")?;
        set_name(&raw, kind.name());
        set_name(&fence, kind.name());
        Ok(Self { raw, kind, fence, last: Mutex::new(0) })
    }

    /// Hands recorded commands to the GPU, in the order given.
    ///
    /// # Errors
    ///
    /// Fails when the device was removed.
    ///
    /// # Panics
    ///
    /// Panics when a list was recorded for another kind of queue.
    pub fn submit(&self, device: &Device, lists: Vec<RecordedList>) -> Result<SyncPoint> {
        let mut native = Vec::with_capacity(lists.len());
        for list in &lists {
            assert_eq!(
                list.kind, self.kind,
                "a list for the {:?} queue was submitted to the {:?} queue",
                list.kind, self.kind
            );
            native.push(Some(list.raw.cast::<ID3D12CommandList>().during("ID3D12CommandList")?));
        }
        let value = {
            let mut last = self.last.lock().expect("queue lock is never poisoned");
            // SAFETY: every list is closed, and its allocator stays out of use until the signal below is reached.
            unsafe { self.raw.ExecuteCommandLists(&native) };
            *last += 1;
            // SAFETY: the fence belongs to the same device.
            unsafe { self.raw.Signal(&self.fence, *last) }.during("ID3D12CommandQueue::Signal")?;
            *last
        };
        device.0.lists.recycle(self.kind, value, lists);
        Ok(SyncPoint { queue: self.kind, value })
    }

    /// Adds a point to the timeline after work that went to the queue by another way than [`submit`](Self::submit).
    pub(crate) fn mark(&self) -> Result<SyncPoint> {
        let mut last = self.last.lock().expect("queue lock is never poisoned");
        *last += 1;
        // SAFETY: the fence belongs to the same device.
        unsafe { self.raw.Signal(&self.fence, *last) }.during("ID3D12CommandQueue::Signal")?;
        Ok(SyncPoint { queue: self.kind, value: *last })
    }

    /// Makes later submissions to this queue wait on the GPU until `point` is reached on its own queue.
    ///
    /// # Errors
    ///
    /// Fails when the device was removed.
    pub fn wait_for(&self, device: &Device, point: SyncPoint) -> Result<()> {
        // SAFETY: both queues belong to the same device.
        unsafe { self.raw.Wait(&device.queue(point.queue).fence, point.value) }.during("ID3D12CommandQueue::Wait")
    }

    /// Number of the last submission.
    pub(crate) fn submitted(&self) -> u64 {
        *self.last.lock().expect("queue lock is never poisoned")
    }

    /// Number of the last submission the GPU has finished.
    pub(crate) fn completed(&self) -> u64 {
        // SAFETY: a query without arguments. A removed device reports `u64::MAX`, which counts as finished.
        unsafe { self.fence.GetCompletedValue() }
    }

    pub(crate) fn block_until(&self, value: u64) -> Result<()> {
        if self.completed() >= value {
            return Ok(());
        }
        let event = Event::new()?;
        // SAFETY: the event handle stays open until the wait below has returned.
        unsafe { self.fence.SetEventOnCompletion(value, event.0) }.during("ID3D12Fence::SetEventOnCompletion")?;
        // SAFETY: the handle is a live event.
        unsafe { WaitForSingleObject(event.0, INFINITE) };
        Ok(())
    }
}

struct Event(HANDLE);

impl Event {
    fn new() -> Result<Self> {
        // SAFETY: no attributes and no name.
        unsafe { CreateEventW(None, false, false, None) }.during("CreateEventW").map(Self)
    }
}

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: the handle was opened by `new` and is closed only here.
        if let Err(error) = unsafe { CloseHandle(self.0) } {
            ke_log::error!("closing an event: {error}");
        }
    }
}
