use ke_gpu::{QueueKind, SyncPoint, Uses};

use super::chains::{arrival, serves};
use super::{Conditions, Planner, Segment, overlap};
use crate::declare::{Declared, Origin};

impl Planner {
    /// Moves the passes that asked for it to the compute queue, if they can run there and the direct queue has something
    /// to do meanwhile.
    pub(super) fn choose_queues(&mut self, frame: &Declared, async_compute: bool) {
        let known =
            Uses::COMPUTE_READ | Uses::COMPUTE_WRITE | Uses::COPY_SOURCE | Uses::COPY_DEST | Uses::INDIRECT_ARGS;
        self.queues.clear();
        self.queues.extend(frame.passes.iter().enumerate().map(|(index, pass)| {
            let asks = async_compute && pass.prefers_compute && self.plan.kept[index];
            let can = asks && frame.uses_of(index).iter().all(|used| known.contains(used.uses));
            if can { QueueKind::Compute } else { QueueKind::Direct }
        }));
        if self.queues.contains(&QueueKind::Compute) {
            self.keep_layouts_possible(frame);
            self.keep_only_overlapping(frame);
        }
    }

    /// Takes back passes that would leave a texture in a layout which nobody could change.
    ///
    /// The compute queue can't change some layouts of the direct queue, so another pass has to do it.
    fn keep_layouts_possible(&mut self, frame: &Declared) {
        let direct_only = Uses::DEPTH_READ | Uses::SHADING_RATE;
        for (resource, declared) in frame.resources.iter().enumerate().filter(|(_, declared)| declared.is_texture) {
            // The uses of the group before, and its last pass.
            let mut before: Option<(Uses, usize)> = None;
            for position in self.chains.groups_of(resource) {
                let group = self.chains.group(position);
                let special = group.uses.intersects(direct_only);
                for link in self.chains.links(group) {
                    let possible = match before {
                        None => {
                            let arrives = arrival(&declared.origin, group);
                            serves(arrives, group.uses) || !special && arrives.can_change_on(QueueKind::Compute)
                        }
                        Some((uses, last)) => {
                            let leaves = uses.intersects(direct_only) && group.uses.writes() && group.needs_old;
                            let enters = special && self.queues[last] == QueueKind::Compute;
                            !leaves && !enters
                        }
                    };
                    if !possible {
                        self.queues[link.pass] = QueueKind::Direct;
                    }
                }
                before = self.chains.links(group).last().map(|last| (group.uses, last.pass));
            }
        }
    }

    /// Takes back passes for which the direct queue would only wait.
    fn keep_only_overlapping(&mut self, frame: &Declared) {
        let count = frame.passes.len();
        loop {
            // For each pass, the direct passes that can't run beside it: up to `after`, and from `before` on.
            let (mut after, mut before) = (vec![0; count], vec![count; count]);
            for pass in (0..count).filter(|&pass| self.plan.kept[pass]) {
                after[pass] = self
                    .needed(frame, pass)
                    .map(|needed| if self.queues[needed] == QueueKind::Direct { needed + 1 } else { after[needed] })
                    .max()
                    .unwrap_or(0);
            }
            for pass in (0..count).rev().filter(|&pass| self.plan.kept[pass]) {
                let until = if self.queues[pass] == QueueKind::Direct { pass } else { before[pass] };
                for needed in self.needed(frame, pass) {
                    before[needed] = before[needed].min(until);
                }
            }
            let alone = |pass: usize| {
                let mut beside = after[pass]..before[pass];
                !beside.any(|other| self.plan.kept[other] && self.queues[other] == QueueKind::Direct)
            };
            let lonely: Vec<usize> =
                (0..count).filter(|&pass| self.queues[pass] == QueueKind::Compute && alone(pass)).collect();
            if lonely.is_empty() {
                break;
            }
            for pass in lonely {
                self.queues[pass] = QueueKind::Direct;
            }
        }
    }

    /// The passes that have to be done before `pass` starts.
    fn needed<'a>(&'a self, frame: &'a Declared, pass: usize) -> impl Iterator<Item = usize> + 'a {
        frame.passes[pass].uses.clone().flat_map(move |index| {
            let (group, before) = self.chains.around(frame, index);
            let resource = &frame.resources[frame.uses[index].resource];
            // The first pass that reads a texture changes its layout for all others that read it.
            let changer = before.is_none() && resource.is_texture && arrival(&resource.origin, group) != group.layout;
            let first = self.chains.links(group).iter().take(usize::from(changer));
            let earlier = before.map_or(&[][..], |before| self.chains.links(before));
            earlier.iter().chain(first).map(|link| link.pass).filter(move |&needed| needed < pass)
        })
    }

