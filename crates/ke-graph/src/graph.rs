use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use ke_gpu::{
    Device, Format, Pipeline, QueueKind, RecordedList, Rest, SyncPoint, TextureUsage, Timestamps, UploadRing, Uses,
    View, ViewIndex, ViewSlots,
};
use ke_jobs::Workers;

use crate::declare::{Declared, Leave, Origin};
use crate::frame::{PassWork, Source};
use crate::plan::{Conditions, OlderUse, Planner};
use crate::pool::{Bound, Object, Pool, TransientDesc};
use crate::record::{Recording, record};
use crate::reload::Reload;
use crate::{Frame, FrameSize, GraphError, Name, Shape};

/// Draws frames: takes the passes of each one, works out in what order and with which barriers they run, and sends them to
/// the GPU.
///
/// One graph serves the whole program. It keeps the shared memory of transient resources and all working memory from one
/// frame to the next.
#[derive(Debug)]
pub struct Graph {
    pub(crate) device: Device,
    pub(crate) uploads: UploadRing,
    pub(crate) declared: Declared,
    /// What the resources of the frame are, in the order of `declared.resources`.
    pub(crate) sources: Vec<Source>,
    /// The views that shaders of the frame look through, by their place in the slot's `views`.
    requests: Vec<(usize, ViewKind)>,
    /// The places of the views that most resources have, one to read and one to write, counted from 1.
    places: Vec<[usize; 2]>,
    pub(crate) slots: [Slot; FRAMES],
    /// The copies to the CPU that wait to hear when this frame is done.
    pub(crate) captures: Vec<Arc<OnceLock<SyncPoint>>>,
    /// Counts the frames that went to the GPU.
    pub(crate) frame: usize,
    planner: Planner,
    pool: Pool,
    bound: Vec<Option<Bound>>,
    async_compute: bool,
    /// For the direct and the compute queue: the submissions of each queue that they have waited for.
    seen: [[u64; 3]; 2],
    /// Shared memory that the last frames may still be using.
    older_memory: Vec<OlderUse>,
    times: Vec<PassTime>,
    overhead: Overhead,
    resources: Vec<ResourceInfo>,
    /// Watches the files of the shaders, if somebody wants that.
    pub(crate) reload: Option<Reload>,
    /// Fills with nonsense what passes write anew, if a test wants that.
    pub(crate) scramble: Option<Pipeline>,
    /// The pipelines that show a texture, by the format of the target.
    pub(crate) show_pipelines: Vec<(Format, Pipeline)>,
}

/// Frames that may be on their way at the same time, the one being recorded among them.
const FRAMES: usize = 3;

/// What one of the frames on their way keeps until the GPU is done with it.
#[derive(Debug)]
pub(crate) struct Slot {
    pub(crate) views: ViewSlots,
    /// The resource and view that each place shows. Frames mostly look the same, so most of them stay.
    shown: Vec<Option<(u64, ViewKind)>>,
    /// The moments of the direct and of the compute queue. Two queues must not write one buffer at the same time.
    stamps: Vec<Timestamps>,
    /// Room for this many moments of each queue.
    moments: usize,
    /// The passes that `stamps` belong to, two moments each.
    timed: Vec<(Name, QueueKind, Duration)>,
    /// The last submissions of the frame.
    done: Vec<SyncPoint>,
}

/// How shaders look at a resource.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ViewKind {
    Read,
    /// One mip level. Buffers only have the first.
    Write(u16),
}

/// What the graph itself cost the processor in a frame, apart from putting the passes together.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Overhead {
    /// Working out what runs, where and with which barriers.
    pub plan: Duration,
    /// Finding the real resources and what shaders see of them.
    pub bind: Duration,
    /// Recording the commands, on all threads.
    pub record: Duration,
    /// Handing them to the queues.
    pub submit: Duration,
}

