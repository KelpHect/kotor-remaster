use ke_gpu::Reach::{Both, Compute as OnCompute, Direct as OnDirect};
use ke_gpu::{Layout, MemoryNeed, QueueKind, Rest, Uses};

use super::simulation::Gpu;
use super::{Change, Conditions, Plan, Planner};
use crate::GraphError;
use crate::declare::{Declared, Leave, Origin, PassDecl, ResourceDecl, UseDecl};

const KB: u64 = 1024;
const CONDITIONS: Conditions<'static> = Conditions { async_compute: true, seen: [[0; 3]; 2], older_memory: &[] };

/// A frame written down by hand.
#[derive(Default)]
struct Sketch(Declared);

impl Sketch {
    fn resource(&mut self, name: &'static str, is_texture: bool, origin: Origin) -> usize {
        self.0.resources.push(ResourceDecl { name: name.into(), is_texture, origin });
        self.0.resources.len() - 1
    }

    fn texture(&mut self, name: &'static str) -> usize {
        self.sized(name, true, 64 * KB)
    }

    fn buffer(&mut self, name: &'static str) -> usize {
        self.sized(name, false, 64 * KB)
    }

    fn sized(&mut self, name: &'static str, is_texture: bool, size: u64) -> usize {
        self.resource(name, is_texture, Origin::Transient(MemoryNeed { size, align: 64 * KB }))
    }

    /// The image of a window: nothing in it matters before, and it has to be shown afterwards.
    fn screen(&mut self) -> usize {
        self.resource("screen", true, Origin::Lasting { rest: Rest::default(), leave: Leave::ForDisplay })
    }

    fn pass(&mut self, name: &'static str, uses: &[UseDecl]) -> usize {
        let start = self.0.uses.len();
        self.0.uses.extend(uses);
        let uses = start..self.0.uses.len();
        self.0.passes.push(PassDecl { name: name.into(), prefers_compute: false, essential: false, uses });
        self.0.passes.len() - 1
    }

    fn compute_pass(&mut self, name: &'static str, uses: &[UseDecl]) -> usize {
        let pass = self.pass(name, uses);
        self.0.passes[pass].prefers_compute = true;
        pass
    }

    fn plan(&self) -> Planned<'_> {
        let mut planner = Planner::default();
        planner.plan(&self.0, &CONDITIONS).expect("the frame is valid");
        Planned { frame: &self.0, planner }
    }

    fn error(&self) -> GraphError {
        Planner::default().plan(&self.0, &CONDITIONS).expect_err("the frame has a mistake")
    }
}

fn read(resource: usize, uses: Uses) -> UseDecl {
    UseDecl { resource, uses, needs_old: true }
}

fn write(resource: usize, uses: Uses) -> UseDecl {
    UseDecl { resource, uses, needs_old: false }
}

/// Changes something and keeps the rest.
fn modify(resource: usize, uses: Uses) -> UseDecl {
    UseDecl { resource, uses, needs_old: true }
}

struct Planned<'a> {
    frame: &'a Declared,
    planner: Planner,
}

impl Planned<'_> {
    fn plan(&self) -> &Plan {
        self.planner.current()
    }

    fn names(&self) -> Vec<String> {
        self.plan().order.iter().map(|&pass| self.frame.passes[pass].name.to_string()).collect()
    }

    /// The segment of a pass and its position in the order.
    fn find(&self, pass: &str) -> (usize, usize) {
        let position = self.names().iter().position(|name| name == pass).expect("the pass runs");
        let segment = self.plan().segments.iter().position(|segment| segment.passes.contains(&position));
        (segment.expect("every pass is in a segment"), position)
    }

    fn before(&self, pass: &str) -> &[Change] {
        let (segment, position) = self.find(pass);
        self.plan().before(segment, position)
    }

    fn after_last(&self) -> &[Change] {
        self.plan().at_end(self.plan().segments.len() - 1)
    }

    /// Queue, passes and the segment waited for, of every segment.
    fn segments(&self) -> Vec<(QueueKind, Vec<String>, Option<usize>)> {
        let names = self.names();
        let segments = self.plan().segments.iter();
        segments.map(|segment| (segment.queue, names[segment.passes.clone()].to_vec(), segment.after)).collect()
    }
}

