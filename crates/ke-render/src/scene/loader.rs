use ke_assets::{Arrangement, TextureFormat};
use ke_gpu::{
    Buffer, BufferDesc, CommandList, Device, Format, GpuError, Layout, MemoryKind, QueueKind, Reach, Resource, Texture,
    TextureDesc, TextureUsage, Transition, Uses,
};

/// Brings assets to the graphics card. The copy queue does it, beside the drawing.
#[derive(Debug)]
pub(crate) struct Loader {
    device: Device,
    /// Copies that weren't sent yet.
    list: Option<CommandList>,
    /// Textures that shaders can't read yet.
    arriving: Vec<Texture>,
}

impl Loader {
    pub(crate) fn new(device: &Device) -> Self {
        Self { device: device.clone(), list: None, arriving: Vec::new() }
    }

    /// Makes a buffer with this content.
    pub(crate) fn buffer(&mut self, name: &str, content: &[u8]) -> Result<Buffer, GpuError> {
        let size = content.len() as u64;
        let desc = BufferDesc { name, size, memory: MemoryKind::Gpu, shader_writes: false };
        let buffer = self.device.create_buffer(&desc)?;
        let staging = self.stage(content)?;
        self.list()?.copy_buffer(&staging, 0, &buffer, 0, size);
        Ok(buffer)
    }

    /// Makes a texture from an asset and its data.
    pub(crate) fn texture(&mut self, name: &str, asset: &ke_assets::Texture, data: &[u8]) -> Result<Texture, GpuError> {
        let layers = asset.arrangement.count();
        let texture = self.device.create_texture(&TextureDesc {
            name,
            format: match asset.format {
                TextureFormat::Gray8 | TextureFormat::Rgba8 => Format::Rgba8Unorm,
                TextureFormat::Bc1 => Format::Bc1Unorm,
                TextureFormat::Bc3 => Format::Bc3Unorm,
            },
            width: asset.width,
            height: asset.height,
            layers: layers as u16,
            mips: asset.levels.len() as u16,
            cube: asset.arrangement == Arrangement::Cube,
            usage: TextureUsage::SAMPLED,
            ..Default::default()
        })?;
        // Gray has to become four bytes, because shaders would read a single one as red.
        let wider = if asset.format == TextureFormat::Gray8 { 4 } else { 1 };
        let staging = if wider == 1 { self.stage(data)? } else { self.stage(&spread(data))? };
        let list = self.list()?;
        for layer in 0..layers {
            for (mip, level) in asset.levels.iter().enumerate() {
                let start = asset.place(layer, mip).start as u64 * wider;
                let pitch = level.row_pitch * wider as u32;
                list.copy_to_texture(&staging, start, pitch, &texture, mip as u16, layer as u16);
            }
        }
        self.arriving.push(texture.clone());
        Ok(texture)
    }

    /// Sends off what was made since the last time. Everything that is drawn after this sees it.
    pub(crate) fn send(&mut self) -> Result<(), GpuError> {
        let Some(list) = self.list.take() else { return Ok(()) };
        let copied = self.device.queue(QueueKind::Copy).submit(&self.device, vec![list.finish()?])?;
        let direct = self.device.queue(QueueKind::Direct);
        direct.wait_for(&self.device, copied)?;
        if self.arriving.is_empty() {
            return Ok(());
        }
        // The queue has waited already, and nothing in this list reads them. Only their layout has to change.
        let mut list = self.device.command_list(QueueKind::Direct)?;
        list.transitions(self.arriving.iter().map(|texture| Transition {
            resource: Resource::Texture(texture),
            wait: Uses::NONE,
            flush: Uses::NONE,
            hold: Uses::NONE,
            reveal: Uses::NONE,
            from: Layout::Common,
            to: Layout::ShaderRead(Reach::Both),
        }));
        direct.submit(&self.device, vec![list.finish()?])?;
        self.arriving.clear();
        Ok(())
    }

    fn list(&mut self) -> Result<&mut CommandList, GpuError> {
        if self.list.is_none() {
            self.list = Some(self.device.command_list(QueueKind::Copy)?);
        }
        Ok(self.list.as_mut().expect("it was made above"))
    }

    /// Memory that the copies read. The device keeps it until they are done.
    fn stage(&self, content: &[u8]) -> Result<Buffer, GpuError> {
        let size = content.len() as u64;
        let desc = BufferDesc { name: "staging", size, memory: MemoryKind::Upload, shader_writes: false };
        let staging = self.device.create_buffer(&desc)?;
        staging.write_at(0, content);
        Ok(staging)
    }
}

/// Red, green and blue from one byte each. Rows and levels stay multiples of what a copy needs.
fn spread(gray: &[u8]) -> Vec<u8> {
    gray.iter().flat_map(|value| [*value, *value, *value, 255]).collect()
}
