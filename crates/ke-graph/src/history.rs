use ke_gpu::{Format, Texture, TextureDesc, TextureUsage};

use crate::{Extent, Frame, GraphError, TextureId};

/// A texture that each frame makes anew and that the next frame can still read, for whatever is gathered over several
/// frames.
///
/// It forgets by itself when a frame doesn't ask for it, so what comes back after a pause never shows the time before it.
/// Whoever knows that the last frame means nothing for this one, because the camera has jumped, calls
/// [`forget`](Self::forget).
///
/// ```no_run
/// # use ke_gpu::{Format, Pipeline, TextureUsage, ViewIndex, shader_data};
/// # use ke_graph::{Frame, GraphError, History, Kept, TextureId};
/// # shader_data! { struct Push { scene: ViewIndex, before: ViewIndex, now: ViewIndex } }
/// // Kept beside the pipelines of the pass.
/// let mut history = History::new("smooth", Format::Rgba16Float, TextureUsage::SAMPLED | TextureUsage::STORAGE);
///
/// # fn smooth<'f>(frame: &mut Frame<'f>, history: &mut History, scene: TextureId<'f>, pipeline: &Pipeline)
/// # -> Result<TextureId<'f>, GraphError> {
/// let size = frame.size_of(scene);
/// let Kept { before, now } = history.next(frame, size)?;
/// let mut pass = frame.pass("smooth");
/// let push = Push {
///     scene: pass.read(scene),
///     before: before.map_or(ViewIndex::NONE, |before| pass.read(before)),
///     now: pass.write(now),
/// };
/// pass.dispatch(pipeline, &push, size.groups(8));
/// # Ok(now)
/// # }
/// ```
#[derive(Debug)]
pub struct History {
    name: &'static str,
    format: Format,
    usage: TextureUsage,
    /// The one of the last frame that asked, and the one of the frame before it.
    textures: [Option<Texture>; 2],
    /// The number of the last frame that asked, unless its texture is to be forgotten.
    frame: Option<usize>,
}

/// The two textures of a [`History`] in one frame.
#[derive(Clone, Copy, Debug)]
pub struct Kept<'f> {
    /// What the last frame wrote. It may have another size. `None` when there is nothing to go on from.
    pub before: Option<TextureId<'f>>,
    /// What this frame has to write, all of it. Nothing useful is in it.
    pub now: TextureId<'f>,
}

impl History {
    /// Remembers nothing yet. `usage` is all that the passes of both frames do with the texture.
    pub const fn new(name: &'static str, format: Format, usage: TextureUsage) -> Self {
        Self { name, format, usage, textures: [None, None], frame: None }
    }

    /// The textures for this frame. To be asked for once in a frame.
    ///
    /// In the lists of a frame the new one has the name of the history, and the old one the same with a 0 behind it.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out.
    pub fn next<'f>(&mut self, frame: &mut Frame<'f>, size: Extent) -> Result<Kept<'f>, GraphError> {
        let number = frame.graph.frame;
        // A frame that failed has the number of the one that is tried after it.
        let is_next = self.frame.replace(number).is_some_and(|last| last + 1 == number);
        self.textures.swap(0, 1);
        let [now, before] = &mut self.textures;
        let has_size = |texture: &Texture| Extent::new(texture.width(), texture.height()) == size;
        let now = match now.take().filter(has_size) {
            Some(same) => now.insert(same),
            None => now.insert(frame.graph.device.create_texture(&TextureDesc {
                name: self.name,
                format: self.format,
                width: size.width,
                height: size.height,
                usage: self.usage,
                ..TextureDesc::default()
            })?),
        };
        let before = before.as_ref().filter(|_| is_next);
        Ok(Kept {
            before: before.map(|before| frame.import_texture((self.name, 0), before)),
            now: frame.import_texture(self.name, now),
        })
    }

    /// Leaves the next frame without anything to go on from.
    pub fn forget(&mut self) {
        self.frame = None;
    }
}