/// A resource of a frame, for tools.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResourceInfo {
    /// Its name.
    pub name: Name,
    /// Whether it is a texture, and its format and shape.
    pub texture: Option<(Format, Shape)>,
    /// Where it lies in the memory that the frame's resources share, in bytes. `None` for one that lives longer than the
    /// frame, and for one that no pass used.
    pub memory: Option<(u64, u64)>,
}

/// How long a pass took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassTime {
    /// The pass.
    pub name: Name,
    /// Where it ran.
    pub queue: QueueKind,
    /// How long its commands took to record.
    pub cpu: Duration,
    /// When the GPU started it, counted from the start of the frame's first pass.
    pub start: Duration,
    /// How long the GPU worked on it.
    pub gpu: Duration,
}

impl Graph {
    /// Prepares a graph with `upload_bytes` for the constants and other data that all frames on their way together send to
    /// the GPU.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out or the device was removed.
    pub fn new(device: &Device, upload_bytes: u64) -> Result<Self, GraphError> {
        Ok(Self {
            device: device.clone(),
            uploads: UploadRing::new(device, upload_bytes)?,
            declared: Declared::default(),
            sources: Vec::new(),
            requests: Vec::new(),
            places: Vec::new(),
            captures: Vec::new(),
            slots: std::array::from_fn(|_| Slot::new(device)),
            frame: 0,
            planner: Planner::default(),
            pool: Pool::new(device),
            bound: Vec::new(),
            async_compute: true,
            seen: [[0; 3]; 2],
            older_memory: Vec::new(),
            times: Vec::new(),
            overhead: Overhead::default(),
            resources: Vec::new(),
            reload: None,
            scramble: None,
            show_pipelines: Vec::new(),
        })
    }

