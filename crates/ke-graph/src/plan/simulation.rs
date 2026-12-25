//! A GPU that exists on paper. It knows the rules of Direct3D's barriers and finds the places where a plan breaks one, in
//! whatever order the two queues happen to run. It shares no logic with the planner.

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use ke_gpu::{Layout, QueueKind, Reach, Rest, SyncPoint, Uses};

use super::{Change, Conditions, OlderUse, Plan, Planner, overlap};
use crate::declare::{Declared, Origin};

/// Kinds of work that barriers tell apart.
const KINDS: usize = 7;

/// The kinds of work that `uses` stand for, as bits.
fn works(uses: Uses) -> u8 {
    let kinds: [Uses; KINDS] = [
        Uses::GEOMETRY_READ | Uses::GEOMETRY_WRITE,
        Uses::PIXEL_READ | Uses::PIXEL_WRITE | Uses::SHADING_RATE,
        Uses::COMPUTE_READ | Uses::COMPUTE_WRITE,
        Uses::DEPTH_READ | Uses::DEPTH_WRITE,
        Uses::COPY_SOURCE | Uses::COPY_DEST,
        Uses::INDIRECT_ARGS,
        Uses::RENDER_TARGET,
    ];
    kinds.iter().enumerate().filter(|(_, kind)| uses.intersects(**kind)).fold(0, |bits, (kind, _)| bits | 1 << kind)
}

fn kinds_in(bits: u8) -> impl Iterator<Item = usize> {
    (0..KINDS).filter(move |kind| bits & 1 << kind != 0)
}

/// What a queue can do at all.
fn knows(queue: QueueKind, uses: Uses) -> bool {
    let compute = Uses::COMPUTE_READ | Uses::COMPUTE_WRITE | Uses::COPY_SOURCE | Uses::COPY_DEST | Uses::INDIRECT_ARGS;
    queue == QueueKind::Direct || compute.contains(uses)
}

/// What Direct3D allows with a texture in a layout. From the table "Layout Access Compatibility" of its specification.
fn allows(layout: Layout, uses: Uses, queue: QueueKind) -> bool {
    let reads = Uses::SHADER_READ | Uses::COPY_SOURCE;
    let direct_reads = reads | Uses::DEPTH_READ | Uses::SHADING_RATE;
    let direct = queue == QueueKind::Direct;
    let reaches = |reach| match reach {
        Reach::Direct => direct,
        Reach::Compute => !direct,
        Reach::Both => true,
    };
    let (allowed, there) = match layout {
        Layout::Undefined => (Uses::NONE, true),
        Layout::Common => (reads | Uses::COPY_DEST, true),
        Layout::RenderTarget => (Uses::RENDER_TARGET, direct),
        Layout::DepthWrite => (Uses::DEPTH_WRITE | Uses::DEPTH_READ, direct),
        Layout::DepthRead => (Uses::DEPTH_READ, direct),
        Layout::ShadingRate => (Uses::SHADING_RATE, direct),
        Layout::ShaderRead(reach) => (Uses::SHADER_READ, reaches(reach)),
        Layout::ShaderWrite(reach) => (Uses::SHADER_WRITE, reaches(reach)),
        Layout::CopySource(reach) => (Uses::COPY_SOURCE, reaches(reach)),
        Layout::CopyDest(reach) => (Uses::COPY_DEST, reaches(reach)),
        Layout::AnyRead(Reach::Direct) => (direct_reads, direct),
        Layout::AnyRead(reach) => (reads, reaches(reach)),
        Layout::DirectReadShared => (if direct { direct_reads } else { reads }, true),
    };
    there && allowed.contains(uses)
}

/// Whether a barrier on this queue may name the layout. From "Command Queue Layout Compatibility".
fn may_name(layout: Layout, queue: QueueKind) -> bool {
    match layout {
        Layout::Undefined | Layout::Common => true,
        Layout::ShaderRead(reach)
        | Layout::ShaderWrite(reach)
        | Layout::CopySource(reach)
        | Layout::CopyDest(reach)
        | Layout::AnyRead(reach) => reach == Reach::Both || (reach == Reach::Direct) == (queue == QueueKind::Direct),
        _ => queue == QueueKind::Direct,
    }
}