/// The first use of a transient texture in its memory.
fn start(resource: usize, wait: Uses, uses: Uses, to: Layout) -> Change {
    Change { resource, wait, flush: Uses::NONE, hold: uses, reveal: uses, from: Layout::Undefined, to }
}

fn change(resource: usize, (before, from): (Uses, Layout), (after, to): (Uses, Layout)) -> Change {
    Change { resource, wait: before, flush: before, hold: after, reveal: after, from, to }
}

#[test]
fn passes_that_make_nothing_anybody_uses_are_dropped() {
    let mut frame = Sketch::default();
    let (noise, blurred, scene, screen) =
        (frame.texture("noise"), frame.texture("blurred"), frame.texture("scene"), frame.screen());
    frame.pass("make noise", &[write(noise, Uses::COMPUTE_WRITE)]);
    frame.pass("blur noise", &[read(noise, Uses::COMPUTE_READ), write(blurred, Uses::COMPUTE_WRITE)]);
    frame.pass("draw", &[write(scene, Uses::RENDER_TARGET)]);
    let count = frame.pass("count", &[read(scene, Uses::COMPUTE_READ)]);
    frame.pass("show", &[read(scene, Uses::PIXEL_READ), write(screen, Uses::RENDER_TARGET)]);
    assert_eq!(frame.plan().names(), ["draw", "show"], "nobody looks at the noise, and counting leaves nothing behind");
    assert_eq!(frame.plan().plan().offsets, [None, None, Some(0), None], "dropped passes need no memory");
    frame.0.passes[count].essential = true;
    assert_eq!(frame.plan().names(), ["draw", "count", "show"]);
}

#[test]
fn work_is_dropped_when_a_later_pass_starts_over() {
    let mut frame = Sketch::default();
    let (scene, thumbnail, screen) = (frame.texture("scene"), frame.texture("thumbnail"), frame.screen());
    frame.pass("first", &[write(scene, Uses::RENDER_TARGET)]);
    frame.pass("shrink", &[read(scene, Uses::PIXEL_READ), write(thumbnail, Uses::RENDER_TARGET)]);
    frame.pass("second", &[write(scene, Uses::RENDER_TARGET)]);
    frame.pass("add", &[modify(scene, Uses::RENDER_TARGET)]);
    frame.pass("show", &[read(scene, Uses::PIXEL_READ), write(screen, Uses::RENDER_TARGET)]);
    assert_eq!(frame.plan().names(), ["second", "add", "show"], "only the unused thumbnail needed the first scene");
}

#[test]
fn mistakes_name_the_pass_and_the_resource() {
    let mut frame = Sketch::default();
    let scene = frame.texture("scene");
    frame.pass("tone map", &[read(scene, Uses::PIXEL_READ)]);
    assert_eq!(frame.error().to_string(), "pass \"tone map\" needs \"scene\", which nobody wrote");

    let mut frame = Sketch::default();
    let scene = frame.texture("scene");
    frame.pass("particles", &[modify(scene, Uses::RENDER_TARGET)]);
    assert!(matches!(frame.error(), GraphError::Unwritten { .. }), "adding to nothing");

    let mut frame = Sketch::default();
    let scene = frame.texture("scene");
    frame.pass("sky", &[write(scene, Uses::RENDER_TARGET)]);
    frame.pass("rooms", &[write(scene, Uses::RENDER_TARGET)]);
    let message = "pass \"rooms\" writes over \"scene\" of pass \"sky\", which nobody used";
    assert_eq!(frame.error().to_string(), message);
}

#[test]
fn a_lasting_texture_without_a_layout_holds_nothing() {
    let mut frame = Sketch::default();
    let rest = Rest { filled: true, ..Rest::default() };
    let history = frame.resource("history", true, Origin::Lasting { rest, leave: Leave::ForShaders });
    let screen = frame.screen();
    frame.pass("show", &[read(history, Uses::PIXEL_READ), write(screen, Uses::RENDER_TARGET)]);
    assert!(matches!(frame.error(), GraphError::Unwritten { .. }), "the first barrier would throw it away");
}

