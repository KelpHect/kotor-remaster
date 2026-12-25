use std::sync::{Arc, OnceLock};

use ke_gpu::{Buffer, BufferDesc, Device, Format, MemoryKind, SyncPoint};

use crate::{BufferId, Extent, Frame, GraphError, TextureId};

/// A picture of a texture on its way from the GPU to the CPU.
#[derive(Debug)]
pub struct Capture {
    copy: Copy,
    size: Extent,
    format: Format,
}

/// The contents of a buffer on their way from the GPU to the CPU.
#[derive(Debug)]
pub struct BufferCapture(Copy);

#[derive(Debug)]
struct Copy {
    device: Device,
    memory: Buffer,
    /// When the copy is done. Set when the frame goes to the GPU.
    done: Arc<OnceLock<SyncPoint>>,
}

/// A texture's largest mip level, as the CPU sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    /// Its size.
    pub size: Extent,
    /// How its texels are stored.
    pub format: Format,
    /// The texels, row after row from the top. For block-compressed formats, the blocks.
    pub texels: Vec<u8>,
}

/// Rows of a copied texture start on multiples of this.
const PITCH: u32 = 256;

impl<'f> Frame<'f> {
    /// Copies the largest mip level of a texture, as the passes so far leave it, to the CPU.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out.
    pub fn capture(&mut self, texture: TextureId<'f>) -> Result<Capture, GraphError> {
        let size = self.size_of(texture);
        // Only the depth is copied.
        let format = Some(self.format_of(texture)).filter(|format| !format.is_depth()).unwrap_or(Format::D32Float);
        let (row, rows) = rows(size, format);
        let pitch = row.next_multiple_of(PITCH);
        let copy = self.copy(u64::from(pitch) * u64::from(rows))?;
        let memory = copy.memory.clone();
        let mut pass = self.pass("capture");
        pass.keep();
        pass.copy_from(texture);
        pass.record(move |commands| commands.read_texture(texture, &memory, pitch));
        Ok(Capture { copy, size, format })
    }

    /// Copies a buffer, as the passes so far leave it, to the CPU.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out.
    pub fn capture_buffer(&mut self, buffer: BufferId<'f>) -> Result<BufferCapture, GraphError> {
        let size = self.buffer_size(buffer);
        let copy = self.copy(size)?;
        let memory = copy.memory.clone();
        let mut pass = self.pass("capture");
        pass.keep();
        pass.copy_from(buffer);
        pass.record(move |commands| commands.read_buffer(buffer, &memory, size));
        Ok(BufferCapture(copy))
    }

    fn copy(&mut self, size: u64) -> Result<Copy, GraphError> {
        let device = self.graph.device.clone();
        let desc = BufferDesc { name: "capture", size, memory: MemoryKind::Readback, shader_writes: false };
        let memory = device.create_buffer(&desc)?;
        let done = Arc::default();
        self.graph.captures.push(Arc::clone(&done));
        Ok(Copy { device, memory, done })
    }
}

impl Copy {
    fn wait(&self) -> Result<Vec<u8>, GraphError> {
        self.device.wait(*self.done.get().ok_or(GraphError::NotDrawn)?)?;
        Ok(self.memory.read_at(0, self.memory.size() as usize))
    }
}

impl Capture {
    /// Waits for the picture.
    ///
    /// # Errors
    ///
    /// Fails when the frame didn't run or the device was removed.
    pub fn wait(self) -> Result<Picture, GraphError> {
        let bytes = self.copy.wait()?;
        let (row, rows) = rows(self.size, self.format);
        let mut texels = Vec::with_capacity((row * rows) as usize);
        for start in (0..rows).map(|index| (index * row.next_multiple_of(PITCH)) as usize) {
            texels.extend_from_slice(&bytes[start..start + row as usize]);
        }
        Ok(Picture { size: self.size, format: self.format, texels })
    }
}

impl BufferCapture {
    /// Waits for the bytes.
    ///
    /// # Errors
    ///
    /// Fails when the frame didn't run or the device was removed.
    pub fn wait(self) -> Result<Vec<u8>, GraphError> {
        self.0.wait()
    }
}

impl Picture {
    /// The bytes of one texel. Only for formats that store texels one by one.
    ///
    /// # Panics
    ///
    /// Panics outside of the picture.
    pub fn texel(&self, x: u32, y: u32) -> &[u8] {
        assert!(x < self.size.width && y < self.size.height, "{x}, {y} is outside of {:?}", self.size);
        let bytes = self.format.block_bytes() as usize;
        let start = (y as usize * self.size.width as usize + x as usize) * bytes;
        &self.texels[start..start + bytes]
    }
}

/// The bytes in a row of texels or blocks, and the number of rows.
fn rows(size: Extent, format: Format) -> (u32, u32) {
    let block = format.block_size();
    (size.width.div_ceil(block) * format.block_bytes(), size.height.div_ceil(block))
}