    /// Makes each pass wait for the passes of the other queue that it needs, unless a wait before it covers them.
    pub(super) fn synchronise(&mut self, frame: &Declared) {
        let count = frame.passes.len();
        for counts in [&mut self.waits, &mut self.seen] {
            counts.clear();
            counts.resize(count, 0);
        }
        self.signals.clear();
        self.signals.resize(count, false);
        if !self.queues.contains(&QueueKind::Compute) {
            return;
        }
        let mut seen = [0; 2];
        for pass in 0..count {
            if !self.plan.kept[pass] {
                continue;
            }
            let queue = self.queues[pass];
            let across = self.needed(frame, pass).filter(|&needed| self.queues[needed] != queue);
            let needed = across.map(|needed| needed + 1).max().unwrap_or(0);
            let seen = &mut seen[queue as usize];
            if needed > *seen {
                *seen = needed;
                self.waits[pass] = needed;
                self.signals[needed - 1] = true;
            }
            self.seen[pass] = *seen;
        }
    }

    /// Makes each pass wait for work of earlier frames on other queues, unless a wait before it covers that.
    pub(super) fn wait_for_older(&mut self, frame: &Declared, conditions: &Conditions<'_>) {
        for values in [&mut self.waits_older, &mut self.seen_older] {
            values.clear();
            values.resize(frame.passes.len(), [0; 3]);
        }
        let mut seen = conditions.seen;
        for pass in 0..frame.passes.len() {
            if !self.plan.kept[pass] {
                continue;
            }
            let queue = self.queues[pass];
            let seen = &mut seen[queue as usize];
            if let Some(awaited) = self.waits[pass].checked_sub(1) {
                raise(seen, &self.seen_older[awaited]);
                // The other queue was done with all older work before it came to that pass.
                seen[self.queues[awaited] as usize] = u64::MAX;
            }
            let mut needed = self.older_work(frame, conditions, pass);
            needed[queue as usize] = 0;
            for (needed, seen) in needed.iter_mut().zip(&mut *seen) {
                if *needed > *seen {
                    *seen = *needed;
                } else {
                    *needed = 0;
                }
            }
            self.waits_older[pass] = needed;
            self.seen_older[pass] = *seen;
        }
    }

    /// The last submissions of earlier frames, by queue, that used something in a way `pass` can't run beside.
    fn older_work(&self, frame: &Declared, conditions: &Conditions<'_>, pass: usize) -> [u64; 3] {
        let mut needed = [0; 3];
        for index in frame.passes[pass].uses.clone() {
            let used = &frame.uses[index];
            let resource = &frame.resources[used.resource];
            match &resource.origin {
                Origin::Lasting { rest, .. } => {
                    raise(&mut needed, &rest.written.map(number));
                    let (group, before) = self.chains.around(frame, index);
                    let changes =
                        before.is_none() && resource.is_texture && arrival(&resource.origin, group) != group.layout;
                    if used.uses.writes() || changes {
                        raise(&mut needed, &rest.read.map(number));
                    }
                }
                Origin::Transient(_) => {
                    let life = self.lives[used.resource].as_ref().filter(|life| life.first == pass);
                    let Some(life) = life else { continue };
                    for older in conditions.older_memory.iter().filter(|older| overlap(&older.bytes, &life.bytes())) {
                        let needed = &mut needed[older.queue as usize];
                        *needed = older.value.max(*needed);
                    }
                }
            }
        }
        needed
    }

    /// Cuts the passes of each queue into submissions: a new one starts where a pass waits, and after a pass that the
    /// other queue waits for.
    pub(super) fn cut_segments(&mut self, frame: &Declared) {
        let count = frame.passes.len();
        self.segment_of.clear();
        self.segment_of.resize(count, usize::MAX);
        let segments = &mut self.plan.segments;
        segments.clear();
        let mut open: [Option<usize>; 2] = [None; 2];
        for pass in (0..count).filter(|&pass| self.plan.kept[pass]) {
            let queue = self.queues[pass];
            let waits = self.waits[pass] > 0 || self.waits_older[pass] != [0; 3];
            let segment = match open[queue as usize] {
                Some(segment) if !waits => segment,
                _ => {
                    let after = self.waits[pass].checked_sub(1).map(|last| self.segment_of[last]);
                    segments.push(Segment { queue, passes: 0..0, after, after_older: self.waits_older[pass] });
                    segments.len() - 1
                }
            };
            self.segment_of[pass] = segment;
            segments[segment].passes.end += 1;
            open[queue as usize] = (!self.signals[pass]).then_some(segment);
        }

        // Until here the ranges only counted.
        let mut start = 0;
        for segment in segments.iter_mut() {
            let length = segment.passes.end;
            segment.passes = start..start;
            start += length;
        }
        self.plan.order.clear();
        self.plan.order.resize(start, 0);
        self.slot_of.clear();
        self.slot_of.resize(count, usize::MAX);
        for pass in (0..count).filter(|&pass| self.plan.kept[pass]) {
            let segment = self.segment_of[pass];
            let position = &mut segments[segment].passes.end;
            self.plan.order[*position] = pass;
            self.slot_of[pass] = *position + segment;
            *position += 1;
        }
    }
}

fn number(point: Option<SyncPoint>) -> u64 {
    point.map_or(0, |point| point.value)
}

/// Raises each value to the other's, if that is higher.
fn raise(values: &mut [u64; 3], to: &[u64; 3]) {
    for (value, to) in values.iter_mut().zip(to) {
        *value = (*value).max(*to);
    }
}