#[test]
fn a_drawn_texture_becomes_readable_and_the_screen_presentable() {
    let mut frame = Sketch::default();
    let (scene, screen) = (frame.texture("scene"), frame.screen());
    frame.pass("draw", &[write(scene, Uses::RENDER_TARGET)]);
    frame.pass("show", &[read(scene, Uses::PIXEL_READ), write(screen, Uses::RENDER_TARGET)]);
    let planned = frame.plan();
    let drawn = (Uses::RENDER_TARGET, Layout::RenderTarget);
    let first = |texture| start(texture, Uses::NONE, Uses::RENDER_TARGET, Layout::RenderTarget);
    assert_eq!(planned.before("draw"), [first(scene)]);
    let sampled = (Uses::PIXEL_READ, Layout::ShaderRead(OnDirect));
    assert_eq!(planned.before("show"), [change(scene, drawn, sampled), first(screen)]);
    assert_eq!(planned.after_last(), [change(screen, drawn, (Uses::NONE, Layout::Common))]);
}

#[test]
fn one_barrier_serves_all_readers_of_a_texture() {
    let mut frame = Sketch::default();
    let (scene, a, b, screen) = (frame.texture("scene"), frame.texture("a"), frame.texture("b"), frame.screen());
    frame.pass("draw", &[write(scene, Uses::RENDER_TARGET)]);
    frame.pass("shade", &[read(scene, Uses::COMPUTE_READ), write(a, Uses::COMPUTE_WRITE)]);
    frame.pass("copy", &[read(scene, Uses::COPY_SOURCE), write(b, Uses::COPY_DEST)]);
    let all = [read(scene, Uses::PIXEL_READ), read(a, Uses::PIXEL_READ), read(b, Uses::PIXEL_READ)];
    frame.pass("show", &[&all[..], &[write(screen, Uses::RENDER_TARGET)]].concat());
    let planned = frame.plan();
    let everybody = Uses::COMPUTE_READ | Uses::COPY_SOURCE | Uses::PIXEL_READ;
    let expected = change(scene, (Uses::RENDER_TARGET, Layout::RenderTarget), (everybody, Layout::AnyRead(OnDirect)));
    assert_eq!(planned.before("shade").iter().find(|change| change.resource == scene), Some(&expected));
    let later = ["copy", "show"].map(|pass| planned.before(pass).iter().any(|change| change.resource == scene));
    assert_eq!(later, [false, false]);
}

#[test]
fn only_draws_into_the_same_target_need_no_barrier() {
    let mut frame = Sketch::default();
    let (scene, depth, light, screen) =
        (frame.texture("scene"), frame.texture("depth"), frame.texture("light"), frame.screen());
    let draw = [Uses::RENDER_TARGET, Uses::DEPTH_WRITE];
    frame.pass("rooms", &[write(scene, draw[0]), write(depth, draw[1])]);
    frame.pass("creatures", &[modify(scene, draw[0]), modify(depth, draw[1])]);
    frame.pass("sun", &[write(light, Uses::COMPUTE_WRITE)]);
    frame.pass("lamps", &[modify(light, Uses::COMPUTE_WRITE)]);
    let all = [read(scene, Uses::PIXEL_READ), read(depth, Uses::PIXEL_READ), read(light, Uses::PIXEL_READ)];
    frame.pass("show", &[&all[..], &[write(screen, Uses::RENDER_TARGET)]].concat());
    let planned = frame.plan();
    assert_eq!(planned.before("creatures"), []);
    let lit = (Uses::COMPUTE_WRITE, Layout::ShaderWrite(OnDirect));
    let lamps: Vec<_> = planned.before("lamps").iter().filter(|change| change.resource == light).collect();
    assert_eq!(lamps, [&change(light, lit, lit)], "the second dispatch waits for the first");
}

#[test]
fn depth_can_be_tested_and_read_at_the_same_time() {
    let mut frame = Sketch::default();
    let (depth, occlusion, scene, screen) =
        (frame.texture("depth"), frame.texture("occlusion"), frame.texture("scene"), frame.screen());
    frame.pass("prepass", &[write(depth, Uses::DEPTH_WRITE)]);
    frame.compute_pass("occlusion", &[read(depth, Uses::COMPUTE_READ), write(occlusion, Uses::COMPUTE_WRITE)]);
    frame.pass("rooms", &[read(depth, Uses::DEPTH_READ), write(scene, Uses::RENDER_TARGET)]);
    let last = [read(scene, Uses::PIXEL_READ), read(occlusion, Uses::PIXEL_READ), write(screen, Uses::RENDER_TARGET)];
    frame.pass("show", &last);
    let planned = frame.plan();
    let (segment, _) = planned.find("prepass");
    let ready = change(depth, (Uses::DEPTH_WRITE, Layout::DepthWrite), (Uses::NONE, Layout::DirectReadShared));
    assert_eq!(planned.plan().at_end(segment), [ready], "for both queues at once, before either starts to read");
    assert_eq!(planned.find("occlusion").0, 1);
    assert_eq!(planned.plan().segments[1].queue, QueueKind::Compute);
}

