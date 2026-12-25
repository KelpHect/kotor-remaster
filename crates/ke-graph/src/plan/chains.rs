use std::ops::Range;

use ke_gpu::{Layout, QueueKind, Reach, Uses};

use crate::declare::{Declared, Origin};

/// The uses of each resource by the passes that run, in the order of the passes.
#[derive(Debug, Default)]
pub(super) struct Chains {
    links: Vec<Link>,
    groups: Vec<Group>,
    /// The first group of each resource, and the end of the last one's.
    first_group: Vec<usize>,
    /// The group of each entry of [`Declared::uses`]. Meaningless for passes that don't run.
    group_of: Vec<usize>,
}

/// One use of a resource.
#[derive(Clone, Copy, Debug)]
pub(super) struct Link {
    pub(super) pass: usize,
    pub(super) uses: Uses,
    /// Position in [`Declared::uses`].
    index: usize,
}

/// Uses that need no order among themselves: one write, or all reads between two writes.
#[derive(Clone, Debug)]
pub(super) struct Group {
    links: Range<usize>,
    /// The uses of all links.
    pub(super) uses: Uses,
    /// Whether the content from before matters.
    pub(super) needs_old: bool,
    /// The layout that a texture has meanwhile.
    pub(super) layout: Layout,
}

impl Chains {
    pub(super) fn build(&mut self, frame: &Declared, kept: &[bool], ends: &mut Vec<usize>) {
        let running = || (0..frame.passes.len()).filter(|&pass| kept[pass]);
        // Sorts the uses by resource: counts them, then puts each into the next free place of its resource.
        ends.clear();
        ends.resize(frame.resources.len() + 1, 0);
        for used in running().flat_map(|pass| frame.uses_of(pass)) {
            ends[used.resource + 1] += 1;
        }
        for resource in 1..ends.len() {
            ends[resource] += ends[resource - 1];
        }
        self.links.clear();
        self.links.resize(ends[frame.resources.len()], Link { pass: 0, uses: Uses::NONE, index: 0 });
        for pass in running() {
            for index in frame.passes[pass].uses.clone() {
                let used = &frame.uses[index];
                self.links[ends[used.resource]] = Link { pass, uses: used.uses, index };
                ends[used.resource] += 1;
            }
        }

        self.groups.clear();
        self.first_group.clear();
        self.group_of.clear();
        self.group_of.resize(frame.uses.len(), usize::MAX);
        let mut start = 0;
        for &end in &ends[..frame.resources.len()] {
            let first = self.groups.len();
            self.first_group.push(first);
            for at in start..end {
                let Link { uses, index, .. } = self.links[at];
                match self.groups[first..].last_mut() {
                    Some(group) if !uses.writes() && !group.uses.writes() => {
                        group.links.end += 1;
                        group.uses |= uses;
                    }
                    _ => {
                        let needs_old = frame.uses[index].needs_old;
                        self.groups.push(Group { links: at..at + 1, uses, needs_old, layout: Layout::Undefined });
                    }
                }
                self.group_of[index] = self.groups.len() - 1;
            }
            start = end;
        }
        self.first_group.push(self.groups.len());
    }

    /// Picks the layout of every group. Textures that only one kind of queue uses get a layout made for it.
    pub(super) fn choose_layouts(&mut self, frame: &Declared, queues: &[QueueKind]) {
        for (resource, declared) in frame.resources.iter().enumerate() {
            if !declared.is_texture {
                continue;
            }
            let groups = self.groups_of(resource);
            let mut on = [false; 2];
            for link in self.groups[groups.clone()].iter().flat_map(|group| self.links(group)) {
                on[queues[link.pass] as usize] = true;
            }
            // The next frame may use a lasting texture on the other queue.
            let reach = match (matches!(declared.origin, Origin::Lasting { .. }), on) {
                (false, [true, false]) => Reach::Direct,
                (false, [false, true]) => Reach::Compute,
                _ => Reach::Both,
            };
            let start = groups.start;
            for group in &mut self.groups[groups.clone()] {
                group.layout = Layout::of(group.uses, reach);
            }
            if !groups.is_empty() {
                let first = &mut self.groups[start];
                let arrives = arrival(&declared.origin, first);
                if serves(arrives, first.uses) {
                    first.layout = arrives;
                }
            }
        }
    }

    /// All uses of a resource, in the order of the passes.
    pub(super) fn links_of(&self, resource: usize) -> &[Link] {
        let groups = &self.groups[self.groups_of(resource)];
        match groups {
            [] => &[],
            [first, .., last] => &self.links[first.links.start..last.links.end],
            [only] => self.links(only),
        }
    }

    /// The groups of a resource as positions for [`group`](Self::group).
    pub(super) fn groups_of(&self, resource: usize) -> Range<usize> {
        self.first_group[resource]..self.first_group[resource + 1]
    }

    pub(super) fn group(&self, position: usize) -> &Group {
        &self.groups[position]
    }

    /// The uses in a group, in the order of the passes.
    pub(super) fn links(&self, group: &Group) -> &[Link] {
        &self.links[group.links.clone()]
    }

    /// The group of an entry of [`Declared::uses`], and the one before it if the resource has one.
    pub(super) fn around(&self, frame: &Declared, index: usize) -> (&Group, Option<&Group>) {
        let position = self.group_of[index];
        let is_first = position == self.first_group[frame.uses[index].resource];
        (&self.groups[position], (!is_first).then(|| &self.groups[position - 1]))
    }
}

/// Whether a layout made for a mix of reads also does for these, without a change.
pub(super) fn serves(layout: Layout, uses: Uses) -> bool {
    match layout {
        Layout::AnyRead(Reach::Both) => (Uses::SHADER_READ | Uses::COPY_SOURCE).contains(uses),
        Layout::DirectReadShared => !uses.writes(),
        _ => false,
    }
}

/// The layout a texture has when its first group of the frame starts.
pub(super) fn arrival(origin: &Origin, first: &Group) -> Layout {
    match origin {
        Origin::Lasting { rest, .. } if first.needs_old => rest.layout,
        Origin::Lasting { .. } | Origin::Transient(_) => Layout::Undefined,
    }
}
