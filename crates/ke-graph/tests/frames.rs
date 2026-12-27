//! Frames on the software adapter, with the debug layer and its checks in the shaders. A test fails on any message.

mod common;

use common::*;
use ke_gpu::{
    BlendMode, DepthTest, Device, Format, MemoryKind, MeshDesc, OutputMode, Pacing, Pipeline, QueueKind, SwapChain,
    Texture, TextureDesc, TextureUsage,
};
use ke_graph::{
    Contents, Extent, Frame, FrameSize, Graph, GraphError, History, Kept, Picture, Shape, TextureId,
    fullscreen_pipeline,
};
use ke_jobs::Workers;
use ke_platform::{Window, WindowDesc};

const SIZE: Extent = Extent::new(40, 24);

fn graph(device: &Device) -> Graph {
    Graph::new(device, 1 << 20).expect("graph")
}

/// What the pattern shader writes.
fn expected_pattern(x: u32, y: u32, seed: u32) -> [f32; 4] {
    [x as f32, y as f32, seed as f32, (x * y % 7) as f32]
}

#[test]
fn a_compute_pass_and_a_full_screen_pass_draw_a_picture() {
    let device = open();
    let pipelines = Pipelines::new(&device, Format::Rgba8Unorm);
    let mut graph = graph(&device);

    let mut frame = graph.begin(SIZE).expect("a frame starts");
    let scene = pattern(&mut frame, &pipelines, "scene", SIZE, 5);
    let blurred = blur(&mut frame, &pipelines, scene);
    let picture = frame.texture("picture", Format::Rgba8Unorm, SIZE);
    tone_map(&mut frame, &pipelines, blurred, picture);
    let picture = frame.capture(picture).expect("memory for the picture");
    frame.run(&workers(2)).expect("the frame runs");

    let picture = picture.wait().expect("the picture arrives");
    assert_eq!((picture.size, picture.format), (SIZE, Format::Rgba8Unorm));
    for (x, y) in [(0, 0), (39, 0), (7, 11), (39, 23)] {
        let mut mean = [0.0; 3];
        for (dx, dy) in (-1..=1).flat_map(|dy| (-1..=1).map(move |dx| (dx, dy))) {
            let near = |at: u32, by: i32, size: u32| (at as i32 + by).clamp(0, size as i32 - 1) as u32;
            let texel = expected_pattern(near(x, dx, SIZE.width), near(y, dy, SIZE.height), 5);
            let weight = ((2 - dx.abs()) * (2 - dy.abs())) as f32 / 16.0;
            for (mean, value) in mean.iter_mut().zip(texel) {
                *mean += value * weight;
            }
        }
        for (value, mean) in picture.texel(x, y).iter().zip(mean) {
            let expected = mean * 0.25 / (1.0 + mean * 0.25) * 255.0;
            assert!((f32::from(*value) - expected).abs() <= 1.0, "{x}, {y}: {value}, expected {expected}");
        }
    }
    assert_clean(&device);
}

/// Pipelines for drawing rectangles with depth, and for showing a buffer.
struct DrawPipelines {
    depth: Pipeline,
    rows: Pipeline,
}

impl DrawPipelines {
    fn new(device: &Device) -> Self {
        let depth = MeshDesc {
            name: "quad",
            amplification: None,
            mesh: &shaders::TEST_QUAD_MS,
            pixel: None,
            colors: &[],
            depth_format: Some(Format::D32Float),
            depth: DepthTest::Write,
            blend: BlendMode::Opaque,
            two_sided: true,
        };
        let show = &shaders::TEST_ROWS_PS;
        Self {
            depth: device.create_mesh_pipeline(&depth).expect("depth pipeline"),
            rows: fullscreen_pipeline(device, "rows", show, &[Format::Rgba32Float], BlendMode::Alpha)
                .expect("full-screen pipeline"),
        }
    }
}