/// A resource in memory. One that lasts keeps its number over all frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Object {
    Transient { frame: usize, resource: usize },
    Lasting(usize),
}

/// Where something happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Place {
    submission: usize,
    /// Position of the pass, or of the pass after the barrier.
    step: usize,
    /// Position among the barriers before the pass. The pass comes after all of them.
    order: usize,
}

#[derive(Clone, Copy, Debug)]
struct Access {
    place: Place,
    queue: QueueKind,
    uses: Uses,
    needs_old: bool,
    /// The frame and the pass, which say what the program meant to happen first.
    turn: (usize, usize),
}

#[derive(Clone, Copy, Debug)]
struct Barrier {
    place: Place,
    queue: QueueKind,
    change: Change,
}

/// All that happened to an object.
#[derive(Debug, Default)]
struct History {
    is_texture: bool,
    bytes: Option<Range<u64>>,
    accesses: Vec<Access>,
    barriers: Vec<Barrier>,
}

struct Submission {
    /// The submissions it waits for itself, the last one of its queue among them.
    waits: Vec<usize>,
    /// The submissions that were over before the program started its frame.
    finished: Vec<usize>,
    /// The kinds of work in each step before it that are over: for work of each kind that starts at a step.
    before_work: Vec<[Vec<u8>; KINDS]>,
    /// The same for each barrier.
    before_barrier: Vec<Vec<Vec<u8>>>,
}

/// Runs plans one after the other and remembers what happens to every object.
#[derive(Default)]
pub(super) struct Gpu {
    planner: Planner,
    submissions: Vec<Submission>,
    /// For each submission, whether each one before it is certainly over when it starts.
    over: Vec<Vec<bool>>,
    /// The submission behind every number on each queue's timeline.
    timelines: [Vec<usize>; 2],
    objects: HashMap<Object, History>,
    older_memory: Vec<OlderUse>,
    /// What each queue has waited for, by number.
    seen: [[u64; 3]; 2],
    /// Where the timelines stood after each frame.
    ends: Vec<[u64; 3]>,
}

