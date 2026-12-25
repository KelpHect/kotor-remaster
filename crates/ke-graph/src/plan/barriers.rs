use ke_gpu::{Layout, QueueKind, Reach, Uses};

use super::chains::{Group, arrival};
use super::{Change, Departure, Footprint, Planner};
use crate::declare::{Declared, Leave, Origin};

/// A barrier that may go into any slot from `low` to `high`.
#[derive(Clone, Debug)]
pub(super) struct Draft {
    change: Change,
    low: usize,
    high: usize,
    slot: usize,
    /// It gives its memory up. Otherwise it may take over that of its occupants.
    gives_up: bool,
}

const QUEUES: [QueueKind; 2] = [QueueKind::Direct, QueueKind::Compute];

impl Planner {
    pub(super) fn write_barriers(&mut self, frame: &Declared) {
        self.drafts.clear();
        self.plan.departures.clear();
        self.find_occupants(frame);
        for (resource, declared) in frame.resources.iter().enumerate() {
            let groups = self.chains.groups_of(resource);
            if groups.is_empty() {
                continue;
            }
            let mut last = self.chains.group(groups.start).clone();
            // The last segment that wrote the resource or changed its layout.
            let mut changed = match &declared.origin {
                Origin::Transient(_) => self.take_memory(resource, declared.is_texture, &last),
                origin @ Origin::Lasting { .. } => {
                    let from = if declared.is_texture { arrival(origin, &last) } else { last.layout };
                    self.prepare(resource, from, &last)
                }
            };
            changed = self.writer(&last).or(changed);
            for position in groups.start + 1..groups.end {
                let next = self.chains.group(position).clone();
                changed = self.between(resource, declared.is_texture, &last, &next).or(changed);
                changed = self.writer(&next).or(changed);
                last = next;
            }
            if let Origin::Lasting { leave, .. } = declared.origin {
                self.leave(resource, declared.is_texture, &last, leave, changed);
            }
        }
        self.fill_slots(frame);
        self.note_footprints();
    }

    /// Lets a transient resource take over its memory from those that had it before.
    fn take_memory(&mut self, resource: usize, is_texture: bool, first: &Group) -> Option<usize> {
        let pass = self.chains.links(first)[0].pass;
        let (queue, segment) = (self.queues[pass], self.segment_of[pass]);
        let (mut wait, mut low) = (Uses::NONE, self.start_of(segment));
        for &occupant in &self.occupants[self.occupants_of[resource].clone()] {
            let last = self.chains.group(self.chains.groups_of(occupant).end - 1);
            wait |= self.uses_in(last, queue, segment);
            low = low.max(self.after_last(last, queue, segment));
        }
        if is_texture || !wait.is_empty() {
            let change = Change {
                resource,
                wait,
                flush: Uses::NONE,
                hold: first.uses,
                reveal: first.uses,
                from: Layout::Undefined,
                to: first.layout,
            };
            self.draft(change, low, self.slot_of[pass]);
        }
        Some(segment)
    }

    /// Changes the layout that a lasting texture came with, and returns the segment that does it.
    fn prepare(&mut self, resource: usize, from: Layout, first: &Group) -> Option<usize> {
        if from == first.layout {
            return None;
        }
        let pass = self.chains.links(first)[0].pass;
        let (queue, segment) = (self.queues[pass], self.segment_of[pass]);
        let hold = self.uses_in(first, queue, segment);
        let nothing = Uses::NONE;
        let change = Change { resource, wait: nothing, flush: nothing, hold, reveal: hold, from, to: first.layout };
        self.draft(change, self.start_of(segment), self.slot_of[pass]);
        Some(segment)
    }

    /// Orders two groups that follow each other. Returns the segment that changes the layout, if one does.
    fn between(&mut self, resource: usize, is_texture: bool, before: &Group, after: &Group) -> Option<usize> {
        if is_texture && before.layout != after.layout {
            return Some(self.change_layout(resource, before, after));
        }
        // Draws put their results into colour and depth in the order of the commands, without any barrier.
        let drawn = Uses::RENDER_TARGET | Uses::DEPTH_WRITE;
        if drawn.contains(before.uses) && drawn.contains(after.uses) {
            return None;
        }
        for queue in QUEUES {
            let mut passes = self.chains.links(after).iter().map(|link| link.pass);
            let Some(first) = passes.find(|&pass| self.queues[pass] == queue) else { continue };
            let segment = self.segment_of[first];
            let wait = self.uses_in(before, queue, segment);
            if !wait.is_empty() {
                let hold = self.uses_in(after, queue, segment);
                let change =
                    Change { resource, wait, flush: wait, hold, reveal: hold, from: before.layout, to: after.layout };
                self.draft(change, self.after_last(before, queue, segment), self.slot_of[first]);
            }
        }
        None
    }