    /// Starts a frame. Waits while too many earlier ones are still on their way.
    ///
    /// # Errors
    ///
    /// Fails when the device was removed.
    pub fn begin(&mut self, size: impl Into<FrameSize>) -> Result<Frame<'_>, GraphError> {
        let slot = &mut self.slots[self.frame % FRAMES];
        for point in slot.done.drain(..) {
            self.device.wait(point)?;
            for seen in &mut self.seen {
                let seen = &mut seen[point.queue as usize];
                *seen = point.value.max(*seen);
            }
        }
        slot.read_times(&self.device, &mut self.times)?;
        // A queue comes after its own work anyway, so what matters is whether the other one has waited for it.
        let other = |queue: QueueKind| if queue == QueueKind::Direct { QueueKind::Compute } else { QueueKind::Direct };
        let seen = &self.seen;
        self.older_memory.retain(|older| older.value > seen[other(older.queue) as usize][older.queue as usize]);
        if let Some(reload) = &mut self.reload {
            reload.step(&self.device);
        }
        self.declared.clear();
        self.sources.clear();
        self.requests.clear();
        self.places.clear();
        Ok(Frame::new(self, size.into()))
    }

    /// Allows or forbids passes on the compute queue. They are allowed at first.
    pub fn set_async_compute(&mut self, allowed: bool) {
        self.async_compute = allowed;
    }

    /// The times of the last frame that the GPU has finished, pass by pass.
    pub fn times(&self) -> &[PassTime] {
        &self.times
    }

    /// The resources of the last frame that was drawn, in the order they were declared.
    pub fn resources(&self) -> &[ResourceInfo] {
        &self.resources
    }

    /// What the graph itself cost in the last frame that was drawn.
    pub fn overhead(&self) -> Overhead {
        self.overhead
    }

    /// The device it draws with.
    pub fn device(&self) -> &Device {
        &self.device
    }

    /// The index under which shaders of this frame will find a resource.
    pub(crate) fn view(&mut self, resource: usize, kind: ViewKind) -> Result<ViewIndex, GraphError> {
        if let Source::Imported(object) = &self.sources[resource] {
            let view = match (object, kind) {
                (Object::Texture(texture), ViewKind::Read) => texture.sampled_view(),
                (Object::Texture(texture), ViewKind::Write(mip)) => texture.storage_view(mip),
                (Object::Buffer(buffer), ViewKind::Read) => Some(buffer.read_view()),
                (Object::Buffer(buffer), ViewKind::Write(_)) => buffer.write_view(),
            };
            // One that wasn't made for this has already been reported.
            return Ok(view.unwrap_or(ViewIndex::NONE));
        }
        self.places.resize(self.sources.len(), [0; 2]);
        let usual = match kind {
            ViewKind::Read => Some(0),
            ViewKind::Write(0) => Some(1),
            ViewKind::Write(_) => None,
        };
        let known = match usual {
            Some(usual) => self.places[resource][usual].checked_sub(1),
            None => self.requests.iter().position(|request| *request == (resource, kind)),
        };
        let place = known.unwrap_or_else(|| {
            self.requests.push((resource, kind));
            self.requests.len() - 1
        });
        if let Some(usual) = usual {
            self.places[resource][usual] = place + 1;
        }
        Ok(self.slots[self.frame % FRAMES].views.index(place)?)
    }

    /// Lets go of the resources that the frame borrowed from outside.
    pub(crate) fn finish(&mut self) {
        self.sources.clear();
        self.bound.clear();
        self.captures.clear();
    }

    /// Plans the frame, records its passes and sends them off.
    pub(crate) fn run(
        &mut self,
        passes: Vec<PassWork<'_>>,
        constants: Option<ke_gpu::UploadSlice>,
        workers: &Workers,
    ) -> Result<(), GraphError> {
        let started = Instant::now();
        let descs = self.describe()?;
        let conditions =
            Conditions { async_compute: self.async_compute, seen: self.seen, older_memory: &self.older_memory };
        let plan = self.planner.plan(&self.declared, &conditions)?;
        let planned = Instant::now();
        self.pool.start_frame(plan.memory)?;
        self.resources.clear();
        self.resources.extend(self.declared.resources.iter().zip(&self.sources).zip(&plan.offsets).map(
            |((declared, source), offset)| {
                let size = if let Origin::Transient(need) = declared.origin { need.size } else { 0 };
                ResourceInfo {
                    name: declared.name,
                    texture: declared.is_texture.then(|| (source.format(), source.shape())),
                    memory: offset.map(|offset| (offset, size)),
                }
            },
        ));
        self.bound.clear();
        for (resource, source) in self.sources.iter().enumerate() {
            self.bound.push(match (source, plan.offsets[resource]) {
                (Source::Imported(object), _) => Some(Bound { id: 0, object: object.clone() }),
                (_, Some(offset)) => {
                    let name = self.declared.resources[resource].name;
                    Some(self.pool.place(resource, name, descs[resource], offset)?)
                }
                (_, None) => None,
            });
        }
        let slot = &mut self.slots[self.frame % FRAMES];
        slot.show(&self.requests, &self.bound);
        slot.make_room(&self.device, plan.order.len())?;

        let bound = Instant::now();
        let recording = Recording {
            device: &self.device,
            declared: &self.declared,
            plan,
            bound: &self.bound,
            constants: constants.as_ref(),
            stamps: &slot.stamps,
        };
        slot.timed.clear();
        let lists = record(&recording, passes, workers, &mut slot.timed)?;
        let recorded = Instant::now();
        self.submit(lists)?;
        self.overhead = Overhead {
            plan: planned - started,
            bind: bound - planned,
            record: recorded - bound,
            submit: recorded.elapsed(),
        };
        Ok(())
    }

    /// The transient resources with everything their passes need. The entries of the others mean nothing.
    fn describe(&mut self) -> Result<Vec<TransientDesc>, GraphError> {
        let mut uses = vec![Uses::NONE; self.sources.len()];
        for used in &self.declared.uses {
            uses[used.resource] |= used.uses;
        }
        let mut descs = Vec::with_capacity(uses.len());
        let resources = self.sources.iter().zip(uses).zip(&mut self.declared.resources);
        for (index, ((source, uses), declared)) in resources.enumerate() {
            let desc = match *source {
                Source::Texture { format, shape, clear } => {
                    let usages = [
                        (Uses::SHADER_READ, TextureUsage::SAMPLED),
                        (Uses::SHADER_WRITE, TextureUsage::STORAGE),
                        (Uses::RENDER_TARGET, TextureUsage::RENDER_TARGET),
                        (Uses::DEPTH_READ | Uses::DEPTH_WRITE, TextureUsage::DEPTH),
                    ];
                    let needed = usages.iter().filter(|(kind, _)| uses.intersects(*kind));
                    let usage = needed.fold(TextureUsage::NONE, |all, (_, usage)| all | *usage);
                    TransientDesc::Texture { format, shape, usage, clear: clear.map(f32::to_bits) }
                }
                Source::Buffer { size } => {
                    TransientDesc::Buffer { size, shader_writes: uses.intersects(Uses::SHADER_WRITE) }
                }
                Source::Imported(_) => TransientDesc::Buffer { size: 0, shader_writes: false },
            };
            if let Origin::Transient(need) = &mut declared.origin
                && !uses.is_empty()
            {
                *need = self.pool.need(index, &desc)?;
            }
            descs.push(desc);
        }
        Ok(descs)
    }

    /// Sends the recorded lists to the queues, and notes in what state the frame leaves everything.
    fn submit(&mut self, lists: Vec<Vec<RecordedList>>) -> Result<(), GraphError> {
        let plan = self.planner.current();
        let mut points: Vec<SyncPoint> = Vec::with_capacity(plan.segments.len());
        let mut seen_at = Vec::with_capacity(plan.segments.len());
        for (segment, lists) in plan.segments.iter().zip(lists) {
            let queue = self.device.queue(segment.queue);
            let seen = &mut self.seen[segment.queue as usize];
            for kind in [QueueKind::Direct, QueueKind::Compute, QueueKind::Copy] {
                let value = segment.after_older[kind as usize];
                if value > 0 {
                    queue.wait_for(&self.device, SyncPoint { queue: kind, value })?;
                    seen[kind as usize] = value.max(seen[kind as usize]);
                }
            }
            if let Some(after) = segment.after {
                queue.wait_for(&self.device, points[after])?;
                let theirs: &[u64; 3] = &seen_at[after];
                for (seen, theirs) in seen.iter_mut().zip(theirs) {
                    *seen = (*seen).max(*theirs);
                }
                seen[points[after].queue as usize] = points[after].value;
            }
            seen_at.push(*seen);
            points.push(queue.submit(&self.device, lists)?);
        }

        for departure in &plan.departures {
            let Some(bound) = &self.bound[departure.resource] else { continue };
            let origin = self.declared.resources[departure.resource].origin;
            let is_output = matches!(origin, Origin::Lasting { leave: Leave::ForDisplay, .. });
            bound.object.update_rest(|rest| {
                if let Some(segment) = departure.written {
                    *rest = Rest { filled: true, ..Rest::default() };
                    rest.written[points[segment].queue as usize] = Some(points[segment]);
                }
                for segment in departure.read.into_iter().flatten() {
                    rest.read[points[segment].queue as usize] = Some(points[segment]);
                }
                rest.layout = departure.layout;
                // What was shown is gone afterwards.
                rest.filled &= !is_output;
            });
        }
        self.older_memory.extend(plan.footprints.iter().map(|footprint| OlderUse {
            bytes: footprint.bytes.clone(),
            queue: points[footprint.segment].queue,
            value: points[footprint.segment].value,
        }));
        let slot = &mut self.slots[self.frame % FRAMES];
        for queue in [QueueKind::Direct, QueueKind::Compute] {
            slot.done.extend(points.iter().rfind(|point| point.queue == queue));
        }
        // Copies to the CPU run on the direct queue.
        if let Some(point) = points.iter().rfind(|point| point.queue == QueueKind::Direct) {
            for done in self.captures.drain(..) {
                let _ = done.set(*point);
            }
        }
        self.uploads.end_frame();
        self.device.end_frame();
        self.frame += 1;
        Ok(())
    }
}