impl Gpu {
    /// Plans a frame, runs it, and updates how it leaves the lasting resources. `numbers` gives those among the frame's
    /// resources the number under which they last.
    pub(super) fn run(
        &mut self,
        frame: &Declared,
        numbers: &[Option<usize>],
        rests: &mut [Rest],
        async_compute: bool,
    ) -> &Plan {
        // Like the real graph, a frame only starts when the third one before it is over.
        let turn = self.ends.len();
        let finished = turn.checked_sub(3).map_or([0; 3], |old| self.ends[old]);
        self.older_memory.retain(|older| older.value > finished[older.queue as usize]);
        for seen in &mut self.seen {
            raise(seen, finished);
        }
        let conditions = Conditions { async_compute, seen: self.seen, older_memory: &self.older_memory };
        if let Err(error) = self.planner.plan(frame, &conditions) {
            panic!("the frame is valid: {error}\n{frame:#?}");
        }
        let plan = self.planner.current();
        let object = |resource: usize| match numbers[resource] {
            Some(number) => Object::Lasting(number),
            None => Object::Transient { frame: turn, resource },
        };

        let first = self.submissions.len();
        let mut values = Vec::new();
        let mut seen_at: Vec<[u64; 3]> = Vec::new();
        for (index, segment) in plan.segments.iter().enumerate() {
            let submission = first + index;
            let mut waits: Vec<usize> = self.timelines[segment.queue as usize].last().copied().into_iter().collect();
            waits.extend(segment.after.map(|after| first + after));
            let older = segment.after_older.iter().enumerate().filter(|(_, value)| **value > 0);
            waits.extend(older.map(|(queue, &value)| self.timelines[queue][value as usize - 1]));
            assert!(waits.iter().all(|&wait| wait < submission), "a wait for a later submission never ends");
            let last = self.timelines.iter().zip(finished).filter(|(_, value)| *value > 0);
            let finished = last.map(|(timeline, value)| timeline[value as usize - 1]).collect();

            let mut barriers = Vec::new();
            for (step, position) in (segment.passes.start..=segment.passes.end).enumerate() {
                let changes = plan.before(index, position);
                for (order, &change) in changes.iter().enumerate() {
                    let barrier = Barrier { place: Place { submission, step, order }, queue: segment.queue, change };
                    self.objects.entry(object(change.resource)).or_default().barriers.push(barrier);
                }
                barriers.push(changes);
                if position == segment.passes.end {
                    break;
                }
                let pass = plan.order[position];
                for used in frame.uses_of(pass) {
                    self.objects.entry(object(used.resource)).or_default().accesses.push(Access {
                        place: Place { submission, step, order: usize::MAX },
                        queue: segment.queue,
                        uses: used.uses,
                        needs_old: used.needs_old,
                        turn: (turn, pass),
                    });
                }
            }
            let (before_work, before_barrier) = order_within(&barriers);
            self.submissions.push(Submission { waits, finished, before_work, before_barrier });
            self.timelines[segment.queue as usize].push(submission);
            values.push(self.timelines[segment.queue as usize].len() as u64);
            let seen = &mut self.seen[segment.queue as usize];
            raise(seen, segment.after_older);
            if let Some(after) = segment.after {
                raise(seen, seen_at[after]);
                let known = &mut seen[plan.segments[after].queue as usize];
                *known = values[after].max(*known);
            }
            seen_at.push(*seen);
        }
        self.over = self.closure(None);

        for (resource, declared) in frame.resources.iter().enumerate() {
            let Some(history) = self.objects.get_mut(&object(resource)) else { continue };
            history.is_texture = declared.is_texture;
            if let (Origin::Transient(need), Some(offset)) = (declared.origin, plan.offsets[resource]) {
                assert!(offset.is_multiple_of(need.align) && offset + need.size <= plan.memory);
                history.bytes = Some(offset..offset + need.size);
            }
        }
        for departure in &plan.departures {
            let rest = &mut rests[numbers[departure.resource].expect("only lasting resources leave the frame")];
            let point = |segment: usize| SyncPoint { queue: plan.segments[segment].queue, value: values[segment] };
            if let Some(point) = departure.written.map(point) {
                *rest = Rest { filled: true, ..Rest::default() };
                rest.written[point.queue as usize] = Some(point);
            }
            for point in departure.read.iter().flatten().copied().map(point) {
                rest.read[point.queue as usize] = Some(point);
            }
            rest.layout = departure.layout;
        }
        self.older_memory.extend(plan.footprints.iter().map(|footprint| OlderUse {
            bytes: footprint.bytes.clone(),
            queue: plan.segments[footprint.segment].queue,
            value: values[footprint.segment],
        }));
        self.ends.push([self.timelines[0].len() as u64, self.timelines[1].len() as u64, 0]);
        self.planner.current()
    }

    /// Which submissions are over when each one starts, if wait number `without.1` of submission `without.0` were gone.
    fn closure(&self, without: Option<(usize, usize)>) -> Vec<Vec<bool>> {
        let mut over: Vec<Vec<bool>> = Vec::with_capacity(self.submissions.len());
        for (index, submission) in self.submissions.iter().enumerate() {
            let mut mine = vec![false; index];
            for (number, &wait) in submission.waits.iter().chain(&submission.finished).enumerate() {
                if without != Some((index, number)) {
                    mine[wait] = true;
                    for (mine, theirs) in mine.iter_mut().zip(&over[wait]) {
                        *mine |= theirs;
                    }
                }
            }
            over.push(mine);
        }
        over
    }