/// A frame with everything in it: draws with depth, compute beside them, a chain of textures that share memory, a buffer,
/// blending over an older result, and a history that goes on from frame to frame.
fn full_frame<'f>(
    frame: &mut Frame<'f>,
    pipelines: &Pipelines,
    draw: &'f DrawPipelines,
    history: &Texture,
    turn: u32,
) -> TextureId<'f> {
    let size = frame.drawing();
    let depth = frame.texture("depth", Format::D32Float, size);
    let mut pass = frame.pass("prepass");
    pass.depth(depth, Contents::Clear(()));
    pass.record(move |commands| {
        commands.pipeline(&draw.depth);
        for step in 0..4 {
            let at = step as f32 * 0.125;
            commands.push(&Quad { from: [-1.0 + at, -at], to: [at, 1.0 - at], depth: 0.25 + at });
            commands.dispatch_mesh([1, 1, 1]);
        }
    });

    // Beside the passes after it, if the compute queue is allowed.
    let mut noise = frame.texture("noise", Format::Rgba32Float, size);
    let mut pass = frame.pass("noise");
    pass.prefer_compute_queue();
    let push = Pattern { target: pass.write(noise), seed: turn, size };
    pass.dispatch(&pipelines.pattern, &push, size.groups(8));
    for step in 0..3 {
        let target = frame.texture(("filtered noise", step), Format::Rgba32Float, size);
        let mut pass = frame.pass(("filter", step));
        pass.prefer_compute_queue();
        let push = Blur { source: pass.read(noise), target: pass.write(target), size };
        pass.dispatch(&pipelines.blur, &push, size.groups(8));
        noise = target;
    }

    let mut scene = pattern(frame, pipelines, "scene", size, 100 + turn);
    for _ in 0..4 {
        scene = blur(frame, pipelines, scene);
    }
    let rows = frame.buffer("rows", u64::from(size.height) * 4);
    let mut pass = frame.pass("rows");
    let push = Rows { source: pass.read(noise), target: pass.write(rows), size };
    pass.dispatch(&pipelines.rows, &push, [size.height, 1, 1]);

    let mut pass = frame.pass("show rows");
    let push = ShowRows { rows: pass.read(rows), depth: pass.read(depth), scale: 0.0625 };
    pass.color(scene, Contents::Keep);
    pass.fullscreen(&draw.rows, &push);

    let history = frame.import_texture("history", history);
    let mut pass = frame.pass("accumulate");
    let target = if turn == 0 { pass.write(history) } else { pass.modify(history) };
    let push = Blend { source: pass.read(scene), target, size, share: if turn == 0 { 1.0 } else { 0.25 } };
    pass.dispatch(&pipelines.blend, &push, size.groups(8));
    history
}

fn history(device: &Device, size: Extent) -> Texture {
    let desc = TextureDesc {
        name: "history",
        format: Format::Rgba32Float,
        width: size.width,
        height: size.height,
        usage: TextureUsage::SAMPLED | TextureUsage::STORAGE,
        ..Default::default()
    };
    device.create_texture(&desc).expect("texture")
}

/// Draws some frames and returns what the last one looks like, and on which queues its passes ran.
fn draw_frames(
    device: &Device,
    pipelines: &Pipelines,
    draw: &DrawPipelines,
    workers: &Workers,
    async_compute: bool,
    scramble: bool,
) -> (Picture, Vec<QueueKind>) {
    let history = history(device, SIZE);
    let mut graph = graph(device);
    graph.set_async_compute(async_compute);
    graph.scramble_leftovers(scramble).expect("a pipeline");
    let mut last = None;
    for turn in 0..5 {
        let mut frame = graph.begin(SIZE).expect("a frame starts");
        let result = full_frame(&mut frame, pipelines, draw, &history, turn);
        last = Some(frame.capture(result).expect("memory for the picture"));
        frame.run(workers).expect("the frame runs");
    }
    let picture = last.expect("frames were drawn").wait().expect("the picture arrives");
    // Another frame picks up the times of the first ones.
    for _ in 0..3 {
        graph.begin(SIZE).expect("a frame starts").run(workers).expect("an empty frame runs too");
    }
    let queues = graph.times().iter().map(|time| time.queue).collect();
    (picture, queues)
}

/// How two pictures of numbers differ.
fn difference(a: &Picture, b: &Picture) -> Option<String> {
    let (a, b) = (floats(&a.texels), floats(&b.texels));
    let differ: Vec<usize> = (0..a.len()).filter(|&at| a[at].to_bits() != b[at].to_bits()).collect();
    let first = differ.first()?;
    let largest = differ.iter().map(|&at| (a[at] - b[at]).abs()).fold(0.0, f32::max);
    let at = (first / 4 % SIZE.width as usize, first / 4 / SIZE.width as usize, first % 4);
    Some(format!("{} numbers, by {largest} at most, first {at:?}: {} and {}", differ.len(), a[*first], b[*first]))
}

