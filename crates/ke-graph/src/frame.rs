use ke_gpu::{Buffer, Format, LoadOp, MemoryNeed, Pipeline, ShaderData, Texture, UploadSlice};
use ke_jobs::Workers;

use crate::declare::{Leave, Origin, PassDecl, ResourceDecl};
use crate::handle::sealed::Index as _;
use crate::pool::Object;
use crate::{BufferId, Commands, Extent, FrameSize, Graph, GraphError, Name, Pass, Shape, TextureId};

/// A frame that is being put together: a list of passes, each with what it reads and writes.
///
/// Passes run in the order they are declared, as far as anybody could tell the difference. Mistakes are kept until
/// [`run`](Self::run), which returns the first one.
#[derive(Debug)]
pub struct Frame<'f> {
    pub(crate) graph: &'f mut Graph,
    pub(crate) passes: Vec<PassWork<'f>>,
    pub(crate) error: Option<GraphError>,
    size: FrameSize,
    constants: Option<UploadSlice>,
}

/// What a resource of the frame is.
#[derive(Clone, Debug)]
pub(crate) enum Source {
    Texture { format: Format, shape: Shape, clear: [f32; 4] },
    Buffer { size: u64 },
    Imported(Object),
}

/// Handles say whether they are of a texture or a buffer, so the functions for one are never asked about the other.
impl Source {
    pub(crate) fn shape(&self) -> Shape {
        match self {
            Self::Texture { shape, .. } => *shape,
            Self::Imported(Object::Texture(texture)) => texture.into(),
            Self::Buffer { .. } | Self::Imported(Object::Buffer(_)) => Extent::new(0, 0).into(),
        }
    }

    pub(crate) fn format(&self) -> Format {
        match self {
            Self::Texture { format, .. } => *format,
            Self::Imported(Object::Texture(texture)) => texture.format(),
            Self::Buffer { .. } | Self::Imported(Object::Buffer(_)) => Format::R8Unorm,
        }
    }

    pub(crate) fn bytes(&self) -> u64 {
        match self {
            Self::Buffer { size } => *size,
            Self::Imported(Object::Buffer(buffer)) => buffer.size(),
            Self::Texture { .. } | Self::Imported(Object::Texture(_)) => 0,
        }
    }
}

/// What a pass does, apart from what the plan needs to know.
#[derive(Debug, Default)]
pub(crate) struct PassWork<'f> {
    pub(crate) colors: [Option<(usize, LoadOp<[f32; 4]>)>; 8],
    pub(crate) depth: Option<DepthUse>,
    pub(crate) constants: Option<UploadSlice>,
    pub(crate) work: Work<'f>,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct DepthUse {
    pub(crate) resource: usize,
    pub(crate) load: LoadOp<(f32, u8)>,
    pub(crate) writes: bool,
}

/// The commands of a pass.
#[derive(Default)]
pub(crate) enum Work<'f> {
    #[default]
    None,
    Dispatch {
        pipeline: Pipeline,
        push: Push,
        groups: [u32; 3],
    },
    /// One mesh shader group that covers the whole target.
    Fullscreen {
        pipeline: Pipeline,
        push: Push,
    },
    Record(Box<dyn FnOnce(&mut Commands<'_>) + Send + 'f>),
}

/// The constants of a dispatch or draw.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Push {
    bytes: [u8; ke_gpu::PUSH_BYTES],
    length: usize,
}

impl Push {
    pub(crate) fn of<T: ShaderData>(data: &T) -> Self {
        const { assert!(T::SIZE <= ke_gpu::PUSH_BYTES, "too large to push; use `Pass::constants`") }
        let mut bytes = [0; ke_gpu::PUSH_BYTES];
        data.write(&mut bytes[..T::SIZE]);
        Self { bytes, length: T::SIZE }
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

impl<'f> Frame<'f> {
    pub(crate) fn new(graph: &'f mut Graph, size: FrameSize) -> Self {
        Self { graph, passes: Vec::new(), error: None, size, constants: None }
    }

    /// The size the scene is drawn at.
    pub fn drawing(&self) -> Extent {
        self.size.drawing
    }

    /// The size of the picture on the display.
    pub fn display(&self) -> Extent {
        self.size.display
    }

    /// A texture for this frame alone. What it may be used for follows from the passes that use it.
    pub fn texture(&mut self, name: impl Into<Name>, format: Format, shape: impl Into<Shape>) -> TextureId<'f> {
        let source = Source::Texture { format, shape: shape.into(), clear: [0.0; 4] };
        TextureId::new(self.add(name.into(), source, TRANSIENT))
    }

    /// A buffer of `size` bytes for this frame alone.
    pub fn buffer(&mut self, name: impl Into<Name>, size: u64) -> BufferId<'f> {
        BufferId::new(self.add(name.into(), Source::Buffer { size }, TRANSIENT))
    }