    /// Everything that is wrong with what ran so far.
    pub(super) fn hazards(&self) -> BTreeSet<String> {
        let mut found = BTreeSet::new();
        for (object, history) in &self.objects {
            let mut accesses = history.accesses.clone();
            accesses.sort_by_key(|access| access.turn);
            let mut barriers = history.barriers.clone();
            barriers.sort_by_key(|barrier| barrier.place);
            let mut report = |text: String| found.insert(format!("{object:?}: {text}"));
            self.check_accesses(&accesses, &barriers, &mut report);
            self.check_barriers(history.is_texture, &accesses, &barriers, &mut report);
            if history.is_texture {
                self.check_layouts(&accesses, &barriers, &mut report);
            }
        }
        for (first, second) in self.neighbours() {
            let mut report = |text: String| found.insert(format!("shared memory: {text}"));
            self.check_turns(first, second, &mut report);
        }
        found
    }

    /// Uses that exclude each other happen in the order of the program, and see each other's results.
    fn check_accesses(&self, accesses: &[Access], barriers: &[Barrier], report: &mut dyn FnMut(String) -> bool) {
        for (index, second) in accesses.iter().enumerate() {
            for first in accesses[..index].iter().filter(|first| exclude(first, second)) {
                if !self.is_over(first, second) {
                    report(format!("{second:?} doesn't wait for {first:?}"));
                }
            }
            // Within a submission, results have to be made visible.
            let writer = accesses[..index].iter().rfind(|first| first.uses.writes());
            let writer = writer.filter(|first| first.place.submission == second.place.submission);
            if let Some(first) = writer.filter(|first| exclude(first, second)) {
                let between = || barriers.iter().filter(|b| first.place < b.place && b.place < second.place);
                // A write that starts over doesn't need the results, only the end of the work.
                let flushed = !second.needs_old || between().any(|barrier| barrier.change.flush.contains(first.uses));
                let revealed = between().next_back().is_some_and(|barrier| barrier.change.reveal.contains(second.uses));
                if !flushed || !revealed {
                    report(format!("{second:?} may not see what {first:?} wrote"));
                }
            }
        }
    }

    /// A barrier never runs beside a use of its resource or another barrier for it, and only says what its queue knows.
    fn check_barriers(
        &self,
        is_texture: bool,
        accesses: &[Access],
        barriers: &[Barrier],
        report: &mut dyn FnMut(String) -> bool,
    ) {
        for (index, barrier) in barriers.iter().enumerate() {
            let Barrier { place, queue, change } = barrier;
            let sides = change.wait | change.flush | change.hold | change.reveal;
            if !may_name(change.from, *queue) || !may_name(change.to, *queue) || !knows(*queue, sides) {
                report(format!("the {queue:?} queue can't do {change:?}"));
            }
            if !is_texture && (change.from, change.to) != (Layout::Undefined, Layout::Undefined) {
                report(format!("a buffer has no layout, {change:?}"));
            }
            for access in accesses {
                let same = access.place.submission == place.submission;
                let fine = match access.place < *place {
                    true if same => self.waits_for(barrier, access),
                    false if same => self.holds_back(barrier, access),
                    true => self.over[place.submission][access.place.submission],
                    false => self.over[access.place.submission][place.submission],
                };
                if !fine {
                    report(format!("{barrier:?} and {access:?} at once"));
                }
            }
            if let Some(last) = index.checked_sub(1).map(|index| &barriers[index]) {
                if last.place.submission != place.submission {
                    if !self.over[place.submission][last.place.submission] {
                        report(format!("{barrier:?} and {last:?} at once"));
                    }
                } else if last.change.hold.is_empty() || !change.wait.contains(last.change.hold) {
                    report(format!("{barrier:?} has to wait for all that {last:?} holds back"));
                }
            }
        }
    }

