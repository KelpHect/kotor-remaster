use std::ops::Range;

use ke_gpu::MemoryNeed;

use super::{Planner, overlap};
use crate::declare::{Declared, Origin};

/// When and where a transient resource uses the shared memory.
#[derive(Clone, Debug)]
pub(super) struct Life {
    need: MemoryNeed,
    /// Its first pass, which writes it.
    pub(super) first: usize,
    /// The last pass on each queue that uses it.
    pub(super) last: [Option<usize>; 2],
    offset: u64,
}

impl Life {
    pub(super) fn bytes(&self) -> Range<u64> {
        self.offset..self.offset + self.need.size
    }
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
                for position in self.chains.groups_of(resource) {
                    for link in self.chains.links(self.chains.group(position)) {
                        let life = life.get_or_insert(Life { need, first: link.pass, last: [None; 2], offset: 0 });
                        life.last[self.queues[link.pass] as usize] = Some(link.pass);
                    }
                }
            }
            self.lives.push(life);
        }

        let size = |resource: usize| self.lives[resource].as_ref().map_or(0, |life| life.need.size);
        self.indices.clear();
        self.indices.extend((0..self.lives.len()).filter(|&resource| self.lives[resource].is_some()));
        self.indices.sort_unstable_by_key(|&resource| (std::cmp::Reverse(size(resource)), resource));
        self.plan.memory = 0;
        let mut taken: Vec<Range<u64>> = Vec::with_capacity(self.indices.len());
        for (at, &resource) in self.indices.iter().enumerate() {
            let Some(life) = &self.lives[resource] else { continue };
            taken.clear();
            let placed = self.indices[..at].iter().filter_map(|&other| self.lives[other].as_ref());
            taken.extend(placed.filter(|other| !self.take_turns(life, other)).map(Life::bytes));
            taken.sort_unstable_by_key(|bytes| bytes.start);
            let mut offset = 0_u64;
            for bytes in &taken {
                if offset + life.need.size <= bytes.start {
                    break;
                }
                offset = offset.max(bytes.end.next_multiple_of(life.need.align));
            }
            self.plan.memory = self.plan.memory.max(offset + life.need.size);
            if let Some(life) = &mut self.lives[resource] {
                life.offset = offset;
            }
        }
        self.plan.offsets.clear();
        self.plan.offsets.extend(self.lives.iter().map(|life| life.as_ref().map(|life| life.offset)));
    }

    fn take_turns(&self, a: &Life, b: &Life) -> bool {
        self.is_over_before(a, b) || self.is_over_before(b, a)
    }

    /// Whether every pass that uses `a` is done when the first one that uses `b` starts.
    fn is_over_before(&self, a: &Life, b: &Life) -> bool {
        let mut done = [self.seen[b.first]; 2];
        done[self.queues[b.first] as usize] = b.first;
        a.last.iter().zip(done).all(|(last, done)| last.is_none_or(|last| last < done))
    }

    /// Adds the transient resources to `retired` that lay in the memory of `resource` just before it, and whose last use
    /// is in the segment where `resource` starts. Work of other segments is finished by then.
    pub(super) fn find_occupants(&mut self, resource: usize) {
        let Some(life) = &self.lives[resource] else { return };
        let (queue, segment, bytes) = (self.queues[life.first] as usize, self.segment_of[life.first], life.bytes());
        // Whether `b` lay later than `a` in all that `a` shares with this resource.
        let replaces = |b: &Life, a: &Life| {
            let (a_bytes, b_bytes) = (a.bytes(), b.bytes());
            let covers = b_bytes.start <= a_bytes.start.max(bytes.start) && a_bytes.end.min(bytes.end) <= b_bytes.end;
            covers && a.last[queue].is_some_and(|last| last < b.first)
        };
        let start = self.retired.len();
        for (index, other) in self.lives.iter().enumerate() {
            let Some(other) = other else { continue };
            let before = other.last[queue].is_some_and(|last| last < life.first && self.segment_of[last] == segment);
            if !before || !overlap(&other.bytes(), &bytes) {
                continue;
            }
            let known = |&known: &usize| self.lives[known].as_ref();
            if self.retired[start..].iter().filter_map(known).any(|known| replaces(known, other)) {
                continue;
            }
            let mut kept = start;
            for at in start..self.retired.len() {
                let earlier = self.retired[at];
                if !self.lives[earlier].as_ref().is_some_and(|earlier| replaces(other, earlier)) {
                    self.retired[kept] = earlier;
                    kept += 1;
                }
            }
            self.retired.truncate(kept);
            self.retired.push(index);
        }
    }
}
