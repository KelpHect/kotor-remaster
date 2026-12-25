//! Works out how a frame runs from what its passes declared. Nothing in here touches the graphics card.

mod barriers;
mod chains;
mod memory;
mod queues;
mod select;
#[cfg(test)]
mod simulation;
#[cfg(test)]
mod tests;

use std::ops::Range;

use ke_gpu::{Layout, QueueKind, Uses};

use crate::GraphError;
use crate::declare::Declared;
use barriers::Draft;
use chains::Chains;
use memory::{Life, Owner};

/// How a frame runs.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    /// Whether each pass runs. What the others make is used by nobody.
    pub(crate) kept: Vec<bool>,
    /// The passes that run, segment by segment.
    pub(crate) order: Vec<usize>,
    /// The submissions, in the order they go to the GPU.
    pub(crate) segments: Vec<Segment>,
    /// The barriers of all slots, one slot after the other.
    changes: Vec<Change>,
    /// Where the barriers of each slot start, and the end of the last one's.
    slots: Vec<usize>,
    /// Where each transient resource lies in the shared memory. `None` for the others, and for those nobody uses.
    pub(crate) offsets: Vec<Option<u64>>,
    /// Bytes of shared memory that the frame needs.
    pub(crate) memory: u64,
    /// How the frame leaves the lasting resources that it uses.
    pub(crate) departures: Vec<Departure>,
    /// The last use of every piece of shared memory, for the frames after this one.
    pub(crate) footprints: Vec<Footprint>,
}

/// Passes that go to a queue in one submission.
///
/// Everything a queue was given before is finished and visible when its next submission starts, so barriers only matter
/// within a segment. The barriers of a segment lie in slots: one before each pass and one after the last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Segment {
    pub(crate) queue: QueueKind,
    /// Its part of [`Plan::order`].
    pub(crate) passes: Range<usize>,
    /// The segment of the other queue that has to finish first.
    pub(crate) after: Option<usize>,
    /// Submissions of earlier frames that have to finish first, by queue. 0 stands for none.
    pub(crate) after_older: [u64; 3],
}

/// One barrier. The fields are those of [`ke_gpu::Transition`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Change {
    pub(crate) resource: usize,
    pub(crate) wait: Uses,
    pub(crate) flush: Uses,
    pub(crate) hold: Uses,
    pub(crate) reveal: Uses,
    pub(crate) from: Layout,
    pub(crate) to: Layout,
}

/// How the frame leaves a resource that outlives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Departure {
    pub(crate) resource: usize,
    pub(crate) layout: Layout,
    /// The last segment that wrote it or changed its layout.
    pub(crate) written: Option<usize>,
    /// The last segments that read it after that, by queue.
    pub(crate) read: [Option<usize>; 2],
}

/// A piece of shared memory and the last segment of a queue that uses it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Footprint {
    pub(crate) bytes: Range<u64>,
    pub(crate) segment: usize,
}

/// A piece of shared memory that an earlier frame may still be using.
#[derive(Clone, Debug)]
pub(crate) struct OlderUse {
    pub(crate) bytes: Range<u64>,
    pub(crate) queue: QueueKind,
    /// Number of the submission.
    pub(crate) value: u64,
}

/// What the plan has to go by besides the passes.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Conditions<'a> {
    /// Whether passes may run on the compute queue.
    pub(crate) async_compute: bool,
    /// For the direct and the compute queue: the submissions of each queue that are over whatever it is given next, because
    /// it waited for them before or because they are finished.
    pub(crate) seen: [[u64; 3]; 2],
    /// Shared memory in use by earlier frames.
    pub(crate) older_memory: &'a [OlderUse],
}

/// Makes plans, and keeps its working memory from one to the next.
///
/// Where a pass has to wait for the other queue, that is noted as a count: 3 means that the passes 0 to 2 have to be done,
/// as far as they are on that queue.
#[derive(Debug, Default)]
pub(crate) struct Planner {
    plan: Plan,
    chains: Chains,
    /// The queue of each pass.
    queues: Vec<QueueKind>,
    /// What each pass waits for itself. 0 when it waits for nothing new.
    waits: Vec<usize>,
    /// What is done on the other queue when each pass starts, whoever waited for it.
    seen: Vec<usize>,
    /// Whether the other queue waits for the pass.
    signals: Vec<bool>,
    /// Submissions of earlier frames that each pass waits for itself.
    waits_older: Vec<[u64; 3]>,
    /// Submissions of earlier frames that are done when each pass starts.
    seen_older: Vec<[u64; 3]>,
    /// Use of the shared memory by each resource.
    lives: Vec<Option<Life>>,
    /// Those that have their place already.
    placed: Vec<Life>,
    /// The last users of the shared memory, piece by piece.
    owners: Vec<Owner>,
    /// The resources that lay in the memory of others just before them.
    occupants: Vec<usize>,
    /// Which of the `occupants` belong to each resource.
    occupants_of: Vec<Range<usize>>,
    segment_of: Vec<usize>,
    /// Slot before each pass.
    slot_of: Vec<usize>,
    drafts: Vec<Draft>,
    /// Working memory of single steps.
    counts: Vec<usize>,
    indices: Vec<usize>,
    flags: Vec<bool>,
}

impl Planner {
    /// Plans a frame.
    ///
    /// # Errors
    ///
    /// Fails when a pass needs what nobody wrote, or writes over what nobody used.
    pub(crate) fn plan(&mut self, frame: &Declared, conditions: &Conditions<'_>) -> Result<&Plan, GraphError> {
        select::check(frame)?;
        select::cull(frame, &mut self.plan.kept, &mut self.flags);
        self.chains.build(frame, &self.plan.kept, &mut self.counts);
        self.choose_queues(frame, conditions.async_compute);
        self.chains.choose_layouts(frame, &self.queues);
        self.synchronise(frame);
        self.share_memory(frame);
        self.wait_for_older(frame, conditions);
        self.cut_segments(frame);
        self.write_barriers(frame);
        Ok(&self.plan)
    }

    /// The last plan.
    pub(crate) fn current(&self) -> &Plan {
        &self.plan
    }
}

impl Plan {
    /// The barriers before the pass at `position` of the order, which lies in segment number `segment`.
    pub(crate) fn before(&self, segment: usize, position: usize) -> &[Change] {
        let slot = position + segment;
        &self.changes[self.slots[slot]..self.slots[slot + 1]]
    }

    /// The barriers after the last pass of a segment.
    pub(crate) fn at_end(&self, segment: usize) -> &[Change] {
        self.before(segment, self.segments[segment].passes.end)
    }
}

/// Whether two pieces of memory have bytes in common.
fn overlap(a: &Range<u64>, b: &Range<u64>) -> bool {
    a.start < b.end && b.start < a.end
}