    /// Every use finds a layout that allows it, and every barrier starts from the layout that is there.
    fn check_layouts(&self, accesses: &[Access], barriers: &[Barrier], report: &mut dyn FnMut(String) -> bool) {
        let mut layout = Layout::Undefined;
        for barrier in barriers {
            let Change { from, to, flush, reveal, .. } = barrier.change;
            if (from, to) == (Layout::Undefined, Layout::Undefined) {
                // About the memory alone.
                continue;
            }
            if from != layout && from != Layout::Undefined {
                report(format!("it is in {layout:?} when {barrier:?} starts"));
            }
            if !allows(from, flush, barrier.queue) || !allows(to, reveal, barrier.queue) {
                report(format!("the layouts don't allow the uses in {barrier:?}"));
            }
            if from == Layout::Undefined {
                let next = accesses.iter().filter(|access| access.place > barrier.place).min_by_key(|next| next.turn);
                if let Some(next) = next.filter(|next| next.needs_old) {
                    report(format!("{barrier:?} throws away what {next:?} needs"));
                }
            }
            layout = to;
        }
        for access in accesses {
            let last = barriers.iter().rfind(|barrier| barrier.place < access.place);
            let layout = last.map_or(Layout::Undefined, |last| last.change.to);
            if !allows(layout, access.uses, access.queue) {
                report(format!("it is in {layout:?} for {access:?}"));
            }
        }
    }

    /// Two objects that share memory, in the order of the program.
    fn neighbours(&self) -> Vec<(&History, &History)> {
        let placed: Vec<&History> = self.objects.values().filter(|history| history.bytes.is_some()).collect();
        let start = |history: &History| history.accesses.iter().map(|access| access.turn).min();
        let mut pairs = Vec::new();
        for (index, a) in placed.iter().enumerate() {
            for b in &placed[..index] {
                if let (Some(a_bytes), Some(b_bytes)) = (&a.bytes, &b.bytes)
                    && overlap(a_bytes, b_bytes)
                {
                    pairs.push(if start(a) < start(b) { (*a, *b) } else { (*b, *a) });
                }
            }
        }
        pairs
    }

    /// One object is done before another one uses its memory, and the caches forget it first.
    fn check_turns(&self, first: &History, second: &History, report: &mut dyn FnMut(String) -> bool) {
        for early in &first.accesses {
            for late in &second.accesses {
                if !self.is_over(early, late) {
                    report(format!("{late:?} doesn't wait for {early:?}"));
                }
            }
        }
        let start = second.barriers.iter().map(|taken| taken.place);
        let start = start.chain(second.accesses.iter().map(|access| access.place)).min();
        let end = first.accesses.iter().map(|access| access.place).max();
        if start.map(|start| start.submission) == end.map(|end| end.submission) {
            let gives_up = |change: &Change| change.reveal.is_empty() && change.to == Layout::Undefined;
            if !first.barriers.iter().any(|barrier| gives_up(&barrier.change) && Some(barrier.place) < start) {
                report(format!("{:?} never gives it up before {start:?}", first.accesses));
            }
        }
    }

    /// Whether `first` is certainly over when `second` starts.
    fn is_over(&self, first: &Access, second: &Access) -> bool {
        let (a, b) = (first.place, second.place);
        if a.submission != b.submission {
            return a.submission < b.submission && self.over[b.submission][a.submission];
        }
        let work = works(first.uses);
        let before = &self.submissions[b.submission].before_work[b.step];
        a.step < b.step && kinds_in(works(second.uses)).all(|kind| before[kind][a.step] & work == work)
    }

    /// Whether the barrier starts after `access`, which comes before it in the same submission.
    fn waits_for(&self, barrier: &Barrier, access: &Access) -> bool {
        let Place { submission, step, order } = barrier.place;
        let work = works(access.uses);
        self.submissions[submission].before_barrier[step][order][access.place.step] & work == work
    }

