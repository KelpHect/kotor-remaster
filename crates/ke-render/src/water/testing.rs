//! What the tests of the water share: the software adapter with every check of Direct3D, and a look into pictures.

use std::path::PathBuf;

use ke_gpu::{AdapterChoice, ComputeDesc, Device, DeviceDesc, Format, Pipeline, Validation, ViewIndex, shader_data};
use ke_graph::{Capture, Extent, Frame, Graph, TextureId};
use ke_jobs::Workers;
use ke_math::Vec2;

use crate::shaders::water::TEST_LAYERS_CS;

pub(super) struct Bench {
    pub(super) device: Device,
    pub(super) graph: Graph,
    pub(super) workers: Workers,
    put_below_each_other: Pipeline,
}

/// Four numbers for every point of every layer.
pub(super) type Layers = Vec<Vec<[f32; 4]>>;

shader_data! {
    struct Push { source: ViewIndex, target: ViewIndex }
}

impl Bench {
    pub(super) fn new() -> Self {
        let sdk = PathBuf::from(env!("KE_DIRECTX_SDK"));
        let warp = sdk.join("microsoft.direct3d.warp/build/native/bin/x64/d3d10warp.dll");
        let device = Device::new(&DeviceDesc {
            adapter: AdapterChoice::Software(Some(warp)),
            validation: Validation::CallsAndShaders,
            agility: Some(sdk.join("microsoft.direct3d.d3d12/build/native/bin/x64")),
            ..Default::default()
        })
        .expect("the software adapter meets the requirements");
        let desc = ComputeDesc { name: "layers", shader: &TEST_LAYERS_CS };
        Self {
            put_below_each_other: device.create_compute_pipeline(&desc).expect("the driver takes the shader"),
            graph: Graph::new(&device, 64 << 20).expect("a graph"),
            workers: Workers::new(3).expect("threads start"),
            device,
        }
    }

    /// Runs a frame and returns the layers of the pictures that it hands out.
    pub(super) fn look<const N: usize>(
        &mut self,
        passes: impl for<'f> FnOnce(&mut Frame<'f>) -> [TextureId<'f>; N],
    ) -> [Layers; N] {
        let mut frame = self.graph.begin(Extent::new(64, 64)).expect("a frame starts");
        let pictures = passes(&mut frame);
        let captures: [(Capture, usize); N] = pictures.map(|picture| {
            let shape = frame.shape_of(picture);
            let layers = u32::from(shape.layers);
            let size = Extent::new(shape.size.width, shape.size.height * layers);
            let copy = frame.texture("layers", Format::Rgba32Float, size);
            let mut pass = frame.pass("layers");
            let push = Push { source: pass.read(picture), target: pass.write(copy) };
            let [x, y, _] = shape.size.groups(8);
            pass.dispatch(&self.put_below_each_other, &push, [x, y, layers]);
            (frame.capture(copy).expect("memory is left"), (shape.size.width * shape.size.height) as usize)
        });
        frame.run(&self.workers).expect("the passes fit together");
        captures.map(|(capture, points)| {
            let picture = capture.wait().expect("the frame ran");
            let number =
                |texel: &[u8; 16], i: usize| f32::from_le_bytes(std::array::from_fn(|byte| texel[i * 4 + byte]));
            let texels = picture.texels.as_chunks::<16>().0.iter();
            let numbers: Vec<[f32; 4]> = texels.map(|texel| std::array::from_fn(|i| number(texel, i))).collect();
            numbers.chunks(points).map(<[_]>::to_vec).collect()
        })
    }

    /// Checks that Direct3D had nothing to complain about.
    pub(super) fn assert_clean(&self) {
        let messages = self.device.take_messages().into_iter().filter(|message| message.is_problem);
        let problems: Vec<String> = messages.map(|message| message.text).collect();
        assert!(problems.is_empty(), "the debug layer complained:\n{}", problems.join("\n"));
    }
}

/// Still water, 20 m wide, that stands at a level over ground that lies two metres below.
pub(super) fn pond(store: &super::store::Store, level: f32) -> super::frame::CardBody {
    let body = super::Body {
        name: "pond".to_owned(),
        kind: super::Kind::Pool,
        meshes: Vec::new(),
        level,
        liquid: "clear".to_owned(),
        exposure: 0.1,
        depth: 2.0,
        bed: super::Body::SAND,
        room_light: None,
        shore: super::Shore::default(),
    };
    let cell = super::Cell { level, depth: 2.0, shore: 5.0, edge: 5.0, modelled: 1.0, ..super::Cell::default() };
    let ground = super::Ground { origin: Vec2::splat(-10.0), cell: 2.5, size: [8, 8], cells: vec![cell; 64] };
    super::frame::CardBody::new(store, &body, super::Liquid::default(), &ground, true).expect("memory is left")
}
