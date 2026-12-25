//! Random programs on the software adapter. Whatever a program does, its result must not depend on how many threads record
//! it, on which queue its passes run, or on what the memory held before.
//!
//! The planner has the same test with a GPU on paper, which finds every missing wait. This one runs the whole way: views,
//! memory, barriers and queues as Direct3D sees them.

mod common;

use common::*;
use ke_gpu::{
    BlendMode, Buffer, BufferDesc, DepthTest, Device, DeviceDesc, Format, MemoryKind, MeshDesc, Pipeline, Rest,
    Texture, TextureDesc, TextureUsage, Validation, ViewIndex, shader_data,
};
use ke_graph::{BufferId, Contents, Extent, Frame, Graph, TextureId, fullscreen_pipeline};
use ke_jobs::Workers;

shader_data! {
    /// The constants of `test_mix.hlsli`.
    struct Mix {
        target: ViewIndex,
        source: ViewIndex,
        size: Extent,
        source_size: Extent,
        kind: u32,
        seed: u32,
        rounds: u32,
    }

    struct Mode {
        flags: u32,
    }
}

const TO_BUFFER: u32 = 1;
const KEEP: u32 = 2;

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 20) as u32 % sides
    }

    fn chance(&mut self, percent: u32) -> bool {
        self.roll(100) < percent
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Sort {
    Numbers,
    Depth,
    Buffer,
}

/// One pass of a program. Resources go by number: first those that last, then those of the frame.
#[derive(Clone, Copy, Debug)]
struct Step {
    target: usize,
    source: Option<usize>,
    /// Adds to what is in the target.
    keeps: bool,
    /// Draws instead of computing.
    draws: bool,
    copies: bool,
    beside: bool,
    seed: u32,
    /// How much longer than necessary it takes.
    rounds: u32,
}

#[derive(Clone, Debug)]
struct Program {
    /// The kinds and sizes of all resources of a frame.
    resources: Vec<(Sort, Extent)>,
    frames: Vec<Vec<Step>>,
}

/// The first resources last from frame to frame.
const LASTING: [(Sort, Extent); 3] =
    [(Sort::Numbers, Extent::new(33, 20)), (Sort::Numbers, Extent::new(16, 16)), (Sort::Buffer, Extent::new(64, 4))];

fn random_program(dice: &mut Dice) -> Program {
    let mut resources = LASTING.to_vec();
    for _ in 0..3 + dice.roll(8) {
        let sort = [Sort::Numbers, Sort::Numbers, Sort::Depth, Sort::Buffer][dice.roll(4) as usize];
        let size = Extent::new([8, 16, 33, 64][dice.roll(4) as usize], [4, 16, 40][dice.roll(3) as usize]);
        resources.push((sort, size));
    }
    let mut lasting_filled = [false; LASTING.len()];
    let mut frames = Vec::new();
    for _ in 0..4 {
        // Whether each resource holds anything, and whether somebody used that.
        let mut filled = lasting_filled.to_vec();
        filled.resize(resources.len(), false);
        let mut fresh = vec![false; resources.len()];
        let mut steps = Vec::new();
        for _ in 0..4 + dice.roll(14) {
            let target = dice.roll(resources.len() as u32) as usize;
            let source = dice.roll(resources.len() as u32) as usize;
            let sort = resources[target].0;
            // Drawing depth reads nothing.
            let source = Some(source).filter(|&source| filled[source] && source != target && sort != Sort::Depth);
            let same = source.is_some_and(|source| resources[source] == resources[target]);
            let copies = same && dice.chance(30);
            let draws = !copies && (sort == Sort::Depth || sort == Sort::Numbers && dice.chance(35));
            // Drawing and copying start anew, which is only fine if somebody used what was there.
            let keeps = filled[target] && (fresh[target] || dice.chance(60));
            if keeps && (draws || copies) {
                continue;
            }
            steps.push(Step {
                target,
                source,
                keeps,
                draws,
                copies,
                beside: !draws && dice.chance(60),
                seed: dice.roll(1 << 30),
                rounds: if dice.chance(25) { 1 + dice.roll(400) } else { 0 },
            });
            (filled[target], fresh[target]) = (true, true);
            if let Some(source) = source {
                fresh[source] = false;
            }
        }
        // Everything that was made goes into the result.
        for source in 1..resources.len() {
            if filled[source] {
                let keeps = filled[0];
                let step = Step {
                    target: 0,
                    source: Some(source),
                    keeps,
                    draws: false,
                    copies: false,
                    beside: false,
                    seed: 1,
                    rounds: 0,
                };
                steps.push(step);
                filled[0] = true;
            }
        }
        lasting_filled.copy_from_slice(&filled[..LASTING.len()]);
        frames.push(steps);
    }
    Program { resources, frames }
}

struct Tools {
    device: Device,
    mix: Pipeline,
    draw: Pipeline,
    depth: Pipeline,
}

impl Tools {
    fn new() -> Self {
        // Without the checks in shaders, which would make the queues take turns.
        let sdk = std::path::PathBuf::from(env!("KE_DIRECTX_SDK"));
        let device = Device::new(&DeviceDesc { validation: Validation::Calls, ..software(&sdk) })
            .expect("the software adapter meets the requirements");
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
        Self {
            mix: compute(&device, &shaders::TEST_MIX_CS),
            draw: fullscreen_pipeline(&device, "mix", &shaders::TEST_MIX_PS, &[Format::R32Uint], BlendMode::Opaque)
                .expect("full-screen pipeline"),
            depth: device.create_mesh_pipeline(&depth).expect("depth pipeline"),
            device,
        }
    }
}

/// How a program is run.
#[derive(Clone, Copy, Debug)]
struct Way {
    threads: usize,
    async_compute: bool,
    scramble: bool,
}

#[derive(Clone, Copy)]
enum Id<'f> {
    Texture(TextureId<'f>),
    Buffer(BufferId<'f>),
}

/// The lasting resources of one run.
struct Kept {
    large: Texture,
    small: Texture,
    buffer: Buffer,
}

fn run(tools: &Tools, program: &Program, way: Way) -> Vec<u8> {
    let texture = |name, size: Extent| {
        let usage = TextureUsage::SAMPLED | TextureUsage::STORAGE | TextureUsage::RENDER_TARGET;
        let (width, height) = (size.width, size.height);
        let desc = TextureDesc { name, format: Format::R32Uint, width, height, usage, ..Default::default() };
        tools.device.create_texture(&desc).expect("texture")
    };
    let size = u64::from(LASTING[2].1.width * LASTING[2].1.height) * 4;
    let desc = BufferDesc { name: "buffer", size, memory: MemoryKind::Gpu, shader_writes: true };
    let kept = Kept {
        large: texture("large", LASTING[0].1),
        small: texture("small", LASTING[1].1),
        buffer: tools.device.create_buffer(&desc).expect("buffer"),
    };
    assert_eq!(kept.large.rest(), Rest::default());
    let workers = Workers::new(way.threads).expect("threads start");
    let mut graph = Graph::new(&tools.device, 1 << 20).expect("graph");
    graph.set_async_compute(way.async_compute);
    graph.scramble_leftovers(way.scramble).expect("a pipeline");
    let mut result = None;
    for steps in &program.frames {
        let mut frame = graph.begin(Extent::new(64, 64)).expect("a frame starts");
        let ids = declare(&mut frame, program, &kept);
        for step in steps {
            add_pass(&mut frame, tools, program, &ids, step);
        }
        let Id::Texture(sum) = ids[0] else { unreachable!("the first one is a texture") };
        result = Some(frame.capture(sum).expect("memory for the result"));
        frame.run(&workers).expect("the frame runs");
    }
    result.expect("there were frames").wait().expect("the result arrives").texels
}

fn declare<'f>(frame: &mut Frame<'f>, program: &Program, kept: &Kept) -> Vec<Id<'f>> {
    let mut ids = vec![
        Id::Texture(frame.import_texture("large", &kept.large)),
        Id::Texture(frame.import_texture("small", &kept.small)),
        Id::Buffer(frame.import_buffer("buffer", &kept.buffer)),
    ];
    for &(sort, size) in &program.resources[LASTING.len()..] {
        ids.push(match sort {
            Sort::Numbers => Id::Texture(frame.texture("numbers", Format::R32Uint, size)),
            Sort::Depth => Id::Texture(frame.texture("depth", Format::D32Float, size)),
            Sort::Buffer => Id::Buffer(frame.buffer("bytes", u64::from(size.width * size.height) * 4)),
        });
    }
    ids
}

