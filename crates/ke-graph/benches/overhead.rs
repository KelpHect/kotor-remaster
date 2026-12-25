//! What the graph costs the processor in a frame of 100 passes: `cargo bench -p ke-graph`.
//!
//! Runs on the software adapter, whose own work goes on beside it and is not part of the numbers.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use ke_gpu::{AdapterChoice, ComputeDesc, Device, DeviceDesc, Format, Pipeline, Validation, ViewIndex, shader_data};
use ke_graph::{Contents, Extent, Frame, Graph, TextureId};
use ke_jobs::Workers;

mod shaders {
    include!(concat!(env!("OUT_DIR"), "/shaders.rs"));
}

shader_data! {
    struct Blur {
        source: ViewIndex,
        target: ViewIndex,
        size: Extent,
    }
}

const SIZE: Extent = Extent::new(16, 16);
const FRAMES: usize = 300;

/// 25 rounds of a pass that draws with depth, one that computes from both, one beside the drawing, and one that adds to an
/// older result: 100 passes with 101 textures and about 300 uses.
fn declare<'f>(frame: &mut Frame<'f>, blur: &Pipeline) {
    let mut last: Option<TextureId<'f>> = None;
    for round in 0..25 {
        let depth = frame.texture(("depth", round), Format::D32Float, SIZE);
        let color = frame.texture(("color", round), Format::Rgba16Float, SIZE);
        let mut pass = frame.pass(("draw", round));
        if let Some(last) = last {
            pass.read(last);
        }
        pass.color(color, Contents::Clear([0.0; 4]));
        pass.depth(depth, Contents::Clear(()));
        pass.record(|_| ());

        let lit = frame.texture(("lit", round), Format::Rgba16Float, SIZE);
        let mut pass = frame.pass(("light", round));
        pass.read(depth);
        let push = Blur { source: pass.read(color), target: pass.write(lit), size: SIZE };
        pass.dispatch(blur, &push, SIZE.groups(8));

        let beside = frame.texture(("beside", round), Format::Rgba16Float, SIZE);
        let mut pass = frame.pass(("beside", round));
        if round % 5 == 0 {
            pass.prefer_compute_queue();
        }
        let push = Blur { source: pass.read(color), target: pass.write(beside), size: SIZE };
        pass.dispatch(blur, &push, SIZE.groups(8));

        let mut pass = frame.pass(("add", round));
        let push = Blur { source: pass.read(beside), target: pass.modify(lit), size: SIZE };
        pass.dispatch(blur, &push, SIZE.groups(8));
        last = Some(lit);
    }
    if let Some(last) = last {
        let mut pass = frame.pass("use");
        pass.keep();
        pass.read(last);
        pass.record(|_| ());
    }
}

fn main() {
    let sdk = PathBuf::from(env!("KE_DIRECTX_SDK"));
    let device = Device::new(&DeviceDesc {
        adapter: AdapterChoice::Software(Some(sdk.join("microsoft.direct3d.warp/build/native/bin/x64/d3d10warp.dll"))),
        validation: Validation::Off,
        pipeline_cache: None,
        dump_folder: None,
        video_budget: None,
        agility: Some(sdk.join("microsoft.direct3d.d3d12/build/native/bin/x64")),
    })
    .expect("the software adapter meets the requirements");
    let blur = ComputeDesc { name: "blur", shader: &shaders::TEST_BLUR_CS };
    let blur = device.create_compute_pipeline(&blur).expect("compute pipeline");
    println!("microseconds for a frame of 101 passes, median of {FRAMES}");
    println!("threads | declare |    plan |    bind |  record |  submit");
    for threads in [0, 3, 7] {
        let workers = Workers::new(threads).expect("threads start");
        let mut graph = Graph::new(&device, 1 << 20).expect("graph");
        let mut times: [Vec<Duration>; 5] = Default::default();
        for _ in 0..FRAMES {
            let mut frame = graph.begin(SIZE).expect("a frame starts");
            let started = Instant::now();
            declare(&mut frame, &blur);
            let declared = started.elapsed();
            frame.run(&workers).expect("the frame runs");
            let own = graph.overhead();
            for (times, time) in times.iter_mut().zip([declared, own.plan, own.bind, own.record, own.submit]) {
                times.push(time);
            }
        }
        let medians = times.map(|mut times| {
            times.sort_unstable();
            format!("{:7.1}", times[times.len() / 2].as_secs_f64() * 1e6)
        });
        println!("{:7} | {}", threads + 1, medians.join(" | "));
    }
}