impl Slot {
    fn new(device: &Device) -> Self {
        Self {
            views: ViewSlots::new(device),
            shown: Vec::new(),
            stamps: Vec::new(),
            moments: 0,
            timed: Vec::new(),
            done: Vec::new(),
        }
    }

    /// Makes every place show the resource that was asked for, now that each one has its memory.
    fn show(&mut self, requests: &[(usize, ViewKind)], bound: &[Option<Bound>]) {
        if self.shown.len() < requests.len() {
            self.shown.resize(requests.len(), None);
        }
        for (place, &(resource, kind)) in requests.iter().enumerate() {
            let Some(bound) = &bound[resource] else { continue };
            if self.shown[place] != Some((bound.id, kind)) {
                self.shown[place] = Some((bound.id, kind));
                self.views.show(
                    place,
                    match (&bound.object, kind) {
                        (Object::Texture(texture), ViewKind::Read) => View::Texture(texture),
                        (Object::Texture(texture), ViewKind::Write(mip)) => View::TextureWrite(texture, mip),
                        (Object::Buffer(buffer), ViewKind::Read) => View::Buffer(buffer),
                        (Object::Buffer(buffer), ViewKind::Write(_)) => View::BufferWrite(buffer),
                    },
                );
            }
        }
    }

    fn make_room(&mut self, device: &Device, passes: usize) -> Result<(), GraphError> {
        if self.stamps.is_empty() || self.moments < 2 * passes {
            self.moments = (2 * passes).next_multiple_of(256).max(256);
            let count = self.moments as u32;
            self.stamps = vec![device.create_timestamps(count)?, device.create_timestamps(count)?];
        }
        Ok(())
    }

