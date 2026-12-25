use ke_gpu::{
    Buffer, BufferDesc, ComputeDesc, Device, Format, MemoryKind, Pipeline, Texture, TextureDesc, TextureUsage,
    ViewIndex, shader_data,
};
use ke_graph::{Extent, Frame, TextureId};

use crate::RenderError;
use crate::shaders::water::STORE_CS;

/// Brings pictures that the processor has made to the graphics card.
#[derive(Debug)]
pub(super) struct Store {
    device: Device,
    pipeline: Pipeline,
}

/// A picture with four numbers for every point, in layers.
#[derive(Debug)]
pub(super) struct Stored {
    pub(super) texture: Texture,
    /// The numbers, until they are in the texture.
    waiting: Option<Buffer>,
}

shader_data! {
    struct Push { numbers: ViewIndex, offset: u32, target: ViewIndex, columns: u32, rows: u32, layers: u32 }
}

impl Store {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let pipeline = device.create_compute_pipeline(&ComputeDesc { name: STORE_CS.name, shader: &STORE_CS })?;
        Ok(Self { device: device.clone(), pipeline })
    }

    /// Makes a picture of at least two layers. The numbers go row by row and layer by layer.
    pub(super) fn picture(
        &self,
        name: &str,
        format: Format,
        size: [usize; 2],
        numbers: &[[f32; 4]],
    ) -> Result<Stored, RenderError> {
        let layers = numbers.len() / (size[0] * size[1]);
        let texture = self.device.create_texture(&TextureDesc {
            name,
            format,
            width: size[0] as u32,
            height: size[1] as u32,
            layers: layers as u16,
            usage: TextureUsage::SAMPLED | TextureUsage::STORAGE,
            ..Default::default()
        })?;
        let bytes: Vec<u8> = numbers.as_flattened().iter().flat_map(|number| number.to_le_bytes()).collect();
        let desc = BufferDesc { name, size: bytes.len() as u64, memory: MemoryKind::Upload, shader_writes: false };
        let buffer = self.device.create_buffer(&desc)?;
        buffer.write_at(0, &bytes);
        Ok(Stored { texture, waiting: Some(buffer) })
    }

    /// The picture in this frame. The first time adds the pass that fills it.
    pub(super) fn send<'f>(&self, frame: &mut Frame<'f>, name: &'static str, stored: &mut Stored) -> TextureId<'f> {
        let target = frame.import_texture(name, &stored.texture);
        if let Some(buffer) = stored.waiting.take() {
            let size = Extent::new(stored.texture.width(), stored.texture.height());
            let layers = u32::from(stored.texture.layers());
            let mut pass = frame.pass("water: store");
            let push = Push {
                numbers: buffer.read_view(),
                offset: 0,
                target: pass.write(target),
                columns: size.width,
                rows: size.height,
                layers,
            };
            let [x, y, _] = size.groups(8);
            pass.dispatch(&self.pipeline, &push, [x, y, layers]);
        }
        target
    }
}