#[test]
fn buffers_get_barriers_only_within_a_submission() {
    let mut frame = Sketch::default();
    let (list, args, scene, screen) =
        (frame.buffer("list"), frame.buffer("args"), frame.texture("scene"), frame.screen());
    frame.pass("cull", &[write(list, Uses::COMPUTE_WRITE), write(args, Uses::COMPUTE_WRITE)]);
    let draw = [read(list, Uses::GEOMETRY_READ), read(args, Uses::INDIRECT_ARGS), write(scene, Uses::RENDER_TARGET)];
    frame.pass("draw", &draw);
    frame.pass("show", &[read(scene, Uses::PIXEL_READ), write(screen, Uses::RENDER_TARGET)]);
    let planned = frame.plan();
    let none = Layout::Undefined;
    let buffers = |pass: &str| -> Vec<Change> {
        planned.before(pass).iter().filter(|change| change.resource <= args).copied().collect()
    };
    assert_eq!(buffers("cull"), [], "nothing used them before");
    let written = (Uses::COMPUTE_WRITE, none);
    let expected =
        [change(list, written, (Uses::GEOMETRY_READ, none)), change(args, written, (Uses::INDIRECT_ARGS, none))];
    assert_eq!(buffers("draw"), expected);
}

#[test]
fn barriers_gather_in_as_few_places_as_possible() {
    let mut frame = Sketch::default();
    let textures: Vec<usize> = ["a", "b", "c", "d"].map(|name| frame.texture(name)).into();
    let screen = frame.screen();
    for (texture, name) in textures.iter().zip(["draw a", "draw b", "draw c", "draw d"]) {
        frame.pass(name, &[write(*texture, Uses::RENDER_TARGET)]);
    }
    frame.pass("show a", &[read(textures[0], Uses::PIXEL_READ), write(screen, Uses::RENDER_TARGET)]);
    for (texture, name) in textures[1..].iter().zip(["show b", "show c", "show d"]) {
        frame.pass(name, &[read(*texture, Uses::PIXEL_READ), modify(screen, Uses::RENDER_TARGET)]);
    }
    let planned = frame.plan();
    let counts: Vec<usize> = planned.names().iter().map(|pass| planned.before(pass).len()).collect();
    // All four start together, and all four become readable together, along with the start of the screen.
    assert_eq!(counts, [4, 0, 0, 0, 5, 0, 0, 0]);
}

#[test]
fn textures_that_are_never_needed_together_share_memory() {
    let mut frame = Sketch::default();
    let (large, middle, small, late, screen) = (
        frame.sized("large", true, 256 * KB),
        frame.sized("middle", true, 128 * KB),
        frame.texture("small"),
        frame.sized("late", false, 192 * KB),
        frame.screen(),
    );
    frame.pass("large", &[write(large, Uses::RENDER_TARGET)]);
    frame.pass("middle", &[read(large, Uses::COMPUTE_READ), write(middle, Uses::COMPUTE_WRITE)]);
    frame.pass("small", &[read(middle, Uses::COMPUTE_READ), write(small, Uses::COMPUTE_WRITE)]);
    frame.pass("late", &[read(small, Uses::COPY_SOURCE), write(late, Uses::COPY_DEST)]);
    frame.pass("show", &[read(late, Uses::PIXEL_READ), write(screen, Uses::RENDER_TARGET)]);
    let planned = frame.plan();
    let plan = planned.plan();
    assert_eq!(plan.offsets, [Some(0), Some(256 * KB), Some(192 * KB), Some(0), None]);
    assert_eq!(plan.memory, 384 * KB, "instead of 640");

    // The large texture leaves its memory to two others, at different times.
    let sampled = (Uses::COMPUTE_READ, Layout::ShaderRead(OnDirect));
    let gone = Change { reveal: Uses::NONE, ..change(large, sampled, (Uses::COMPUTE_WRITE, Layout::Undefined)) };
    let written = Layout::ShaderWrite(OnDirect);
    let taken = start(small, Uses::COMPUTE_READ, Uses::COMPUTE_WRITE, written);
    let prepared = change(middle, (Uses::COMPUTE_WRITE, written), sampled);
    assert_eq!(planned.before("small"), [gone, prepared, taken], "memory is given up before it is taken");
    let buffer = start(late, Uses::COMPUTE_READ, Uses::COPY_DEST, Layout::Undefined);
    let first = planned.before("late").iter().find(|change| change.resource == late);
    assert_eq!(first, Some(&buffer), "a buffer has to wait too");
    assert!(!planned.before("late").iter().any(|change| change.resource == large), "it is gone already");
}