fn add_pass<'f>(frame: &mut Frame<'f>, tools: &'f Tools, program: &Program, ids: &[Id<'f>], step: &Step) {
    let Step { target, source, keeps, draws, copies, beside, seed, rounds } = *step;
    let (sort, size) = program.resources[target];
    let mut pass = frame.pass("step");
    if beside {
        pass.prefer_compute_queue();
    }
    if copies {
        let from = ids[source.expect("a copy has a source")];
        match (from, ids[target]) {
            (Id::Texture(from), Id::Texture(to)) => {
                pass.copy_from(from);
                pass.copy_to(to, Contents::Replace);
                pass.record(move |commands| commands.copy_texture(from, to));
            }
            (Id::Buffer(from), Id::Buffer(to)) => {
                pass.copy_from(from);
                pass.copy_to(to, Contents::Replace);
                let bytes = u64::from(size.width * size.height) * 4;
                pass.record(move |commands| commands.copy_buffer(from, 0, to, 0, bytes));
            }
            _ => unreachable!("only equal resources are copied"),
        }
        return;
    }
    if sort == Sort::Depth {
        let Id::Texture(target) = ids[target] else { unreachable!("depth is a texture") };
        pass.depth(target, Contents::Clear(()));
        // The depths are exact, and which one wins depends on the seed.
        let depth = (1 + seed % 8) as f32 / 8.0;
        pass.record(move |commands| {
            commands.pipeline(&tools.depth);
            commands.push(&Quad { from: [-1.0, -1.0], to: [0.5, 0.5], depth });
            commands.dispatch_mesh([1, 1, 1]);
        });
        return;
    }
    let (kind, source_size, source) = match source.map(|source| (program.resources[source], ids[source])) {
        None => (0, size, ViewIndex::NONE),
        Some(((Sort::Numbers, size), Id::Texture(id))) => (1, size, pass.read(id)),
        Some(((Sort::Depth, size), Id::Texture(id))) => (2, size, pass.read(id)),
        Some(((_, size), Id::Buffer(id))) => (3, Extent::new(size.width * size.height, 1), pass.read(id)),
        Some(_) => unreachable!("the kinds match the resources"),
    };
    let mut push = Mix { target: ViewIndex::NONE, source, size, source_size, kind, seed, rounds };
    match ids[target] {
        Id::Texture(target) if draws => {
            pass.color(target, Contents::Replace);
            pass.fullscreen(&tools.draw, &push);
        }
        id => {
            push.target = match (id, keeps) {
                (Id::Texture(id), true) => pass.modify(id),
                (Id::Texture(id), false) => pass.write(id),
                (Id::Buffer(id), true) => pass.modify(id),
                (Id::Buffer(id), false) => pass.write(id),
            };
            let to_buffer = if sort == Sort::Buffer { TO_BUFFER } else { 0 };
            pass.constants(&Mode { flags: to_buffer | if keeps { KEEP } else { 0 } });
            pass.dispatch(&tools.mix, &push, size.groups(8));
        }
    }
}