    /// Changes the layout of a texture between two groups, on a queue that can do it, and returns the segment.
    fn change_layout(&mut self, resource: usize, before: &Group, after: &Group) -> usize {
        let first = self.chains.links(after)[0].pass;
        let next = self.queues[first];
        // The queue that wrote the texture prepares it for the other one, which waits for that anyway. After reads the
        // next writer does it, because it waits for the reads of earlier frames too.
        let hands_over = |queue: &QueueKind| {
            after.needs_old
                && self.only_queue(after) != Some(*queue)
                && after.layout.can_change_on(*queue)
                && (before.uses.writes() || !before.layout.can_change_on(next))
        };
        let (queue, segment, high) = match self.only_queue(before).filter(hands_over) {
            Some(queue) => {
                let segment = self.segment_of[self.last_pass(before)];
                let passes = self.chains.links(after).iter().map(|link| link.pass);
                let next = passes.filter(|&pass| self.segment_of[pass] == segment).min();
                (queue, segment, next.map_or(self.end_of(segment), |pass| self.slot_of[pass]))
            }
            None => (next, self.segment_of[first], self.slot_of[first]),
        };
        let wait = self.uses_in(before, queue, segment);
        let hold = self.uses_in(after, queue, segment);
        let (flush, from) = if after.needs_old { (wait, before.layout) } else { (Uses::NONE, Layout::Undefined) };
        debug_assert!(from.can_change_on(queue) && after.layout.can_change_on(queue), "resource {resource}");
        let change = Change { resource, wait, flush, hold, reveal: hold, from, to: after.layout };
        self.draft(change, self.after_last(before, queue, segment), high);
        segment
    }

    /// Brings a lasting resource into the layout that its next user expects, and notes how it is left.
    fn leave(&mut self, resource: usize, is_texture: bool, last: &Group, leave: Leave, mut written: Option<usize>) {
        let pass = self.last_pass(last);
        let (queue, segment) = (self.queues[pass], self.segment_of[pass]);
        // Layouts in which the shaders of the compute queue can't read. The others stay, because a change would have to
        // wait for that queue.
        let hides = last.uses.writes() || matches!(last.layout, Layout::DepthRead | Layout::ShadingRate);
        let layout = match leave {
            Leave::ForDisplay => Layout::Common,
            Leave::ForShaders if is_texture && hides => Layout::of(Uses::SHADER_READ, Reach::Both),
            Leave::ForShaders | Leave::AsItIs => last.layout,
        };
        let mut read = [None; 2];
        if layout != last.layout {
            let wait = self.uses_in(last, queue, segment);
            let nothing = Uses::NONE;
            let change =
                Change { resource, wait, flush: wait, hold: nothing, reveal: nothing, from: last.layout, to: layout };
            self.draft(change, self.after_last(last, queue, segment), self.end_of(segment));
            written = Some(segment);
        } else if !last.uses.writes() {
            for link in self.chains.links(last) {
                read[self.queues[link.pass] as usize] = Some(self.segment_of[link.pass]);
            }
        }
        self.plan.departures.push(Departure { resource, layout, written, read });
    }

    /// Puts every draft into a slot, using as few slots as possible, and sorts them into the plan.
    fn fill_slots(&mut self, frame: &Declared) {
        let count = self.plan.order.len() + self.plan.segments.len();
        // Going by the last slot that each can take, the last slot in use serves all that reach back to it.
        sort_by_count(self.drafts.iter().map(|draft| draft.high), count, &mut self.counts, &mut self.indices);
        let mut open = None;
        for &index in &self.indices {
            let draft = &mut self.drafts[index];
            draft.slot = open.filter(|&slot| slot >= draft.low).unwrap_or(draft.high);
            open = Some(draft.slot);
        }
        self.retire(frame);

        // Memory is given up before it is taken over, and neighbours of the same type go into one group.
        let place = |draft: &Draft| {
            let is_texture = frame.resources[draft.change.resource].is_texture;
            4 * draft.slot + 2 * usize::from(!draft.gives_up) + usize::from(draft.gives_up != is_texture)
        };
        sort_by_count(self.drafts.iter().map(place), 4 * count, &mut self.counts, &mut self.indices);
        self.plan.changes.clear();
        self.plan.changes.extend(self.indices.iter().map(|&index| self.drafts[index].change));
        self.plan.slots.clear();
        self.plan.slots.resize(count + 1, 0);
        for draft in &self.drafts {
            self.plan.slots[draft.slot + 1] += 1;
        }
        for slot in 1..=count {
            self.plan.slots[slot] += self.plan.slots[slot - 1];
        }
    }