#[test]
fn the_picture_is_the_same_with_any_number_of_threads_and_queues() {
    let device = open();
    let pipelines = Pipelines::new(&device, Format::Rgba8Unorm);
    let draw = DrawPipelines::new(&device);
    let draw_with = |threads, async_compute, scramble| {
        draw_frames(&device, &pipelines, &draw, &workers(threads), async_compute, scramble)
    };
    let (expected, queues) = draw_with(0, false, false);
    assert!(!queues.is_empty() && queues.iter().all(|queue| *queue == QueueKind::Direct));
    let values = floats(&expected.texels);
    assert!(values.iter().all(|value| value.is_finite()) && values.iter().any(|value| *value != values[0]));
    let ways = [(0, true, false), (1, false, true), (4, true, true), (7, false, false), (7, true, true)];
    for (threads, async_compute, scramble) in ways {
        let (picture, queues) = draw_with(threads, async_compute, scramble);
        let found = difference(&expected, &picture);
        assert_eq!(found, None, "{threads} threads, async compute {async_compute}, scrambled leftovers {scramble}");
        assert_eq!(queues.contains(&QueueKind::Compute), async_compute);
    }
    assert_clean(&device);
}

/// The mistake that made the picture differ on another machine: a pass says that it writes a texture anew, and its shader
/// reads what is in there.
#[test]
fn scrambled_leftovers_show_a_pass_that_relies_on_them() {
    let device = open();
    let pipelines = Pipelines::new(&device, Format::Rgba8Unorm);
    let mut graph = graph(&device);
    graph.scramble_leftovers(true).expect("a pipeline");
    let mut result = |share: f32| {
        let mut frame = graph.begin(SIZE).expect("a frame starts");
        let source = pattern(&mut frame, &pipelines, "source", SIZE, 4);
        let mixed = frame.texture("mixed", Format::Rgba32Float, SIZE);
        let mut pass = frame.pass("mix");
        let push = Blend { source: pass.read(source), target: pass.write(mixed), size: SIZE, share };
        pass.dispatch(&pipelines.blend, &push, SIZE.groups(8));
        // A target that the pass promises to cover, and does.
        let shown = frame.texture("shown", Format::Rgba8Unorm, SIZE);
        tone_map(&mut frame, &pipelines, source, shown);
        let (mixed, shown) = (frame.capture(mixed).expect("memory"), frame.capture(shown).expect("memory"));
        frame.run(&workers(0)).expect("the frame runs");
        assert_eq!(shown.wait().expect("the picture arrives").texel(0, 0)[2], 128, "4 at a quarter of the exposure");
        floats(&mixed.wait().expect("the picture arrives").texels)
    };
    let honest = result(1.0);
    assert_eq!(honest[4 * 40 * 3 + 4 * 5..][..4], expected_pattern(5, 3, 4), "a pass that starts anew");
    assert!(result(0.5).iter().all(|value| value.is_nan()), "one that mixes with leftovers");
    assert_clean(&device);
}

#[test]
fn a_history_goes_on_from_frame_to_frame() {
    let device = open();
    let pipelines = Pipelines::new(&device, Format::Rgba8Unorm);
    let history = history(&device, SIZE);
    let mut graph = graph(&device);
    let workers = workers(1);
    let mut expected = 0.0;
    for turn in 0..6 {
        let mut frame = graph.begin(SIZE).expect("a frame starts");
        let source = pattern(&mut frame, &pipelines, "source", SIZE, turn);
        let sum = frame.import_texture("history", &history);
        let mut pass = frame.pass("accumulate");
        let target = if turn == 0 { pass.write(sum) } else { pass.modify(sum) };
        let share = if turn == 0 { 1.0 } else { 0.5 };
        let push = Blend { source: pass.read(source), target, size: SIZE, share };
        pass.dispatch(&pipelines.blend, &push, SIZE.groups(8));
        expected += (turn as f32 - expected) * share;
        let picture = frame.capture(sum).expect("memory for the picture");
        frame.run(&workers).expect("the frame runs");
        let texel = floats(picture.wait().expect("the picture arrives").texel(9, 4));
        assert_eq!(texel, [9.0, 4.0, expected, 1.0], "frame {turn}");
    }
    assert_clean(&device);
}

