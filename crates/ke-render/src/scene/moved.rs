//! The vertices that don't stay where their node is: those of skins, which follow several bones, and of cloth, which swings.
//!
//! A compute pass writes them for every frame. Those of the last frame stay for one more, so that the motion of every point is
//! known. A mesh shader finds them through [`PartRow`](super::PartRow) and `load_vertex` in `vertex.hlsli`.

mod cloth;
mod skin;

use ke_gpu::{Buffer, BufferDesc, Device, MemoryKind, ViewIndex};
use ke_graph::{BufferId, Contents, Frame};
use ke_math::Affine3;

use crate::RenderError;
use crate::effects::Wind;
use crate::rows::Slots;
use cloth::Cloths;
use skin::Skins;

pub(crate) use cloth::Cloth;

/// The room for moved vertices, and what has to be moved in a frame.
#[derive(Debug)]
pub(crate) struct MovedVertices {
    slots: Slots,
    memory: Option<Memory>,
    /// Counts the frames.
    frame: u64,
    /// Whether a pass of this frame has written into them.
    is_written: bool,
    /// The states of cloth in smaller buffers, until they have been brought over.
    outgrown: Option<Buffer>,
    skins: Skins,
    cloths: Cloths,
}

/// Buffers with room for the same number of vertices.
#[derive(Debug)]
struct Memory {
    /// The vertices of this frame and the last one, in turns: an even frame writes the first buffer.
    vertices: [Buffer; 2],
    /// The last frame that wrote into each of them. Not every frame does: the screens may cover the world.
    written: [Option<u64>; 2],
    /// How cloth was moving after the last step of the game. The room of skins stays empty.
    states: Buffer,
    /// Whether a pass has written into the states.
    has_states: bool,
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

    /// The bytes of its state: `Swing` in `cloth.cs.hlsl`.
    const STATE: u64 = 36;

    pub(crate) fn new(device: &Device) -> Result<Self, RenderError> {
        Ok(Self {
            slots: Slots::default(),
            memory: None,
            frame: 0,
            is_written: false,
            outgrown: None,
            skins: Skins::new(device)?,
            cloths: Cloths::new(device)?,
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
        self.cloths.clear();
        let needed = self.slots.len() as u64;
        let has_room = |memory: &Memory| memory.states.size() >= needed * Self::STATE;
        if needed == 0 || self.memory.as_ref().is_some_and(has_room) {
            return Ok(());
        }
        let vertices = needed.next_power_of_two();
        let buffer = |name, size| {
            let size = vertices * size;
            device.create_buffer(&BufferDesc { name, size, memory: MemoryKind::Gpu, shader_writes: true })
        };
        let old = self.memory.replace(Memory {
            vertices: [buffer("moved vertices", Self::VERTEX)?, buffer("moved vertices, too", Self::VERTEX)?],
            written: [None; 2],
            states: buffer("cloth", Self::STATE)?,
            has_states: false,
        });
        self.outgrown = self.outgrown.take().or(old.map(|memory| memory.states));
        self.is_written = false;
        Ok(())
    }

    /// The number of the frame that is on its way.
    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }

    /// Whether what a frame has written is there as the past of the one that is on its way.
    pub(crate) fn is_past(&self, frame: u64) -> bool {
        frame + 1 == self.frame && self.memory.as_ref().is_some_and(|memory| memory.has(frame))
    }

    /// Moves a skin in this frame. `places` take its vertices to the space of the model: one for each bone, and the last one
    /// for vertices that hang on none.
    pub(crate) fn move_skin(&mut self, mesh: u32, vertices: VertexRange, places: impl Iterator<Item = Affine3>) {
        self.skins.add(mesh, vertices, places);
    }

    /// Lets cloth swing in this frame.
    pub(crate) fn swing(&mut self, cloth: Cloth) {
        self.cloths.add(cloth);
    }

    /// Where shaders find the vertices of this frame and the last.
    pub(crate) fn views(&self) -> [ViewIndex; 2] {
        let memory = self.memory.as_ref();
        memory.map_or([ViewIndex::NONE; 2], |memory| memory.in_order(self.frame).map(Buffer::read_view))
    }

    /// Adds the pass that moves the vertices. The constants of the frame have to be set.
    pub(crate) fn add_pass<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        meshes: BufferId<'f>,
        wind: Option<&Wind>,
    ) -> Result<Option<MovedBuffers<'f>>, RenderError> {
        let is_first = !std::mem::replace(&mut self.is_written, true);
        let outgrown = self.outgrown.take();
        let Some(memory) = &mut self.memory else { return Ok(None) };
        let has_states = std::mem::replace(&mut memory.has_states, true) || outgrown.is_some();
        memory.written[usize::from(!self.frame.is_multiple_of(2))] = Some(self.frame);
        let [now, before] = memory.in_order(self.frame);
        let target = frame.import_buffer("moved vertices", now);
        let before =
            if std::ptr::eq(now, before) { target } else { frame.import_buffer("moved vertices before", before) };
        let states = frame.import_buffer("cloth", &memory.states);
        if let Some(outgrown) = outgrown {
            let size = outgrown.size();
            let outgrown = frame.import_buffer("outgrown cloth", &outgrown);
            let mut pass = frame.pass("bring cloth over");
            pass.copy_from(outgrown);
            pass.copy_to(states, Contents::Replace);
            pass.record(move |commands| commands.copy_buffer(outgrown, 0, states, 0, size));
        }
        let skins = self.skins.prepare(frame)?;
        let cloths = self.cloths.prepare(frame, wind)?;
        let mut pass = frame.pass("move vertices");
        pass.read(meshes);
        let view = if is_first { pass.write(target) } else { pass.modify(target) };
        let states = if has_states { pass.modify(states) } else { pass.write(states) };
        pass.record(move |commands| {
            skins.record(commands, view);
            cloths.record(commands, view, states);
        });
        Ok(Some(MovedBuffers { now: target, before }))
    }
}

impl Memory {
    /// Whether the vertices of a frame are in there.
    fn has(&self, frame: u64) -> bool {
        self.written.contains(&Some(frame))
    }

    /// The vertices of a frame, then those of the one before, or the same again when that has written none.
    fn in_order(&self, frame: u64) -> [&Buffer; 2] {
        let [even, odd] = &self.vertices;
        let [now, before] = if frame.is_multiple_of(2) { [even, odd] } else { [odd, even] };
        [now, if frame > 0 && self.has(frame - 1) { before } else { now }]
    }
}