    /// A texture that lives longer than the frame. It keeps what was written into it, and the passes that write it always
    /// run.
    pub fn import_texture(&mut self, name: impl Into<Name>, texture: &Texture) -> TextureId<'f> {
        let origin = Origin::Lasting { rest: texture.rest(), leave: Leave::ForShaders };
        TextureId::new(self.import(name.into(), Object::Texture(texture.clone()), origin))
    }

    /// A buffer that lives longer than the frame. It keeps what was written into it, and the passes that write it always
    /// run.
    pub fn import_buffer(&mut self, name: impl Into<Name>, buffer: &Buffer) -> BufferId<'f> {
        let origin = Origin::Lasting { rest: buffer.rest(), leave: Leave::AsItIs };
        BufferId::new(self.import(name.into(), Object::Buffer(buffer.clone()), origin))
    }

    /// The image that is presented after this frame, such as [`SwapChain::current`](ke_gpu::SwapChain::current). It starts
    /// out empty.
    pub fn output(&mut self, image: &Texture) -> TextureId<'f> {
        let origin = Origin::Lasting { rest: image.rest(), leave: Leave::ForDisplay };
        TextureId::new(self.import("output".into(), Object::Texture(image.clone()), origin))
    }

    /// The size of a texture's largest mip level.
    pub fn size_of(&self, texture: TextureId<'f>) -> Extent {
        self.shape_of(texture).size
    }

    /// The size, mip levels and layers of a texture.
    pub fn shape_of(&self, texture: TextureId<'f>) -> Shape {
        self.graph.sources[texture.index()].shape()
    }

    /// How a texture's texels are stored.
    pub fn format_of(&self, texture: TextureId<'f>) -> Format {
        self.graph.sources[texture.index()].format()
    }

    /// The size of a buffer in bytes.
    pub fn buffer_size(&self, buffer: BufferId<'f>) -> u64 {
        self.graph.sources[buffer.index()].bytes()
    }

    /// Sets the constants that the shaders of every pass find in `b1`.
    pub fn constants<T: ShaderData>(&mut self, data: &T) {
        self.constants = self.push_data(data);
    }

    /// Copies `bytes` into memory that shaders of this frame can read, at a multiple of 256.
    ///
    /// # Errors
    ///
    /// Fails when the frames on their way have filled the upload memory.
    pub fn upload(&self, bytes: &[u8]) -> Result<UploadSlice, GraphError> {
        Ok(self.graph.uploads.push(bytes)?)
    }

    /// Starts a pass. It has to say what it uses, and then get its work.
    pub fn pass(&mut self, name: impl Into<Name>) -> Pass<'_, 'f> {
        let start = self.graph.declared.uses.len();
        self.graph.declared.passes.push(PassDecl {
            name: name.into(),
            prefers_compute: false,
            essential: false,
            uses: start..start,
        });
        self.passes.push(PassWork::default());
        Pass::new(self)
    }

    /// Draws the frame: drops passes that nobody needs, records the others on `workers` and sends them to the GPU.
    ///
    /// # Errors
    ///
    /// Returns the first mistake in the passes, naming the pass and the resource, or an error of the device. Nothing was
    /// sent to the GPU then, unless the device was removed.
    pub fn run(mut self, workers: &Workers) -> Result<(), GraphError> {
        match self.error.take() {
            Some(error) => Err(error),
            None => self.graph.run(std::mem::take(&mut self.passes), self.constants.take(), workers),
        }
    }

    /// Keeps the first mistake.
    pub(crate) fn fail(&mut self, error: GraphError) {
        self.error.get_or_insert(error);
    }

    pub(crate) fn push_data<T: ShaderData>(&mut self, data: &T) -> Option<UploadSlice> {
        self.graph.uploads.push_data(data).map_err(|error| self.fail(error.into())).ok()
    }

    fn import(&mut self, name: Name, object: Object, origin: Origin) -> usize {
        let same = |source: &Source| match (source, &object) {
            (Source::Imported(Object::Texture(known)), Object::Texture(new)) => known == new,
            (Source::Imported(Object::Buffer(known)), Object::Buffer(new)) => known == new,
            _ => false,
        };
        match self.graph.sources.iter().position(same) {
            Some(known) => known,
            None => self.add(name, Source::Imported(object), origin),
        }
    }

    fn add(&mut self, name: Name, source: Source, origin: Origin) -> usize {
        let is_texture = matches!(source, Source::Texture { .. } | Source::Imported(Object::Texture(_)));
        self.graph.declared.resources.push(ResourceDecl { name, is_texture, origin });
        self.graph.sources.push(source);
        self.graph.sources.len() - 1
    }
}

impl Drop for Frame<'_> {
    fn drop(&mut self) {
        self.graph.finish();
    }
}

/// The size is filled in once all uses are known.
const TRANSIENT: Origin = Origin::Transient(MemoryNeed { size: 0, align: 1 });

impl std::fmt::Debug for Work<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::None => "None",
            Self::Dispatch { .. } => "Dispatch",
            Self::Fullscreen { .. } => "Fullscreen",
            Self::Record(_) => "Record",
        })
    }
}