#[test]
fn a_history_shows_the_last_frame_unless_it_was_told_to_forget() {
    let device = open();
    let pipelines = Pipelines::new(&device, Format::Rgba8Unorm);
    let mut graph = graph(&device);
    let workers = workers(2);
    let color = TextureUsage::SAMPLED | TextureUsage::STORAGE;
    let mut colors = History::new("colors", Format::Rgba32Float, color);
    let mut depths = History::new("depths", Format::D32Float, TextureUsage::SAMPLED | TextureUsage::DEPTH);
    // Draws a frame with this number in both, and returns the numbers and the size that were there before.
    let mut turn = |graph: &mut Graph, colors: &mut History, size: Extent, number: u32| {
        let mut frame = graph.begin(size).expect("a frame starts");
        let [color, depth] = [&mut *colors, &mut depths].map(|it| it.next(&mut frame, size).expect("memory"));
        let mut pass = frame.pass("pattern");
        let push = Pattern { target: pass.write(color.now), seed: number, size };
        pass.dispatch(&pipelines.pattern, &push, size.groups(8));
        let mut pass = frame.pass("depth");
        pass.depth(depth.now, Contents::Clear(()));
        pass.record(|_| ());
        let depth = depth.before.map(|before| frame.capture(before).expect("memory for the depth"));
        let color = color.before.map(|before| frame.capture(before).expect("memory for the picture"));
        frame.run(&workers).expect("the frame runs");
        let depth = depth.map(|depth| floats(depth.wait().expect("the depth arrives").texel(0, 0))[0]);
        color.map(|color| {
            let picture = color.wait().expect("the picture arrives");
            assert_eq!(depth, Some(0.0), "cleared in the last frame");
            assert_eq!(floats(picture.texel(3, 2)), expected_pattern(3, 2, floats(picture.texel(3, 2))[2] as u32));
            (floats(picture.texel(3, 2))[2], picture.size)
        })
    };
    assert_eq!(turn(&mut graph, &mut colors, SIZE, 1), None, "nothing was there before the first frame");
    assert_eq!(turn(&mut graph, &mut colors, SIZE, 2), Some((1.0, SIZE)));
    let small = SIZE.divided_by(2);
    assert_eq!(turn(&mut graph, &mut colors, small, 3), Some((2.0, SIZE)), "the size of the last frame");
    assert_eq!(turn(&mut graph, &mut colors, small, 4), Some((3.0, small)));
    colors.forget();
    assert_eq!(turn(&mut graph, &mut colors, small, 5), None, "forgotten");
    assert_eq!(turn(&mut graph, &mut colors, small, 6), Some((5.0, small)));
    graph.begin(small).expect("a frame starts").run(&workers).expect("an empty frame runs too");
    assert_eq!(turn(&mut graph, &mut colors, small, 7), None, "a frame didn't ask for it");

    // A frame that isn't drawn leaves nothing behind.
    let mut frame = graph.begin(small).expect("a frame starts");
    let Kept { before, .. } = colors.next(&mut frame, small).expect("memory");
    assert!(before.is_some());
    drop(frame);
    assert_eq!(turn(&mut graph, &mut colors, small, 8), None);
    assert_clean(&device);
}

