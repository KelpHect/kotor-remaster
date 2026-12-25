use std::fmt::Write as _;
use std::ops::Range;
use std::time::{Duration, Instant};

use ke_gpu::{
    Attachment, CommandList, DepthAttachment, Device, QueueKind, RecordedList, Timestamps, Transition, UploadSlice,
};
use ke_jobs::Workers;

use crate::declare::Declared;
use crate::frame::{PassWork, Work};
use crate::plan::{Change, Plan};
use crate::pool::{Bound, Object};
use crate::{Commands, GraphError, Name};

/// What the command lists of a frame have in common while they are recorded.
#[derive(Debug)]
pub(crate) struct Recording<'a> {
    pub(crate) device: &'a Device,
    pub(crate) declared: &'a Declared,
    pub(crate) plan: &'a Plan,
    /// The real resources, in the order of the declared ones. `None` for those that no pass uses.
    pub(crate) bound: &'a [Option<Bound>],
    pub(crate) constants: Option<&'a UploadSlice>,
    /// For the direct and the compute queue: two moments for each pass, in the order of the plan.
    pub(crate) stamps: &'a [Timestamps],
}

/// Passes that go into one command list.
struct Batch<'a, 'f> {
    segment: usize,
    /// Their part of the plan's order.
    positions: Range<usize>,
    work: &'a mut [PassWork<'f>],
    times: &'a mut [(Name, QueueKind, Duration)],
    list: Option<Result<RecordedList, GraphError>>,
}

/// Fewer passes than this aren't worth a command list of their own.
const FEWEST: usize = 4;

/// Records all passes, on several threads at once, and returns the lists of each segment in the order of the passes.
///
/// `times` receives the name, queue and recording time of each pass, in the order of the plan.
pub(crate) fn record(
    recording: &Recording<'_>,
    passes: Vec<PassWork<'_>>,
    workers: &Workers,
    times: &mut Vec<(Name, QueueKind, Duration)>,
) -> Result<Vec<Vec<RecordedList>>, GraphError> {
    let Recording { declared, plan, .. } = recording;
    let mut passes: Vec<Option<PassWork<'_>>> = passes.into_iter().map(Some).collect();
    let mut work: Vec<PassWork<'_>> = Vec::with_capacity(plan.order.len());
    for segment in &plan.segments {
        for &pass in &plan.order[segment.passes.clone()] {
            work.extend(passes[pass].take());
            times.push((declared.passes[pass].name, segment.queue, Duration::ZERO));
        }
    }

    // How the passes are divided depends on their number alone, never on how long something took.
    let share = plan.order.len().div_ceil(workers.width()).max(FEWEST);
    let mut batches = Vec::new();
    let (mut work, mut times) = (work.as_mut_slice(), times.as_mut_slice());
    for (index, segment) in plan.segments.iter().enumerate() {
        for start in segment.passes.clone().step_by(share) {
            let positions = start..segment.passes.end.min(start + share);
            let (these, others) = std::mem::take(&mut work).split_at_mut(positions.len());
            let (these_times, other_times) = std::mem::take(&mut times).split_at_mut(positions.len());
            (work, times) = (others, other_times);
            batches.push(Batch { segment: index, positions, work: these, times: these_times, list: None });
        }
    }
    workers.for_each(&mut batches, |batch| batch.list = Some(record_batch(recording, batch)));

    let mut lists: Vec<Vec<RecordedList>> = plan.segments.iter().map(|_| Vec::new()).collect();
    for batch in batches {
        if let Some(list) = batch.list {
            lists[batch.segment].push(list?);
        }
    }
    Ok(lists)
}

fn record_batch(recording: &Recording<'_>, batch: &mut Batch<'_, '_>) -> Result<RecordedList, GraphError> {
    let Recording { device, declared, plan, constants, stamps, .. } = recording;
    let segment = &plan.segments[batch.segment];
    let stamps = &stamps[segment.queue as usize];
    let mut list = device.command_list(segment.queue)?;
    if let Some(constants) = constants {
        list.set_frame_constants(constants);
    }
    let mut name = String::new();
    for (index, position) in batch.positions.clone().enumerate() {
        let pass = plan.order[position];
        change(recording, &mut list, plan.before(batch.segment, position));
        let started = Instant::now();
        name.clear();
        let _ = write!(name, "{}", declared.passes[pass].name);
        list.begin_event(&name);
        list.timestamp(stamps, 2 * position as u32);
        record_pass(recording, &mut list, pass, std::mem::take(&mut batch.work[index]))?;
        list.timestamp(stamps, 2 * position as u32 + 1);
        list.end_event();
        batch.times[index].2 = started.elapsed();
    }
    if batch.positions.end == segment.passes.end {
        change(recording, &mut list, plan.at_end(batch.segment));
        list.collect_timestamps(stamps, 2 * segment.passes.start as u32..2 * segment.passes.end as u32);
    }
    Ok(list.finish()?)
}

fn record_pass(
    recording: &Recording<'_>,
    list: &mut CommandList,
    pass: usize,
    work: PassWork<'_>,
) -> Result<(), GraphError> {
    let texture = |resource: usize| match &recording.bound[resource] {
        Some(Bound { object: Object::Texture(texture), .. }) => Some(texture),
        _ => None,
    };
    let colors = work.colors.iter().flatten();
    let colors: Vec<Attachment<'_>> =
        colors.filter_map(|&(resource, load)| Some(Attachment { texture: texture(resource)?, load })).collect();
    let depth = work.depth.and_then(|depth| {
        Some(DepthAttachment { texture: texture(depth.resource)?, load: depth.load, writes: depth.writes })
    });
    if !colors.is_empty() || depth.is_some() {
        list.begin_drawing(&colors, depth);
    }
    if let Some(constants) = &work.constants {
        list.set_pass_constants(constants);
    }
    let mut commands = Commands::new(list, recording, pass);
    match work.work {
        Work::None => {}
        Work::Dispatch { pipeline, push, groups } => {
            commands.pipeline(&pipeline);
            commands.push_bytes(&push);
            commands.dispatch(groups);
        }
        Work::Fullscreen { pipeline, push } => {
            commands.pipeline(&pipeline);
            commands.push_bytes(&push);
            commands.dispatch_mesh([1, 1, 1]);
        }
        Work::Record(record) => record(&mut commands),
    }
    commands.finish()
}

fn change(recording: &Recording<'_>, list: &mut CommandList, changes: &[Change]) {
    if changes.is_empty() {
        return;
    }
    list.transitions(changes.iter().filter_map(|change| {
        let Change { resource, wait, flush, hold, reveal, from, to } = *change;
        let resource = recording.bound[resource].as_ref()?.object.resource();
        Some(Transition { resource, wait, flush, hold, reveal, from, to })
    }));
}