/// Prepass and shadows on the direct queue, occlusion beside the shadows, then everything together.
fn frame_with_overlap() -> (Sketch, [usize; 4]) {
    let mut frame = Sketch::default();
    let (depth, occlusion, shadows, screen) =
        (frame.texture("depth"), frame.texture("occlusion"), frame.texture("shadows"), frame.screen());
    frame.pass("prepass", &[write(depth, Uses::DEPTH_WRITE)]);
    frame.compute_pass("occlusion", &[read(depth, Uses::COMPUTE_READ), write(occlusion, Uses::COMPUTE_WRITE)]);
    frame.compute_pass("soften", &[modify(occlusion, Uses::COMPUTE_WRITE)]);
    frame.pass("shadows", &[write(shadows, Uses::DEPTH_WRITE)]);
    let light = [read(occlusion, Uses::PIXEL_READ), read(shadows, Uses::PIXEL_READ), read(depth, Uses::PIXEL_READ)];
    frame.pass("light", &[&light[..], &[write(screen, Uses::RENDER_TARGET)]].concat());
    (frame, [depth, occlusion, shadows, screen])
}

#[test]
fn passes_move_to_the_compute_queue_and_wait_once() {
    let (frame, [depth, occlusion, ..]) = frame_with_overlap();
    let planned = frame.plan();
    let (direct, compute) = (QueueKind::Direct, QueueKind::Compute);
    let names = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();
    assert_eq!(
        planned.segments(),
        [
            (direct, names(&["prepass"]), None),
            (compute, names(&["occlusion", "soften"]), Some(0)),
            (direct, names(&["shadows"]), None),
            (direct, names(&["light"]), Some(1)),
        ]
    );
    // The direct queue hands the depth over in a layout for both, since only it can leave the layout for depth.
    let read_by_both = (Uses::NONE, Layout::ShaderRead(Both));
    assert_eq!(planned.plan().at_end(0), [change(depth, (Uses::DEPTH_WRITE, Layout::DepthWrite), read_by_both)]);
    let written = (Uses::COMPUTE_WRITE, Layout::ShaderWrite(Both));
    assert_eq!(planned.before("soften"), [change(occlusion, written, written)]);
    assert_eq!(planned.plan().at_end(1), [change(occlusion, written, read_by_both)]);
}

#[test]
fn compute_stays_on_the_direct_queue_when_that_would_only_wait() {
    let mut frame = Sketch::default();
    let (scene, bright, screen) = (frame.texture("scene"), frame.texture("bright"), frame.screen());
    frame.pass("draw", &[write(scene, Uses::RENDER_TARGET)]);
    frame.compute_pass("bright", &[read(scene, Uses::COMPUTE_READ), write(bright, Uses::COMPUTE_WRITE)]);
    let show = [read(scene, Uses::PIXEL_READ), read(bright, Uses::PIXEL_READ), write(screen, Uses::RENDER_TARGET)];
    frame.pass("show", &show);
    let planned = frame.plan();
    assert_eq!(planned.plan().segments.len(), 1);

    let (frame, _) = frame_with_overlap();
    let mut planner = Planner::default();
    let conditions = Conditions { async_compute: false, ..CONDITIONS };
    let plan = planner.plan(&frame.0, &conditions).expect("the frame is valid");
    assert_eq!(plan.segments.len(), 1, "switched off");
}