#[test]
fn buffers_and_depth_can_be_captured_too() {
    let device = open();
    let pipelines = Pipelines::new(&device, Format::Rgba8Unorm);
    let draw = DrawPipelines::new(&device);
    let mut graph = graph(&device);
    let mut frame = graph.begin(SIZE).expect("a frame starts");
    let source = pattern(&mut frame, &pipelines, "source", SIZE, 1);
    let rows = frame.buffer("rows", u64::from(SIZE.height) * 4);
    let mut pass = frame.pass("rows");
    let push = Rows { source: pass.read(source), target: pass.write(rows), size: SIZE };
    pass.dispatch(&pipelines.rows, &push, [SIZE.height, 1, 1]);
    let depth = frame.texture("depth", Format::D32FloatS8, SIZE);
    let mut pass = frame.pass("clear");
    pass.depth(depth, Contents::Clear(()));
    pass.record(|_| ());
    let near = frame.texture("near", Format::D32Float, SIZE);
    let mut pass = frame.pass("quad");
    pass.depth(near, Contents::Clear(()));
    pass.record(|commands| {
        commands.pipeline(&draw.depth);
        commands.push(&Quad { from: [-1.0, -1.0], to: [0.0, 1.0], depth: 0.75 });
        commands.dispatch_mesh([1, 1, 1]);
    });
    let (rows, depth) = (frame.capture_buffer(rows).expect("memory"), frame.capture(depth).expect("memory"));
    let near = frame.capture(near).expect("memory");
    frame.run(&workers(0)).expect("the frame runs");

    let expected = |y| (0..SIZE.width).map(|x| expected_pattern(x, y, 1).iter().sum::<f32>()).sum::<f32>();
    let expected: Vec<f32> = (0..SIZE.height).map(expected).collect();
    assert_eq!(floats(&rows.wait().expect("the bytes arrive")), expected);
    let depth = depth.wait().expect("the picture arrives");
    assert_eq!(depth.format, Format::D32Float);
    assert!(floats(&depth.texels).iter().all(|value| *value == 0.0), "cleared to the far plane");
    let near = near.wait().expect("the picture arrives");
    assert_eq!(floats(&[near.texel(3, 7), near.texel(30, 7)].concat()), [0.75, 0.0], "a quad on the left half");
    assert_clean(&device);
}

#[test]
fn any_texture_can_be_found_and_shown() {
    let device = open();
    let layers = compute(&device, &shaders::TEST_LAYERS_CS);
    let draw = DrawPipelines::new(&device);
    let mut graph = graph(&device);
    let size = Extent::new(16, 16);
    let clears = [
        (("clear", 0), Format::Rgba8Unorm, [0.2, 0.4, 0.6, 1.0]),
        (("clear", 1), Format::R16Float, [0.6, 0.0, 0.0, 0.0]),
        (("clear", 2), Format::Rg16Float, [-1.0, 1.0, 0.0, 0.0]),
        (("clear", 3), Format::R32Uint, [0.0; 4]),
    ];
    let arrays = [("array", 4, false), ("cube", 6, true)];
    // Every texture is shown in a frame of its own, chosen by its name as a tool would do it.
    let mut look = |name: &str| {
        let mut frame = graph.begin(SIZE).expect("a frame starts");
        for (name, format, value) in clears {
            let texture = frame.texture(name, format, size);
            let mut pass = frame.pass("clear");
            pass.color(texture, Contents::Clear(value));
            pass.record(|_| ());
        }
        for (name, count, cube) in arrays {
            let texture = frame.texture(name, Format::Rgba8Unorm, Shape { layers: count, cube, ..size.into() });
            let mut pass = frame.pass("fill");
            let push = Layers { target: pass.write(texture), size };
            let [x, y, _] = size.groups(8);
            pass.dispatch(&layers, &push, [x, y, count.into()]);
        }
        let depth = frame.texture("depth", Format::D32Float, size);
        let mut pass = frame.pass("depth");
        pass.depth(depth, Contents::Clear(()));
        pass.record(|commands| {
            commands.pipeline(&draw.depth);
            commands.push(&Quad { from: [-1.0, -1.0], to: [0.0, 1.0], depth: 1.0 / 256.0 });
            commands.dispatch_mesh([1, 1, 1]);
        });

        assert!(frame.find_texture("nothing like it").is_none() && frame.find_buffer(name).is_none());
        let texture = frame.find_texture(name).expect("it was declared");
        let target = frame.texture("target", Format::Rgba8Unorm, SIZE);
        frame.show(texture, target).expect("a pipeline");
        let picture = frame.capture(target).expect("memory for the picture");
        frame.run(&workers(0)).expect("the frame runs");
        let picture = picture.wait().expect("the picture arrives");
        let shown = |x: f32| -> [u8; 3] {
            let texel = picture.texel((x * SIZE.width as f32) as u32, SIZE.height / 2);
            [texel[0], texel[1], texel[2]]
        };
        [0.03, 0.2, 0.45, 0.53, 0.7, 0.97].map(shown)
    };
    assert_eq!(look("clear 0"), [[51, 102, 153]; 6], "colours as they are");
    assert_eq!(look("clear 1"), [[153; 3]; 6], "one number is grey");
    assert_eq!(look("clear 2"), [[0, 255, 128]; 6], "two numbers can be negative");
    assert_eq!(look("clear 3"), [[0; 3]; 6], "no number is black");
    let (near, far) = ([128; 3], [0; 3]);
    assert_eq!(look("depth"), [near, near, near, far, far, far], "a factor of 256 is half of the scale");
    let grey = |layer: u8| [layer * 32; 3];
    // Each quarter is one layer, and the left half of every layer is black.
    assert_eq!(look("array"), [[0; 3], grey(1), grey(2), [0; 3], grey(3), grey(4)]);
    // Around the horizon lie four of the six faces.
    let cube = look("cube");
    let faces = [1, 3, 2, 4].map(|face| cube.contains(&grey(face)));
    assert!(faces.iter().filter(|seen| **seen).count() >= 2, "{cube:?}");
    let names: Vec<String> = graph.resources().iter().map(|resource| resource.name.to_string()).collect();
    assert_eq!(names[..2], ["clear 0", "clear 1"]);
    let target = graph.resources().last().expect("the last frame had resources");
    assert_eq!(target.texture, Some((Format::Rgba8Unorm, SIZE.into())));
    assert!(target.memory.is_some_and(|(_, bytes)| bytes >= 40 * 24 * 4));
    assert_clean(&device);
}