    /// Reads how long the passes of the frame took that had this slot before.
    fn read_times(&mut self, device: &Device, times: &mut Vec<PassTime>) -> Result<(), GraphError> {
        if self.timed.is_empty() {
            return Ok(());
        }
        let count = 2 * self.timed.len() as u32;
        let moments: Vec<Vec<u64>> = self.stamps.iter().map(|stamps| stamps.read(0..count)).collect();
        let ticks =
            [device.queue(QueueKind::Direct).ticks_per_second()?, device.queue(QueueKind::Compute).ticks_per_second()?];
        let of_pass = |(position, &(name, queue, cpu)): (usize, &(Name, QueueKind, Duration))| {
            let moments = &moments[queue as usize][2 * position..];
            (name, queue, cpu, moments[0], moments[1])
        };
        let start = self.timed.iter().enumerate().map(of_pass).map(|(.., from, _)| from).min().unwrap_or(0);
        times.clear();
        times.extend(self.timed.iter().enumerate().map(of_pass).map(|(name, queue, cpu, from, to)| {
            let length =
                |ticks_passed: u64| Duration::from_secs_f64(ticks_passed as f64 / ticks[queue as usize] as f64);
            PassTime { name, queue, cpu, start: length(from - start), gpu: length(to.saturating_sub(from)) }
        }));
        Ok(())
    }
}

impl Object {
    fn update_rest(&self, change: impl FnOnce(&mut Rest)) {
        match self {
            Self::Texture(texture) => {
                let mut rest = texture.rest();
                change(&mut rest);
                texture.set_rest(rest);
            }
            Self::Buffer(buffer) => {
                let mut rest = buffer.rest();
                change(&mut rest);
                buffer.set_rest(rest);
            }
        }
    }
}