#[test]
fn a_texture_of_the_compute_queue_alone_gets_its_layouts() {
    let mut frame = Sketch::default();
    let (depth, half, result, scene, screen) = (
        frame.texture("depth"),
        frame.texture("half"),
        frame.texture("result"),
        frame.texture("scene"),
        frame.screen(),
    );
    frame.pass("prepass", &[write(depth, Uses::DEPTH_WRITE)]);
    frame.compute_pass("shrink", &[read(depth, Uses::COMPUTE_READ), write(half, Uses::COMPUTE_WRITE)]);
    frame.compute_pass("filter", &[read(half, Uses::COMPUTE_READ), write(result, Uses::COMPUTE_WRITE)]);
    frame.pass("rooms", &[write(scene, Uses::RENDER_TARGET)]);
    let show = [read(scene, Uses::PIXEL_READ), read(result, Uses::PIXEL_READ), write(screen, Uses::RENDER_TARGET)];
    frame.pass("show", &show);
    let planned = frame.plan();
    let (written, sampled) = (Layout::ShaderWrite(OnCompute), Layout::ShaderRead(OnCompute));
    let expected = change(half, (Uses::COMPUTE_WRITE, written), (Uses::COMPUTE_READ, sampled));
    assert_eq!(planned.before("filter").iter().find(|change| change.resource == half), Some(&expected));
    // It never meets the scene, which is drawn at the same time.
    let offsets = &planned.plan().offsets;
    assert_ne!(offsets[half], offsets[scene]);
}

#[test]
fn a_texture_that_lasts_starts_as_the_last_frame_left_it() {
    let mut gpu = Gpu::default();
    let mut rests = [Rest::default(); 2];
    for turn in 0..4 {
        let mut frame = Sketch::default();
        let old = Origin::Lasting { rest: rests[turn % 2], leave: Leave::ForShaders };
        let new = Origin::Lasting { rest: rests[(turn + 1) % 2], leave: Leave::ForShaders };
        let (old, new) = (frame.resource("last picture", true, old), frame.resource("picture", true, new));
        let screen = frame.screen();
        if turn > 0 {
            let both = [read(old, Uses::PIXEL_READ), write(new, Uses::RENDER_TARGET)];
            frame.pass("blend with the last", &both);
        } else {
            frame.pass("start", &[write(new, Uses::RENDER_TARGET)]);
        }
        frame.pass("show", &[read(new, Uses::PIXEL_READ), write(screen, Uses::RENDER_TARGET)]);
        let numbers = [Some(turn % 2), Some((turn + 1) % 2), None];
        let mut all = [rests[0], rests[1]];
        frame.0.resources[screen].origin = Origin::Transient(MemoryNeed { size: 1, align: 1 });
        frame.0.passes[1].essential = true;
        let plan = gpu.run(&frame.0, &numbers, &mut all, true);
        assert!(!plan.before(0, 0).iter().any(|change| change.resource == old), "it is readable already");
        rests = all;
        assert_eq!(rests[(turn + 1) % 2].layout, Layout::ShaderRead(Both));
    }
    assert!(gpu.hazards().is_empty(), "{:#?}", gpu.hazards());
}

/// Two frames with one lasting depth or colour texture. Other passes keep the direct queue busy, so that compute passes
/// move. `passes` gives the uses of the texture: whether the pass prefers the compute queue, and what it does.
fn run_with_lasting(frames: &[&[(bool, UseDecl)]]) -> Gpu {
    let mut gpu = Gpu::default();
    let mut rests = [Rest::default()];
    for passes in frames {
        let mut frame = Sketch::default();
        frame.resource("lasting", true, Origin::Lasting { rest: rests[0], leave: Leave::ForShaders });
        for &(on_compute, used) in *passes {
            let pass = if on_compute { frame.compute_pass("beside", &[used]) } else { frame.pass("draw", &[used]) };
            let other = frame.texture("other");
            let busy = frame.pass("busy", &[write(other, Uses::RENDER_TARGET)]);
            frame.0.passes[pass].essential = true;
            frame.0.passes[busy].essential = true;
        }
        let numbers: Vec<_> = (0..frame.0.resources.len()).map(|resource| (resource == 0).then_some(0)).collect();
        gpu.run(&frame.0, &numbers, &mut rests, true);
    }
    gpu
}