const PLAIN: Way = Way { threads: 0, async_compute: false, scramble: false };

const WAYS: [Way; 4] = [
    Way { threads: 0, async_compute: true, scramble: false },
    Way { threads: 3, async_compute: true, scramble: true },
    Way { threads: 2, async_compute: false, scramble: true },
    Way { threads: 1, async_compute: true, scramble: false },
];

fn compare(seed: u64, programs: usize) {
    let tools = Tools::new();
    let mut dice = Dice(seed);
    let mut different = std::collections::HashSet::new();
    for number in 0..programs {
        let program = random_program(&mut dice);
        let expected = run(&tools, &program, PLAIN);
        for way in WAYS {
            let result = run(&tools, &program, way);
            assert!(result == expected, "program {number} of seed {seed:#x}, {way:?}: another result\n{program:#?}");
        }
        different.insert(expected);
        assert_clean(&tools.device);
    }
    assert!(different.len() > programs * 9 / 10, "the programs hardly do anything");
}

#[test]
fn random_programs_give_the_same_result_whatever_way_they_run() {
    compare(0x5eed_0001_c0de_cafe, 25);
}

#[test]
#[ignore = "runs for minutes"]
fn thousands_of_random_programs_give_the_same_result() {
    for seed in 1..=40 {
        compare(0x9e37_79b9_7f4a_7c15_u64.wrapping_mul(seed), 50);
    }
}
