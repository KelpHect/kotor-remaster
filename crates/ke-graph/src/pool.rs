use std::collections::HashMap;

use ke_gpu::{
    Buffer, BufferDesc, Device, Format, Heap, MemoryKind, MemoryNeed, Resource, Texture, TextureDesc, TextureUsage,
};

use crate::{GraphError, Name, Shape};

/// The shared memory of all transient resources, and the resources that were ever placed in it.
///
/// Frames mostly look like the one before, so nearly all resources are found again. After a change of the drawing size
/// they are made anew, and found when that size comes back.
#[derive(Debug)]
pub(crate) struct Pool {
    device: Device,
    heap: Option<Heap>,
    placed: HashMap<Key, Placed>,
    needs: HashMap<TransientDesc, MemoryNeed>,
    frame: u64,
    next_id: u64,
}

/// What a transient resource is like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TransientDesc {
    Texture {
        format: Format,
        shape: Shape,
        usage: TextureUsage,
        /// The bits of the colour it is cleared to.
        clear: [u32; 4],
    },
    Buffer {
        size: u64,
        shader_writes: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Key {
    name: Name,
    desc: TransientDesc,
    offset: u64,
}

#[derive(Debug)]
struct Placed {
    bound: Bound,
    last_used: u64,
}

/// The real resource behind one of the frame's.
#[derive(Clone, Debug)]
pub(crate) struct Bound {
    /// Different for every resource that was ever placed. 0 for resources from outside.
    pub(crate) id: u64,
    pub(crate) object: Object,
}

#[derive(Clone, Debug)]
pub(crate) enum Object {
    Texture(Texture),
    Buffer(Buffer),
}

/// The shared memory grows in steps, so that small changes don't replace it.
const STEP: u64 = 16 << 20;

/// Frames after which a resource that nobody used is let go.
const PATIENCE: u64 = 1000;

impl Pool {
    pub(crate) fn new(device: &Device) -> Self {
        Self { device: device.clone(), heap: None, placed: HashMap::new(), needs: HashMap::new(), frame: 0, next_id: 1 }
    }

    /// The memory that a resource takes.
    pub(crate) fn need(&mut self, desc: &TransientDesc) -> Result<MemoryNeed, GraphError> {
        if let Some(need) = self.needs.get(desc) {
            return Ok(*need);
        }
        let need = match desc.native("") {
            Native::Texture(texture) => self.device.texture_memory(&texture)?,
            Native::Buffer(buffer) => self.device.buffer_memory(&buffer)?,
        };
        self.needs.insert(*desc, need);
        Ok(need)
    }

    /// Makes room for a frame that needs `size` bytes.
    pub(crate) fn start_frame(&mut self, size: u64) -> Result<(), GraphError> {
        self.frame += 1;
        if size > self.heap.as_ref().map_or(0, Heap::size) {
            self.placed.clear();
            self.heap = Some(self.device.create_heap("transient resources", size.next_multiple_of(STEP))?);
        }
        if self.frame.is_multiple_of(PATIENCE) {
            self.placed.retain(|_, placed| self.frame - placed.last_used < PATIENCE);
        }
        Ok(())
    }

    /// The resource with this description at this place.
    pub(crate) fn place(&mut self, name: Name, desc: TransientDesc, offset: u64) -> Result<Bound, GraphError> {
        let key = Key { name, desc, offset };
        if let Some(placed) = self.placed.get_mut(&key) {
            placed.last_used = self.frame;
            return Ok(placed.bound.clone());
        }
        let Some(heap) = &self.heap else { unreachable!("the frame started with room for its resources") };
        let title = name.to_string();
        let object = match desc.native(&title) {
            Native::Texture(texture) => Object::Texture(self.device.place_texture(heap, offset, &texture)?),
            Native::Buffer(buffer) => Object::Buffer(self.device.place_buffer(heap, offset, &buffer)?),
        };
        let bound = Bound { id: self.next_id, object };
        self.next_id += 1;
        self.placed.insert(key, Placed { bound: bound.clone(), last_used: self.frame });
        Ok(bound)
    }
}

enum Native<'a> {
    Texture(TextureDesc<'a>),
    Buffer(BufferDesc<'a>),
}

impl TransientDesc {
    fn native<'a>(&self, name: &'a str) -> Native<'a> {
        match *self {
            Self::Texture { format, shape, usage, clear } => Native::Texture(TextureDesc {
                name,
                format,
                width: shape.size.width,
                height: shape.size.height,
                layers: shape.layers,
                mips: shape.mips,
                cube: shape.cube,
                clear: clear.map(f32::from_bits),
                usage,
            }),
            Self::Buffer { size, shader_writes } => {
                Native::Buffer(BufferDesc { name, size, memory: MemoryKind::Gpu, shader_writes })
            }
        }
    }
}

impl Object {
    pub(crate) fn resource(&self) -> Resource<'_> {
        match self {
            Self::Texture(texture) => Resource::Texture(texture),
            Self::Buffer(buffer) => Resource::Buffer(buffer),
        }
    }
}
