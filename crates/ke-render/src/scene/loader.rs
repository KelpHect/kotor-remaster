use std::ops::Range;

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
    /// Textures that get another picture, and what the memory with it holds.
    repainted: Vec<(Texture, Buffer, Vec<CopyRows>)>,
}

/// Where the rows of a level start in a buffer, and how far apart they are.
type CopyRows = (u64, u32);

impl Loader {
    pub(crate) fn new(device: &Device) -> Self {
        Self { device: device.clone(), list: None, arriving: Vec::new(), repainted: Vec::new() }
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

    /// Makes the textures of an asset from its data: one, or for an animation one for each picture.
    pub(crate) fn textures(
        &mut self,
        name: &str,
        asset: &ke_assets::Texture,
        data: &[u8],
    ) -> Result<Vec<Texture>, GpuError> {
        let layers = asset.arrangement.count();
        let (staging, wider) = self.stage_texture(asset, data)?;
        match asset.arrangement {
            Arrangement::Single | Arrangement::Cube => {
                Ok(vec![self.texture(name, asset, &staging, wider, 0..layers)?])
            }
            Arrangement::Frames { .. } => {
                (0..layers).map(|layer| self.texture(name, asset, &staging, wider, layer..layer + 1)).collect()
            }
        }
    }

    /// Gives a texture of one layer another picture. `data` is that of the asset with this picture.
    pub(crate) fn repaint(
        &mut self,
        texture: &Texture,
        asset: &ke_assets::Texture,
        data: &[u8],
    ) -> Result<(), GpuError> {
        let (staging, wider) = self.stage_texture(asset, data)?;
        let rows =
            |level: usize| (asset.place(0, level).start as u64 * wider, asset.levels[level].row_pitch * wider as u32);
        self.repainted.push((texture.clone(), staging, (0..asset.levels.len()).map(rows).collect()));
        Ok(())
    }

    /// Memory with the data of a texture, and how many times as many bytes it has there.
    fn stage_texture(&self, asset: &ke_assets::Texture, data: &[u8]) -> Result<(Buffer, u64), GpuError> {
        // Gray has to become four bytes, because shaders would read a single one as red.
        if asset.format == TextureFormat::Gray8 {
            Ok((self.stage(&spread(data))?, 4))
        } else {
            Ok((self.stage(data)?, 1))
        }
    }

    /// Makes a texture from some layers of an asset. Its bytes in `staging` are `wider` times as many as in the asset.
    fn texture(
        &mut self,
        name: &str,
        asset: &ke_assets::Texture,
        staging: &Buffer,
        wider: u64,
        layers: Range<u32>,
    ) -> Result<Texture, GpuError> {
        let texture = self.device.create_texture(&TextureDesc {
            name,
            format: match asset.format {
                TextureFormat::Gray8 | TextureFormat::Rgba8 => Format::Rgba8Unorm,
                TextureFormat::Bc1 => Format::Bc1Unorm,
                TextureFormat::Bc3 => Format::Bc3Unorm,
                TextureFormat::Bc7 => Format::Bc7Unorm,
            },
            width: asset.width,
            height: asset.height,
            layers: layers.len() as u16,
            mips: asset.levels.len() as u16,
            cube: asset.arrangement == Arrangement::Cube,
            usage: TextureUsage::SAMPLED,
            ..Default::default()
        })?;
        let list = self.list()?;
        for (place, layer) in (0..).zip(layers) {
            for (mip, level) in asset.levels.iter().enumerate() {
                let start = asset.place(layer, mip).start as u64 * wider;
                let pitch = level.row_pitch * wider as u32;
                list.copy_to_texture(staging, start, pitch, &texture, mip as u16, place);
            }
        }
        self.arriving.push(texture.clone());
        Ok(texture)
    }

    /// Sends off what was made since the last time. Everything that is drawn after this sees it.
    pub(crate) fn send(&mut self) -> Result<(), GpuError> {
        let direct = self.device.queue(QueueKind::Direct);
        if let Some(list) = self.list.take() {
            let copied = self.device.queue(QueueKind::Copy).submit(&self.device, vec![list.finish()?])?;
            direct.wait_for(&self.device, copied)?;
        }
        if self.arriving.is_empty() && self.repainted.is_empty() {
            return Ok(());
        }
        // The queue has waited already, and nothing in this list reads them. Only their layout has to change.
        let mut list = self.device.command_list(QueueKind::Direct)?;
        let changed = |texture, from, to| Transition {
            resource: Resource::Texture(texture),
            wait: Uses::NONE,
            flush: Uses::NONE,
            hold: Uses::NONE,
            reveal: Uses::NONE,
            from,
            to,
        };
        let (for_shaders, for_copies) = (Layout::ShaderRead(Reach::Both), Layout::CopyDest(Reach::Both));
        list.transitions(self.arriving.iter().map(|texture| changed(texture, Layout::Common, for_shaders)));
        // The frames before this one are drawn when the queue gets here, and those after it wait for it.
        list.transitions(self.repainted.iter().map(|(texture, ..)| Transition {
            hold: Uses::COPY_DEST,
            reveal: Uses::COPY_DEST,
            ..changed(texture, for_shaders, for_copies)
        }));
        for (texture, staging, levels) in &self.repainted {
            for (mip, (start, pitch)) in (0..).zip(levels) {
                list.copy_to_texture(staging, *start, *pitch, texture, mip, 0);
            }
        }
        list.transitions(self.repainted.iter().map(|(texture, ..)| Transition {
            wait: Uses::COPY_DEST,
            flush: Uses::COPY_DEST,
            ..changed(texture, for_copies, for_shaders)
        }));
        direct.submit(&self.device, vec![list.finish()?])?;
        self.arriving.clear();
        self.repainted.clear();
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