#[test]
fn every_pass_is_timed() {
    let device = open();
    let pipelines = Pipelines::new(&device, Format::Rgba8Unorm);
    let mut graph = graph(&device);
    let workers = workers(1);
    for _ in 0..4 {
        let mut frame = graph.begin(SIZE).expect("a frame starts");
        let scene = pattern(&mut frame, &pipelines, "scene", SIZE, 1);
        let unused = blur(&mut frame, &pipelines, scene);
        let _ = blur(&mut frame, &pipelines, unused);
        let _ = frame.capture(scene).expect("memory for the picture");
        frame.run(&workers).expect("the frame runs");
    }
    let names: Vec<String> = graph.times().iter().map(|time| time.name.to_string()).collect();
    assert_eq!(names, ["pattern", "capture"], "passes that were dropped take no time");
    let [pattern, capture] = graph.times() else { panic!("two passes") };
    assert!(!pattern.gpu.is_zero() && !pattern.cpu.is_zero());
    assert!(pattern.start.is_zero() && capture.start >= pattern.gpu, "{pattern:?} {capture:?}");
    assert_clean(&device);
}

#[test]
fn a_changing_drawing_size_needs_no_special_case() {
    let device = open();
    let pipelines = Pipelines::new(&device, Format::Rgba8Unorm);
    let mut graph = graph(&device);
    let workers = workers(2);
    for step in 0..9 {
        // The scene shrinks and grows while the display stays.
        let drawing = Extent::new(24 + 8 * (step % 3), 16 + 4 * (step % 3));
        let mut frame = graph.begin(FrameSize { drawing, display: SIZE }).expect("a frame starts");
        let (drawing, display) = (frame.drawing(), frame.display());
        let scene = pattern(&mut frame, &pipelines, "scene", drawing, step);
        let blurred = blur(&mut frame, &pipelines, scene);
        let shown = frame.texture("shown", Format::Rgba8Unorm, display);
        tone_map(&mut frame, &pipelines, blurred, shown);
        let (scene, shown) = (frame.capture(scene).expect("memory"), frame.capture(shown).expect("memory"));
        frame.run(&workers).expect("the frame runs");
        let scene = scene.wait().expect("the picture arrives");
        assert_eq!(scene.size, drawing);
        let (x, y) = (drawing.width - 1, drawing.height - 1);
        assert_eq!(floats(scene.texel(x, y)), expected_pattern(x, y, step));
        assert_eq!(shown.wait().expect("the picture arrives").size, SIZE);
    }
    assert_clean(&device);
}