    /// Makes transient resources give up their memory where the first one that takes a part of it starts.
    fn retire(&mut self, frame: &Declared) {
        // The draft of each resource that gives up its memory, counted from 1.
        self.counts.clear();
        self.counts.resize(frame.resources.len(), 0);
        for index in 0..self.drafts.len() {
            let Draft { slot, change: Change { resource: next, hold, .. }, .. } = self.drafts[index];
            // Only the first barrier of a resource takes memory over.
            if self.drafts[..index].last().is_some_and(|draft| draft.change.resource == next) {
                continue;
            }
            for at in self.occupants_of[next].clone() {
                let resource = self.occupants[at];
                if let Some(known) = self.counts[resource].checked_sub(1) {
                    let known = &mut self.drafts[known];
                    if slot < known.slot {
                        (known.slot, known.change.hold) = (slot, hold);
                    } else if slot == known.slot {
                        known.change.hold |= hold;
                    }
                    continue;
                }
                let last = self.chains.group(self.chains.groups_of(resource).end - 1);
                let pass = self.last_pass(last);
                let queue = self.queues[pass];
                let wait = self.uses_in(last, queue, self.segment_of[pass]);
                // From undefined to undefined is about the memory alone, and every queue can say it.
                let from = if last.layout.can_change_on(queue) { last.layout } else { Layout::Undefined };
                let to = Layout::Undefined;
                let change = Change { resource, wait, flush: wait, hold, reveal: Uses::NONE, from, to };
                self.drafts.push(Draft { change, low: slot, high: slot, slot, gives_up: true });
                self.counts[resource] = self.drafts.len();
            }
        }
    }

    fn note_footprints(&mut self) {
        self.plan.footprints.clear();
        for life in self.lives.iter().flatten() {
            for last in life.last() {
                self.plan.footprints.push(Footprint { bytes: life.bytes(), segment: self.segment_of[last] });
            }
        }
    }

    fn draft(&mut self, change: Change, low: usize, high: usize) {
        self.drafts.push(Draft { change, low, high, slot: 0, gives_up: false });
    }

    /// The segment of the pass that writes the resource, if the group is one.
    fn writer(&self, group: &Group) -> Option<usize> {
        group.uses.writes().then(|| self.segment_of[self.last_pass(group)])
    }

    fn last_pass(&self, group: &Group) -> usize {
        let links = self.chains.links(group);
        links[links.len() - 1].pass
    }

    /// The uses that a group has on one queue within a segment.
    fn uses_in(&self, group: &Group, queue: QueueKind, segment: usize) -> Uses {
        let links = self.chains.links(group).iter();
        let there = links.filter(|link| self.queues[link.pass] == queue && self.segment_of[link.pass] == segment);
        there.fold(Uses::NONE, |all, link| all | link.uses)
    }

    /// The first slot after the last pass of a group on one queue within a segment, or the segment's first slot.
    fn after_last(&self, group: &Group, queue: QueueKind, segment: usize) -> usize {
        let passes = self.chains.links(group).iter().map(|link| link.pass);
        let last = passes.filter(|&pass| self.queues[pass] == queue && self.segment_of[pass] == segment).max();
        last.map_or(self.start_of(segment), |pass| self.slot_of[pass] + 1)
    }

    /// The queue of all passes in a group, if it is the same.
    fn only_queue(&self, group: &Group) -> Option<QueueKind> {
        let links = self.chains.links(group);
        let queue = self.queues[links[0].pass];
        links.iter().all(|link| self.queues[link.pass] == queue).then_some(queue)
    }

    fn start_of(&self, segment: usize) -> usize {
        self.plan.segments[segment].passes.start + segment
    }

    fn end_of(&self, segment: usize) -> usize {
        self.plan.segments[segment].passes.end + segment
    }
}

/// Writes the positions of `keys` in rising order of the keys, which are below `limit`. Equal ones keep their order.
fn sort_by_count(
    keys: impl Iterator<Item = usize> + Clone,
    limit: usize,
    counts: &mut Vec<usize>,
    sorted: &mut Vec<usize>,
) {
    counts.clear();
    counts.resize(limit + 1, 0);
    let mut length = 0;
    for key in keys.clone() {
        counts[key + 1] += 1;
        length += 1;
    }
    for key in 1..=limit {
        counts[key] += counts[key - 1];
    }
    sorted.clear();
    sorted.resize(length, 0);
    for (position, key) in keys.enumerate() {
        sorted[counts[key]] = position;
        counts[key] += 1;
    }
}