    /// Whether `access`, which comes after the barrier in the same submission, starts after it.
    fn holds_back(&self, barrier: &Barrier, access: &Access) -> bool {
        let mut held = works(barrier.change.hold);
        let in_between = |later: &&Barrier| {
            later.place.submission == barrier.place.submission
                && barrier.place < later.place
                && later.place < access.place
        };
        let mut later: Vec<&Barrier> =
            self.objects.values().flat_map(|history| &history.barriers).filter(in_between).collect();
        later.sort_by_key(|later| later.place);
        for next in later {
            if works(next.change.wait) & held != 0 {
                held |= works(next.change.hold);
            }
        }
        held & works(access.uses) == works(access.uses)
    }

    /// Waits between the queues that could be left out without any harm.
    pub(super) fn needless_waits(&self) -> Vec<String> {
        let mut pairs = BTreeSet::new();
        for history in self.objects.values() {
            for (index, second) in history.accesses.iter().enumerate() {
                let earlier = history.accesses[..index].iter().chain(&history.accesses[index + 1..]);
                let first = earlier.filter(|first| first.turn < second.turn && exclude(first, second));
                pairs.extend(first.map(|first| (first.place.submission, second.place.submission)));
                for barrier in &history.barriers {
                    let (a, b) = (barrier.place.submission, second.place.submission);
                    pairs.insert((a.min(b), a.max(b)));
                }
            }
        }
        for (first, second) in self.neighbours() {
            let starts: Vec<usize> = second.accesses.iter().map(|access| access.place.submission).collect();
            let ends = first.accesses.iter().map(|access| access.place.submission);
            pairs.extend(ends.flat_map(|end| starts.iter().map(move |&start| (end, start))));
        }
        let mut needless = Vec::new();
        for (index, submission) in self.submissions.iter().enumerate() {
            for (number, wait) in submission.waits.iter().enumerate() {
                let is_own_queue = self.timelines.iter().any(|line| line.contains(&index) && line.contains(wait));
                if is_own_queue {
                    continue;
                }
                let over = self.closure(Some((index, number)));
                if pairs.iter().all(|&(first, second)| first == second || over[second][first]) {
                    needless.push(format!("submission {index} waits for {wait} without need"));
                }
            }
        }
        needless
    }
}

fn raise(values: &mut [u64; 3], to: [u64; 3]) {
    *values = std::array::from_fn(|queue| values[queue].max(to[queue]));
}

/// Whether two uses of a resource must not happen at the same time. Draws into the same target keep their order.
fn exclude(first: &Access, second: &Access) -> bool {
    let drawn = Uses::RENDER_TARGET | Uses::DEPTH_WRITE;
    let in_order_anyway = drawn.contains(first.uses) && first.uses == second.uses;
    let same = first.place.submission == second.place.submission;
    (first.uses.writes() || second.uses.writes()) && !(in_order_anyway && same)
}

type WorkBefore = (Vec<[Vec<u8>; KINDS]>, Vec<Vec<Vec<u8>>>);

/// What is over when work of each kind starts at each step of a submission, and when each barrier starts.
fn order_within(barriers: &[&[Change]]) -> WorkBefore {
    let mut held: [Vec<u8>; KINDS] = std::array::from_fn(|_| vec![0; barriers.len()]);
    let (mut before_work, mut before_barrier) = (Vec::new(), Vec::new());
    for (step, changes) in barriers.iter().enumerate() {
        let mut before = Vec::new();
        for change in *changes {
            // It waits for work of some kinds in every step so far, and with that for all that this work waited for.
            let mut over = vec![0_u8; barriers.len()];
            for kind in kinds_in(works(change.wait)) {
                for (earlier, over) in over.iter_mut().enumerate().take(step) {
                    *over |= 1 << kind | held[kind][earlier];
                }
            }
            for kind in kinds_in(works(change.hold)) {
                for (held, over) in held[kind].iter_mut().zip(&over) {
                    *held |= over;
                }
            }
            before.push(over);
        }
        before_barrier.push(before);
        before_work.push(held.clone());
    }
    (before_work, before_barrier)
}
