use ke_gpu::{
    BlendMode, ComputeDesc, DepthTest, Device, Format, MeshDesc, Pipeline, SamplerIndex, Texture, TextureDesc,
    TextureUsage, ViewIndex, shader_data,
};
use ke_graph::{Contents, Extent, Frame, TextureId};

use super::waves::WavePictures;
use crate::RenderError;
use crate::shaders::water::{CAUSTICS_MS, CAUSTICS_PS, HALVE_CS, STACK_CS};

/// Makes pictures of the light that waves gather below them, for the two smallest squares of waves in three depths each.
///
/// They repeat as the waves do, so they serve every place of an area.
#[derive(Debug)]
pub(super) struct Caustics {
    net: Pipeline,
    stack: Pipeline,
    halve: Pipeline,
    pictures: Texture,
}

shader_data! {
    struct Net { slopes: ViewIndex, cascade: u32, repeats: SamplerIndex, shift: f32 }
    struct Stack { source: ViewIndex, target: ViewIndex, size: u32, columns: u32 }
    struct Halve { sizes: [u32; 4], more_sizes: [u32; 3] }
}

const SIZE: u32 = 256;
const LEVELS: u16 = 7;

/// How deep below the waves the light is caught, in shares of the side of their square. The same in light.hlsli.
const DEPTHS: [f32; 3] = [0.08, 0.25, 0.7];

/// A surface that is steeper by this much bends light coming from above by a quarter of it: water slows light by a third.
const BENDS: f32 = 0.25;

/// How many groups of the mesh shader make a net. The same in caustics.ms.hlsl.
const GROUPS: u32 = 16 * 16;

impl Caustics {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let compute = |shader| device.create_compute_pipeline(&ComputeDesc { name: "water: caustics", shader });
        Ok(Self {
            net: device.create_mesh_pipeline(&MeshDesc {
                name: "water: caustics",
                amplification: None,
                mesh: &CAUSTICS_MS,
                pixel: Some(&CAUSTICS_PS),
                colors: &[Format::R16Float],
                depth_format: None,
                depth: DepthTest::default(),
                blend: BlendMode::Premultiplied,
                two_sided: true,
            })?,
            stack: compute(&STACK_CS)?,
            halve: compute(&HALVE_CS)?,
            pictures: device.create_texture(&TextureDesc {
                name: "water: caustics",
                format: Format::R16Float,
                width: SIZE,
                height: SIZE,
                layers: 2 * DEPTHS.len() as u16,
                mips: LEVELS,
                usage: TextureUsage::SAMPLED | TextureUsage::STORAGE,
                ..Default::default()
            })?,
        })
    }

    /// Adds the passes for the waves of a frame. `squares` are the numbers of the two squares.
    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        waves: &WavePictures<'f>,
        squares: [u32; 2],
        repeats: SamplerIndex,
    ) -> TextureId<'f> {
        let columns = DEPTHS.len() as u32;
        let count = 2 * columns;
        let side_by_side = Extent::new(columns * SIZE, 2 * SIZE);
        let nets = frame.texture("water: caught light", Format::R16Float, side_by_side);
        let mut pass = frame.pass("water: caught light");
        let slopes = pass.read(waves.slopes);
        pass.color(nets, Contents::Clear([0.0; 4]));
        let net = self.net.clone();
        pass.record(move |commands| {
            commands.pipeline(&net);
            for (row, cascade) in (0..).zip(squares) {
                for (column, depth) in (0..).zip(DEPTHS) {
                    commands.viewport([column * SIZE, row * SIZE], [SIZE; 2]);
                    commands.push(&Net { slopes, cascade, repeats, shift: depth * BENDS });
                    commands.dispatch_mesh([GROUPS, 1, 1]);
                }
            }
        });

        let pictures = frame.import_texture("water: caustics", &self.pictures);
        let mut pass = frame.pass("water: caustics");
        let push = Stack { source: pass.read(nets), target: pass.write(pictures), size: SIZE, columns };
        pass.dispatch(&self.stack, &push, [SIZE / 8, SIZE / 8, count]);
        let mut pass = frame.pass("water: smaller caustics");
        let _ = pass.modify(pictures);
        let [a, b, c, d, more_sizes @ ..] =
            std::array::from_fn::<u32, 7, _>(|mip| pass.mip(pictures, mip as u16).raw());
        pass.dispatch(&self.halve, &Halve { sizes: [a, b, c, d], more_sizes }, [SIZE / 64, SIZE / 64, count]);
        pictures
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::water::Wind;
    use crate::water::spectrum::Spectrum;
    use crate::water::store::Store;
    use crate::water::testing::Bench;
    use crate::water::waves::Waves;

    #[test]
    fn waves_gather_the_light_below_them_and_lose_none() {
        let mut bench = Bench::new();
        let store = Store::new(&bench.device).expect("the driver takes the shader");
        let mut waves = Waves::new(&bench.device).expect("the driver takes the shaders");
        let wind = Wind { speed: 5.0, direction: 0.0, fetch: 60.0 };
        waves.set(&store, Spectrum { wind, swell: None, depth: 20.0 }, true).expect("memory is left");
        let caustics = Caustics::new(&bench.device).expect("the driver takes the shaders");
        let sampler = ke_gpu::SamplerDesc {
            filter: ke_gpu::Filter::Linear,
            outside: [ke_gpu::Outside::Repeat; 2],
            sampling: ke_gpu::Sampling::Value,
        };
        let repeats = bench.device.sampler(sampler).expect("a sampler is free");
        let [light] = bench.look(|frame| {
            let pictures = waves.add(frame, &store, 12.0).expect("waves were set");
            [caustics.add(frame, &pictures, [2, 3], repeats)]
        });
        assert_eq!(light.len(), 6);
        let contrasts: Vec<f32> = light
            .iter()
            .enumerate()
            .map(|(layer, points)| {
                let mean = points.iter().map(|point| point[0]).sum::<f32>() / points.len() as f32;
                assert!((mean - 1.0).abs() < 0.04, "picture {layer} has {mean} of the light");
                assert!(points.iter().all(|point| point[0] > 0.0), "picture {layer} has a hole");
                (points.iter().map(|point| (point[0] - mean).powi(2)).sum::<f32>() / points.len() as f32).sqrt()
            })
            .collect();
        for depths in contrasts.chunks(3) {
            assert!(depths[0] < depths[1] && depths[1] > 0.15, "the light comes together further down: {contrasts:?}");
        }
        bench.assert_clean();
    }
}
