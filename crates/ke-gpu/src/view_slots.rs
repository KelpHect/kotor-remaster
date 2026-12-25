use crate::descriptor::ViewIndex;
use crate::device::Dropped;
use crate::resource::ViewOf;
use crate::{Buffer, Device, Result, Texture};

/// Places in the program's descriptor heap whose views can be exchanged.
///
/// A shader is handed the index of a place before it is known what the place will show. The render graph uses that for
/// resources that get their memory after all passes were declared.
#[derive(Debug)]
pub struct ViewSlots {
    device: Device,
    slots: Vec<ViewIndex>,
}

/// What a shader sees through a place in the descriptor heap.
#[derive(Clone, Copy, Debug)]
pub enum View<'a> {
    /// All mip levels and layers of a texture, to sample or load.
    Texture(&'a Texture),
    /// One mip level of a texture, to read and write.
    TextureWrite(&'a Texture, u16),
    /// A buffer, as a `ByteAddressBuffer`.
    Buffer(&'a Buffer),
    /// A buffer, as a `RWByteAddressBuffer`.
    BufferWrite(&'a Buffer),
}

impl ViewSlots {
    /// No places yet.
    pub fn new(device: &Device) -> Self {
        Self { device: device.clone(), slots: Vec::new() }
    }

    /// The index of place number `slot` for shaders. The first call for a number reserves it.
    ///
    /// # Errors
    ///
    /// Fails when the descriptor heap is full.
    pub fn index(&mut self, slot: usize) -> Result<ViewIndex> {
        while self.slots.len() <= slot {
            self.slots.push(self.device.0.descriptors.view(|_| ())?);
        }
        Ok(self.slots[slot])
    }

    /// Makes a reserved place show `view`.
    ///
    /// The GPU must have finished all work that looks through this place.
    ///
    /// # Panics
    ///
    /// Panics when the place was never reserved, or the resource wasn't made for such a view.
    pub fn show(&self, slot: usize, view: View<'_>) {
        let handle = self.device.0.descriptors.view_handle(self.slots[slot]);
        match view {
            View::Texture(texture) => {
                assert!(texture.sampled_view().is_some(), "the texture wasn't made for sampling");
                self.device.write_view(texture.raw(), ViewOf::Sampled(texture.desc()), handle);
            }
            View::TextureWrite(texture, mip) => {
                assert!(texture.storage_view(mip).is_some(), "the texture wasn't made for shaders to write mip {mip}");
                self.device.write_view(texture.raw(), ViewOf::Storage(texture.desc(), mip), handle);
            }
            View::Buffer(buffer) => self.device.write_view(buffer.raw(), ViewOf::ReadBuffer(buffer.size()), handle),
            View::BufferWrite(buffer) => {
                assert!(buffer.write_view().is_some(), "the buffer wasn't made for shaders to write");
                self.device.write_view(buffer.raw(), ViewOf::WriteBuffer(buffer.size()), handle);
            }
        }
    }
}

impl Drop for ViewSlots {
    fn drop(&mut self) {
        let views = self.slots.drain(..).map(ViewIndex::raw).collect();
        self.device.discard(Dropped { views, ..Default::default() });
    }
}