#[test]
fn mistakes_are_errors_and_the_next_frame_works() {
    let device = open();
    let pipelines = Pipelines::new(&device, Format::Rgba8Unorm);
    let mut graph = graph(&device);
    let workers = workers(0);
    let plain = TextureDesc { name: "plain", width: SIZE.width, height: SIZE.height, ..Default::default() };
    let plain = device.create_texture(&plain).expect("texture");

    type Mistake<'a> = &'a dyn Fn(&mut Frame<'_>);
    let mistakes: [(Mistake<'_>, &str); 7] = [
        (
            &|frame| {
                let scene = frame.texture("scene", Format::Rgba32Float, SIZE);
                let _ = blur(frame, &pipelines, scene);
                let _ = frame.capture(scene);
            },
            "pass \"blur\" needs \"scene\", which nobody wrote",
        ),
        (
            &|frame| {
                let target = frame.import_texture("target", &plain);
                let mut pass = frame.pass("write");
                let push = Pattern { target: pass.write(target), seed: 0, size: SIZE };
                pass.dispatch(&pipelines.pattern, &push, [1, 1, 1]);
            },
            "pass \"write\" needs \"target\" to be created with TextureUsage::STORAGE",
        ),
        (
            &|frame| {
                let scene = pattern(frame, &pipelines, "scene", SIZE, 0);
                let mut pass = frame.pass("feedback");
                let push = Blur { source: pass.read(scene), target: pass.write(scene), size: SIZE };
                pass.dispatch(&pipelines.blur, &push, [1, 1, 1]);
            },
            "pass \"feedback\" uses \"scene\" in two ways that exclude each other",
        ),
        (
            &|frame| {
                let _ = frame.pass("forgotten");
            },
            "pass \"forgotten\" has no work",
        ),
        (
            &|frame| {
                let mut pass = frame.pass("draw");
                let (large, small) = {
                    pass.keep();
                    pass.record(|_| ());
                    (frame.texture("large", Format::Rgba8Unorm, SIZE), Extent::new(8, 8))
                };
                let small = frame.texture("small", Format::Rgba8Unorm, small);
                let mut pass = frame.pass("two sizes");
                pass.color(large, Contents::Replace);
                pass.color(small, Contents::Replace);
                pass.record(|_| ());
            },
            "the attachments of pass \"two sizes\" have different sizes",
        ),
        (
            &|frame| {
                let scene = pattern(frame, &pipelines, "scene", SIZE, 0);
                let copy = frame.texture("copy", Format::Rgba32Float, SIZE);
                let mut pass = frame.pass("copy");
                pass.keep();
                pass.copy_to(copy, Contents::Replace);
                pass.record(move |commands| commands.copy_texture(scene, copy));
            },
            "the commands of pass \"copy\" use \"scene\" in a way it didn't declare",
        ),
        (
            &|frame| {
                let scene = pattern(frame, &pipelines, "scene", SIZE, 0);
                let target = frame.texture("target", Format::Rgba8Unorm, SIZE);
                let mut pass = frame.pass("shade");
                let push = ToneMap { source: pass.read_in(ke_gpu::Stages::COMPUTE, scene), exposure: 1.0 };
                pass.color(target, Contents::Replace);
                pass.fullscreen(&pipelines.tone_map, &push);
            },
            "pass \"shade\" declares a use of \"scene\" that none of its commands can have",
        ),
    ];
    for (mistake, message) in mistakes {
        let mut frame = graph.begin(SIZE).expect("a frame starts");
        mistake(&mut frame);
        let error = frame.run(&workers).expect_err(message);
        assert_eq!(error.to_string(), message);
    }

    let mut frame = graph.begin(SIZE).expect("a frame starts");
    let scene = pattern(&mut frame, &pipelines, "scene", SIZE, 3);
    let lost = frame.capture(scene).expect("memory for the picture");
    drop(frame);
    assert!(matches!(lost.wait(), Err(GraphError::NotDrawn)));
    let mut frame = graph.begin(SIZE).expect("a frame starts");
    let scene = pattern(&mut frame, &pipelines, "scene", SIZE, 3);
    let picture = frame.capture(scene).expect("memory for the picture");
    frame.run(&workers).expect("the frame runs");
    assert_eq!(floats(picture.wait().expect("the picture arrives").texel(1, 1)), expected_pattern(1, 1, 3));
    assert_clean(&device);
}

#[test]
fn a_window_shows_what_the_graph_draws() {
    let device = open();
    let desc = WindowDesc { title: "test", size: [320, 200], full_screen: false };
    let window = Window::open(&desc, |_| ()).expect("a hidden window");
    let mut chain = SwapChain::new(&device, window.handle(), [320, 200], OutputMode::Sdr).expect("swap chain");
    let pipelines = Pipelines::new(&device, Format::Bgra8Unorm);
    let mut graph = graph(&device);
    let workers = workers(1);
    for size in [[320, 200], [200, 120]] {
        chain.resize(size).expect("nobody holds an image any more");
        for _ in 0..4 {
            assert!(chain.wait_ready(std::time::Duration::from_secs(300)), "a frame slot becomes free");
            let mut frame = graph.begin(Extent::from(size)).expect("a frame starts");
            let size = frame.display();
            let scene = pattern(&mut frame, &pipelines, "scene", size, 1);
            let output = frame.output(chain.current());
            tone_map(&mut frame, &pipelines, scene, output);
            frame.run(&workers).expect("the frame runs");
            chain.present(Pacing::Immediate).expect("present");
        }
    }
    drop(chain);
    assert_clean(&device);
}

#[test]
fn a_buffer_lasts_from_one_frame_to_the_next() {
    let device = open();
    let pipelines = Pipelines::new(&device, Format::Rgba8Unorm);
    let desc = ke_gpu::BufferDesc { name: "sums", size: 96, memory: MemoryKind::Gpu, shader_writes: true };
    let sums = device.create_buffer(&desc).expect("buffer");
    let mut graph = graph(&device);
    let workers = workers(0);
    let mut frame = graph.begin(SIZE).expect("a frame starts");
    let source = pattern(&mut frame, &pipelines, "source", SIZE, 2);
    let target = frame.import_buffer("sums", &sums);
    let mut pass = frame.pass("rows");
    let push = Rows { source: pass.read(source), target: pass.write(target), size: SIZE };
    pass.dispatch(&pipelines.rows, &push, [SIZE.height, 1, 1]);
    frame.run(&workers).expect("the frame runs");
    let mut frame = graph.begin(SIZE).expect("a frame starts");
    let sums = frame.import_buffer("sums", &sums);
    let bytes = frame.capture_buffer(sums).expect("memory for the bytes");
    frame.run(&workers).expect("the frame runs");
    let first: f32 = (0..SIZE.width).map(|x| expected_pattern(x, 0, 2).iter().sum::<f32>()).sum();
    assert_eq!(floats(&bytes.wait().expect("the bytes arrive"))[0], first);
    assert_clean(&device);
}

/// The same as in `scramble.rs`.
const NONSENSE: u32 = 0x7fc0_dead;

#[test]
fn data_goes_into_parts_of_a_lasting_buffer() {
    let device = open();
    let desc = ke_gpu::BufferDesc { name: "table", size: 40, memory: MemoryKind::Gpu, shader_writes: false };
    let table = device.create_buffer(&desc).expect("buffer");
    let mut graph = graph(&device);
    graph.scramble_leftovers(true).expect("a pipeline");
    let mut send = |contents, parts: &[(u64, &[u32])]| {
        let mut frame = graph.begin(SIZE).expect("a frame starts");
        let target = frame.import_buffer("table", &table);
        let upload = |words: &[u32]| {
            let bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
            frame.upload(&bytes).expect("there is room")
        };
        let parts: Vec<_> = parts.iter().map(|&(offset, words)| (offset, upload(words))).collect();
        let mut pass = frame.pass("send");
        pass.copy_to(target, contents);
        pass.record(move |commands| {
            parts.iter().for_each(|(offset, data)| commands.copy_upload(data, target, *offset))
        });
        let copy = frame.capture_buffer(target).expect("memory for the bytes");
        frame.run(&workers(0)).expect("the frame runs");
        let bytes = copy.wait().expect("the bytes arrive");
        bytes.as_chunks().0.iter().map(|word| u32::from_le_bytes(*word)).collect::<Vec<_>>()
    };
    let started = send(Contents::Replace, &[(0, &[1, 2, 3, 4]), (32, &[5])]);
    assert_eq!(
        started,
        [1, 2, 3, 4, NONSENSE, NONSENSE, NONSENSE, NONSENSE, 5, NONSENSE],
        "the rest was never written"
    );
    let changed = send(Contents::Keep, &[(4, &[6, 7]), (36, &[8])]);
    assert_eq!(changed, [1, 6, 7, 4, NONSENSE, NONSENSE, NONSENSE, NONSENSE, 5, 8]);
    assert_clean(&device);
}