#[test]
fn a_layout_only_changes_when_the_reads_of_the_last_frame_are_done() {
    let (sampled, beside) = (read(0, Uses::PIXEL_READ), read(0, Uses::COMPUTE_READ));
    let gpu = run_with_lasting(&[
        &[(false, write(0, Uses::RENDER_TARGET)), (true, beside)],
        &[(false, sampled), (true, modify(0, Uses::COMPUTE_WRITE))],
    ]);
    assert!(gpu.hazards().is_empty(), "{:#?}", gpu.hazards());
    let gpu = run_with_lasting(&[
        &[(false, write(0, Uses::DEPTH_WRITE)), (true, beside), (false, read(0, Uses::DEPTH_READ))],
        &[(false, read(0, Uses::DEPTH_READ)), (false, sampled)],
        &[(true, beside), (false, write(0, Uses::DEPTH_WRITE))],
    ]);
    assert!(gpu.hazards().is_empty(), "{:#?}", gpu.hazards());
}

/// A generator of frames that follow the rules, in every way the passes can be put together.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as usize % sides
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.roll(100) < percent
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.roll(from.len())]
    }
}

/// What a random resource is, which decides what passes can do with it.
#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Colour,
    Depth,
    Rate,
    Buffer,
}

impl Sort {
    fn writes(self, draws: bool) -> &'static [Uses] {
        match (self, draws) {
            (Self::Colour, true) => &[Uses::RENDER_TARGET, Uses::PIXEL_WRITE],
            (Self::Depth, true) => &[Uses::DEPTH_WRITE],
            (Self::Buffer, true) => &[Uses::PIXEL_WRITE, Uses::GEOMETRY_WRITE],
            (Self::Colour | Self::Buffer | Self::Rate, false) => &[Uses::COMPUTE_WRITE, Uses::COPY_DEST],
            (Self::Depth, false) | (Self::Rate, true) => &[],
        }
    }

    fn reads(self, draws: bool) -> &'static [Uses] {
        match (self, draws) {
            (Self::Colour, true) => &[Uses::PIXEL_READ, Uses::GEOMETRY_READ],
            (Self::Depth, true) => &[Uses::DEPTH_READ, Uses::PIXEL_READ],
            (Self::Rate, true) => &[Uses::SHADING_RATE, Uses::PIXEL_READ],
            (Self::Buffer, true) => &[Uses::GEOMETRY_READ, Uses::PIXEL_READ, Uses::INDIRECT_ARGS],
            (Self::Buffer, false) => &[Uses::COMPUTE_READ, Uses::COPY_SOURCE, Uses::INDIRECT_ARGS],
            (_, false) => &[Uses::COMPUTE_READ, Uses::COPY_SOURCE],
        }
    }
}

const LASTING: [Sort; 4] = [Sort::Colour, Sort::Colour, Sort::Depth, Sort::Buffer];

/// A frame in one line per pass, for the report of a failure.
fn short(frame: &Declared, plan: &Plan) -> String {
    let mut lines = vec![String::from("frame")];
    for (index, pass) in frame.passes.iter().enumerate() {
        let position = plan.order.iter().position(|&other| other == index);
        let segment = position.and_then(|at| plan.segments.iter().position(|segment| segment.passes.contains(&at)));
        let queue = segment.map(|segment| plan.segments[segment].queue);
        let uses = frame.uses_of(index).iter().map(|used| {
            let old = if used.uses.writes() && used.needs_old { "+" } else { "" };
            format!("{}:{:?}{old}", used.resource, used.uses)
        });
        let uses = uses.collect::<Vec<_>>().join(", ");
        let essential = if pass.essential { "!" } else { "" };
        lines.push(format!("  pass {index}{essential} in segment {segment:?} {queue:?}: {uses}"));
        if let (Some(segment), Some(position)) = (segment, position) {
            lines.extend(plan.before(segment, position).iter().map(|change| format!("      before: {change:?}")));
        }
    }
    for (index, segment) in plan.segments.iter().enumerate() {
        lines.push(format!("  segment {index} waits for {:?}, older {:?}", segment.after, segment.after_older));
        lines.extend(plan.at_end(index).iter().map(|change| format!("      at its end: {change:?}")));
    }
    lines.push(format!("  offsets {:?}", plan.offsets));
    lines.join("\n")
}

