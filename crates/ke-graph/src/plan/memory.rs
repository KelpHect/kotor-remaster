use std::ops::Range;

use ke_gpu::MemoryNeed;

use super::{Planner, overlap};
use crate::declare::{Declared, Origin};

/// When and where a transient resource uses the shared memory.
///
/// Passes are given as counts for each queue: a queue that is past `end` passes doesn't use the resource any more.
#[derive(Clone, Copy, Debug)]
pub(super) struct Life {
    need: MemoryNeed,
    offset: u64,
    /// Its first pass, which writes it.
    pub(super) first: usize,
    /// What is done on each queue when the first pass starts.
    begin: [usize; 2],
    /// One more than the last pass on each queue that uses it. 0 if none does.
    end: [usize; 2],
}

impl Life {
    pub(super) fn bytes(&self) -> Range<u64> {
        self.offset..self.offset + self.need.size
    }

    /// The last passes that use it, on the queues that do.
    pub(super) fn last(&self) -> impl Iterator<Item = usize> {
        self.end.into_iter().filter_map(|end| end.checked_sub(1))
    }

    /// Whether every pass that uses it is done when the first one that uses `other` starts.
    fn is_over_before(&self, other: &Self) -> bool {
        self.end[0] <= other.begin[0] && self.end[1] <= other.begin[1]
    }
}

/// Who used a piece of memory last.
#[derive(Clone, Debug)]
pub(super) struct Owner {
    bytes: Range<u64>,
    resource: usize,
}

impl Planner {
    /// Gives every transient resource its place, over others that are finished before it starts or start after it.
    ///
    /// Large ones go first, each into the lowest gap that it fits into.
    pub(super) fn share_memory(&mut self, frame: &Declared) {
        self.lives.clear();
        for (resource, declared) in frame.resources.iter().enumerate() {
            let mut life: Option<Life> = None;
            if let Origin::Transient(need) = declared.origin {
                for link in self.chains.links_of(resource) {
                    let life = life.get_or_insert_with(|| {
                        let mut begin = [self.seen[link.pass]; 2];
                        begin[self.queues[link.pass] as usize] = link.pass;
                        Life { need, offset: 0, first: link.pass, begin, end: [0; 2] }
                    });
                    life.end[self.queues[link.pass] as usize] = link.pass + 1;
                }
            }
            self.lives.push(life);
        }

        self.indices.clear();
        self.indices.extend((0..self.lives.len()).filter(|&resource| self.lives[resource].is_some()));
        let size = |resource: usize| self.lives[resource].map_or(0, |life| life.need.size);
        self.indices.sort_unstable_by_key(|&resource| (std::cmp::Reverse(size(resource)), resource));
        self.plan.memory = 0;
        // Those that have their place, from the lowest up.
        self.placed.clear();
        for &resource in &self.indices {
            let Some(life) = &mut self.lives[resource] else { continue };
            for other in &self.placed {
                if life.is_over_before(other) || other.is_over_before(life) {
                    continue;
                }
                if life.offset + life.need.size <= other.offset {
                    break;
                }
                life.offset = life.offset.max((other.offset + other.need.size).next_multiple_of(life.need.align));
            }
            self.plan.memory = self.plan.memory.max(life.offset + life.need.size);
            let at = self.placed.partition_point(|other| other.offset <= life.offset);
            self.placed.insert(at, *life);
        }
        self.plan.offsets.clear();
        self.plan.offsets.extend(self.lives.iter().map(|life| life.map(|life| life.offset)));
    }

    /// Notes for each transient resource which ones lay in its memory just before, and were last used in the segment where
    /// it starts. Work of other segments is finished by then.
    pub(super) fn find_occupants(&mut self, frame: &Declared) {
        self.occupants.clear();
        self.occupants_of.clear();
        self.occupants_of.resize(frame.resources.len(), 0..0);
        self.owners.clear();
        for pass in 0..frame.passes.len() {
            if !self.plan.kept[pass] {
                continue;
            }
            for used in frame.uses_of(pass) {
                let Some(life) = self.lives[used.resource].filter(|life| life.first == pass) else { continue };
                let (queue, segment, bytes) = (self.queues[pass], self.segment_of[pass], life.bytes());
                let start = self.occupants.len();
                let mut at = 0;
                while at < self.owners.len() {
                    let Owner { bytes: owned, resource } = self.owners[at].clone();
                    if !overlap(&owned, &bytes) {
                        at += 1;
                        continue;
                    }
                    let last = self.lives[resource].and_then(|life| life.end[queue as usize].checked_sub(1));
                    let is_here = last.is_some_and(|last| self.segment_of[last] == segment);
                    if is_here && !self.occupants[start..].contains(&resource) {
                        self.occupants.push(resource);
                    }
                    // It keeps what lies on either side.
                    self.owners.swap_remove(at);
                    for left in [owned.start..bytes.start, bytes.end..owned.end] {
                        if left.start < left.end {
                            self.owners.push(Owner { bytes: left, resource });
                        }
                    }
                }
                self.owners.push(Owner { bytes, resource: used.resource });
                self.occupants_of[used.resource] = start..self.occupants.len();
            }
        }
    }
}
