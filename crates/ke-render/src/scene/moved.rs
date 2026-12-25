//! The vertices that don't stay where their node is: those of skins, which follow several bones, and of cloth, which swings.
//!
//! A compute pass writes them for every frame. Those of the last frame stay for one more, so that the motion of every point is
//! known. A mesh shader finds them through [`PartRow`](super::PartRow) and `load_vertex` in `vertex.hlsli`.

mod skin;

use ke_gpu::{Buffer, BufferDesc, Device, MemoryKind, ViewIndex};
use ke_graph::{BufferId, Frame};
use ke_math::Affine3;

use crate::RenderError;
use crate::rows::Slots;
use skin::Skins;

/// The room for moved vertices, and what has to be moved in a frame.
#[derive(Debug)]
pub(crate) struct MovedVertices {
    slots: Slots,
    /// The vertices of this frame and the last one, in turns.
    buffers: Option<[Buffer; 2]>,
    /// Counts the frames. An even one writes the first buffer.
    frame: u64,
    /// The first frame that wrote into these buffers.
    first_frame: u64,
    /// Whether a pass of this frame has written into them.
    is_written: bool,
    skins: Skins,
}

/// Some neighbouring vertices of a [`MovedVertices`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VertexRange {
    pub(crate) first: u32,
    pub(crate) count: u32,
}

/// The moved vertices of a frame and of the one before.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MovedBuffers<'f> {
    pub(crate) now: BufferId<'f>,
    pub(crate) before: BufferId<'f>,
}

impl MovedVertices {
    /// The bytes of a vertex: `MovedVertex` in `vertex.hlsli`.
    const VERTEX: u64 = 24;

    pub(crate) fn new(device: &Device) -> Result<Self, RenderError> {
        Ok(Self {
            slots: Slots::default(),
            buffers: None,
            frame: 0,
            first_frame: 0,
            is_written: false,
            skins: Skins::new(device)?,
        })
    }

    /// Makes room for vertices.
    pub(crate) fn take(&mut self, count: u32) -> VertexRange {
        VertexRange { first: self.slots.take(count as usize) as u32, count }
    }

    /// Lets others have this room.
    pub(crate) fn give_back(&mut self, range: VertexRange) {
        self.slots.give_back(range.first as usize..(range.first + range.count) as usize);
    }

    /// Starts a frame, after everybody has taken room.
    pub(crate) fn begin(&mut self, device: &Device) -> Result<(), RenderError> {
        self.frame += 1;
        self.is_written = false;
        self.go_on(device)
    }

    /// Lets more be moved in a frame that has been started, after those who come now have taken room.
    pub(crate) fn go_on(&mut self, device: &Device) -> Result<(), RenderError> {
        self.skins.clear();
        let needed = self.slots.len() as u64 * Self::VERTEX;
        if needed == 0 || self.buffers.as_ref().is_some_and(|[buffer, _]| buffer.size() >= needed) {
            return Ok(());
        }
        let size = needed.next_power_of_two();
        let buffer =
            |name| device.create_buffer(&BufferDesc { name, size, memory: MemoryKind::Gpu, shader_writes: true });
        self.buffers = Some([buffer("moved vertices")?, buffer("moved vertices, too")?]);
        self.first_frame = self.frame;
        self.is_written = false;
        Ok(())
    }

    /// The number of the frame that is on its way.
    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }

    /// Whether what a frame has written is there as the past of the one that is on its way.
    pub(crate) fn is_past(&self, frame: u64) -> bool {
        frame >= self.first_frame && frame + 1 == self.frame
    }

    /// Moves a skin in this frame. `places` take its vertices to the space of the model: one for each bone, and the last one
    /// for vertices that hang on none.
    pub(crate) fn move_skin(&mut self, mesh: u32, vertices: VertexRange, places: impl Iterator<Item = Affine3>) {
        self.skins.add(mesh, vertices, places);
    }

    /// Where shaders find the vertices of this frame and the last.
    pub(crate) fn views(&self) -> [ViewIndex; 2] {
        self.in_order().map_or([ViewIndex::NONE; 2], |buffers| buffers.map(Buffer::read_view))
    }

    /// The buffer of this frame, then that of the last one, or the same again when nothing is in there yet.
    fn in_order(&self) -> Option<[&Buffer; 2]> {
        let [even, odd] = self.buffers.as_ref()?;
        let [now, before] = if self.frame.is_multiple_of(2) { [even, odd] } else { [odd, even] };
        Some([now, if self.frame > self.first_frame { before } else { now }])
    }

    /// Adds the pass that moves the vertices. The constants of the frame have to be set.
    pub(crate) fn add_pass<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        meshes: BufferId<'f>,
    ) -> Result<Option<MovedBuffers<'f>>, RenderError> {
        let is_first = !std::mem::replace(&mut self.is_written, true);
        let Some([now, before]) = self.in_order() else { return Ok(None) };
        let target = frame.import_buffer("moved vertices", now);
        let before =
            if std::ptr::eq(now, before) { target } else { frame.import_buffer("moved vertices before", before) };
        let skins = self.skins.prepare(frame)?;
        let mut pass = frame.pass("move vertices");
        pass.read(meshes);
        let view = if is_first { pass.write(target) } else { pass.modify(target) };
        pass.record(move |commands| skins.record(commands, view));
        Ok(Some(MovedBuffers { now: target, before }))
    }
}