/// `size` limits the number of passes and resources.
fn random_frame(dice: &mut Dice, rests: &[Rest], size: usize) -> (Declared, Vec<Option<usize>>) {
    #[derive(Clone, Copy)]
    struct State {
        sort: Sort,
        filled: bool,
        /// Written in this frame and not used since.
        fresh: bool,
    }
    let mut frame = Sketch::default();
    let (mut states, mut numbers) = (Vec::new(), Vec::new());
    for (number, (&sort, rest)) in LASTING.iter().zip(rests).enumerate() {
        let leave = if sort == Sort::Buffer { Leave::AsItIs } else { dice.pick(&[Leave::ForShaders, Leave::AsItIs]) };
        frame.resource("lasting", sort != Sort::Buffer, Origin::Lasting { rest: *rest, leave });
        states.push(State { sort, filled: rest.filled, fresh: false });
        numbers.push(Some(number));
    }
    for _ in 0..1 + dice.roll(size / 2 + 1) {
        let sort = dice.pick(&[Sort::Colour, Sort::Colour, Sort::Colour, Sort::Depth, Sort::Rate, Sort::Buffer]);
        frame.sized("transient", sort != Sort::Buffer, 64 * KB * (1 + dice.roll(6) as u64));
        states.push(State { sort, filled: false, fresh: false });
        numbers.push(None);
    }
    for _ in 0..1 + dice.roll(size) {
        let draws = dice.chance(50);
        let mut uses: Vec<UseDecl> = Vec::new();
        for _ in 0..1 + dice.roll(5) {
            let resource = dice.roll(states.len());
            if uses.iter().any(|used| used.resource == resource) {
                continue;
            }
            let state = &mut states[resource];
            let writes = dice.chance(45) || !state.filled;
            if writes && !state.sort.writes(draws).is_empty() {
                let how = dice.pick(state.sort.writes(draws));
                // Starting over is only fine when somebody used what was there.
                let needs_old = state.filled && (state.fresh || dice.chance(50));
                uses.push(UseDecl { resource, uses: how, needs_old });
                (state.filled, state.fresh) = (true, true);
            } else if state.filled {
                let mut how = dice.pick(state.sort.reads(draws));
                if dice.chance(25) {
                    how |= dice.pick(state.sort.reads(draws));
                }
                uses.push(read(resource, how));
                state.fresh = false;
            }
        }
        let pass = frame.pass("pass", &uses);
        frame.0.passes[pass].prefers_compute = !draws && dice.chance(70);
        frame.0.passes[pass].essential = dice.chance(15);
    }
    (frame.0, numbers)
}

/// Thousands of random programs of several frames, on a GPU that runs everything at once that isn't kept apart.
#[test]
fn no_random_frame_has_a_hazard() {
    const PROGRAMS: usize = 4000;
    let mut dice = Dice(0x2545_f491_4f6c_dd1d);
    let (mut on_compute, mut shared, mut waits) = (0, 0, 0);
    // Small ones first, so that a mistake shows itself in a program that can be read.
    for program in 0..PROGRAMS {
        let mut gpu = Gpu::default();
        let mut rests = [Rest::default(); LASTING.len()];
        let mut frames = Vec::new();
        for _ in 0..1 + dice.roll(5) {
            let (frame, numbers) = random_frame(&mut dice, &rests, 2 + program * 24 / PROGRAMS);
            let async_compute = dice.chance(85);
            let plan = gpu.run(&frame, &numbers, &mut rests, async_compute);
            on_compute += plan.segments.iter().filter(|segment| segment.queue == QueueKind::Compute).count();
            waits += plan.segments.iter().filter(|segment| segment.after.is_some()).count();
            let sizes = frame.resources.iter().zip(&plan.offsets).filter_map(|(resource, offset)| {
                let Origin::Transient(need) = resource.origin else { return None };
                offset.map(|_| need.size)
            });
            shared += usize::from(sizes.sum::<u64>() > plan.memory);
            frames.push(short(&frame, plan));
        }
        let frames = frames.join("\n");
        let hazards = gpu.hazards();
        let shown = hazards.iter().take(6).cloned().collect::<Vec<_>>().join("\n");
        assert!(hazards.is_empty(), "program {program}: {} hazards\n{shown}\n{frames}", hazards.len());
        let needless = gpu.needless_waits();
        assert!(needless.is_empty(), "program {program}: {needless:?}\n{frames}");
    }
    assert!(on_compute > 1000 && shared > 1000 && waits > 1000, "{on_compute} {shared} {waits}: too tame a test");
}
