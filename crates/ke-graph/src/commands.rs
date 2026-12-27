use ke_gpu::{
    Buffer, CommandList, Pipeline, PipelineKind, ShaderData, UploadSlice, UpscaleDesc, UpscaleView, Upscaler, Uses,
};

use crate::frame::Push;
use crate::pool::Object;
use crate::record::Recording;
use crate::{BufferId, GraphError, ResourceId, TextureId};

/// The textures of an upscaler, as in [`UpscaleDesc`]. The pass reads all of them and [writes](crate::Pass::write) the output.
#[derive(Clone, Copy, Debug)]
pub struct Upscale<'f> {
    /// The picture as light.
    pub color: TextureId<'f>,
    /// Its depth.
    pub depth: TextureId<'f>,
    /// How far everything has moved.
    pub motion: TextureId<'f>,
    /// How little the last frame says about a pixel.
    pub mask: TextureId<'f>,
    /// Gets the result.
    pub output: TextureId<'f>,
}

/// Records the commands of one pass. Barriers aren't among them: the graph has put them before the pass.
#[derive(Debug)]
pub struct Commands<'a> {
    list: &'a mut CommandList,
    recording: &'a Recording<'a>,
    pass: usize,
    kind: PipelineKind,
    error: Option<GraphError>,
}

impl<'a> Commands<'a> {
    pub(crate) fn new(list: &'a mut CommandList, recording: &'a Recording<'a>, pass: usize) -> Self {
        Self { list, recording, pass, kind: PipelineKind::Compute, error: None }
    }

    /// Selects the shaders and fixed state for what follows.
    pub fn pipeline(&mut self, pipeline: &Pipeline) {
        self.kind = pipeline.kind();
        self.list.set_pipeline(pipeline);
    }

    /// Sets the constants that the shaders of the selected pipeline find in `b0`.
    pub fn push<T: ShaderData>(&mut self, data: &T) {
        self.push_bytes(&Push::of(data));
    }

    pub(crate) fn push_bytes(&mut self, push: &Push) {
        if !push.bytes().is_empty() {
            self.list.push_constants(self.kind, push.bytes());
        }
    }

    /// Runs the compute shader over a grid of thread groups.
    pub fn dispatch(&mut self, groups: [u32; 3]) {
        self.list.dispatch(groups);
    }

    /// Runs the amplification or mesh shader over a grid of groups.
    pub fn dispatch_mesh(&mut self, groups: [u32; 3]) {
        self.list.dispatch_mesh(groups);
    }

    /// Limits drawing to a part of the attachments. At first it covers all of them.
    pub fn viewport(&mut self, origin: [u32; 2], size: [u32; 2]) {
        self.list.set_viewport(origin, size);
    }

    /// Copies bytes between buffers.
    pub fn copy_buffer(&mut self, from: BufferId<'_>, from_offset: u64, to: BufferId<'_>, to_offset: u64, size: u64) {
        let (from, to) = (self.object(from, Uses::COPY_SOURCE), self.object(to, Uses::COPY_DEST));
        if let (Some(Object::Buffer(from)), Some(Object::Buffer(to))) = (from, to) {
            self.list.copy_buffer(from, from_offset, to, to_offset, size);
        }
    }

    /// Copies data that [`Frame::upload`](crate::Frame::upload) took into a buffer.
    ///
    /// The pass declares the buffer with [`Pass::copy_to`](crate::Pass::copy_to), and nothing for the data: only the
    /// processor writes the memory it lies in.
    pub fn copy_upload(&mut self, data: &UploadSlice, to: BufferId<'_>, to_offset: u64) {
        if let Some(Object::Buffer(to)) = self.object(to, Uses::COPY_DEST) {
            self.list.copy_buffer(data.buffer(), data.offset(), to, to_offset, data.size());
        }
    }

    /// Fills a whole buffer with the same data again and again.
    pub(crate) fn repeat_upload(&mut self, data: &UploadSlice, to: BufferId<'_>) {
        if let Some(Object::Buffer(to)) = self.object(to, Uses::COPY_DEST) {
            for offset in (0..to.size()).step_by(data.size() as usize) {
                let size = data.size().min(to.size() - offset);
                self.list.copy_buffer(data.buffer(), data.offset(), to, offset, size);
            }
        }
    }

    /// Copies a whole texture into another one of the same format and shape.
    pub fn copy_texture(&mut self, from: TextureId<'_>, to: TextureId<'_>) {
        let (from, to) = (self.object(from, Uses::COPY_SOURCE), self.object(to, Uses::COPY_DEST));
        if let (Some(Object::Texture(from)), Some(Object::Texture(to))) = (from, to) {
            self.list.copy_texture(from, to);
        }
    }

    /// Makes a picture of the size of the display from a drawing and what the upscaler remembers.
    pub fn upscale(&mut self, upscaler: &Upscaler, textures: &Upscale<'_>, view: UpscaleView) {
        let Upscale { color, depth, motion, mask, output } = *textures;
        let read = [color, depth, motion, mask].map(|texture| self.object(texture, Uses::COMPUTE_READ));
        let output = self.object(output, Uses::COMPUTE_WRITE);
        if let ([Some(color), Some(depth), Some(motion), Some(mask)], Some(output)) = (read, output)
            && let [Object::Texture(color), Object::Texture(depth), Object::Texture(motion), Object::Texture(mask)] =
                [color, depth, motion, mask]
            && let Object::Texture(output) = output
            && let Err(error) = self.list.upscale(upscaler, &UpscaleDesc { color, depth, motion, mask, output, view })
        {
            self.error.get_or_insert(error.into());
        }
    }

    /// Copies the largest mip level of a texture into memory that the CPU reads.
    pub(crate) fn read_texture(&mut self, from: TextureId<'_>, to: &Buffer, pitch: u32) {
        if let Some(Object::Texture(from)) = self.object(from, Uses::COPY_SOURCE) {
            self.list.copy_from_texture(from, 0, 0, to, 0, pitch);
        }
    }

    /// Copies the first bytes of a buffer into memory that the CPU reads.
    pub(crate) fn read_buffer(&mut self, from: BufferId<'_>, to: &Buffer, size: u64) {
        if let Some(Object::Buffer(from)) = self.object(from, Uses::COPY_SOURCE) {
            self.list.copy_buffer(from, 0, to, 0, size);
        }
    }

    /// The real resource, if the pass declared this use.
    fn object<'f>(&mut self, resource: impl ResourceId<'f>, uses: Uses) -> Option<&'a Object> {
        let Recording { declared, bound, .. } = self.recording;
        let index = resource.index();
        if !declared.uses_of(self.pass).iter().any(|used| used.resource == index && used.uses.contains(uses)) {
            let (pass, resource) = (declared.passes[self.pass].name, declared.resources[index].name);
            self.error.get_or_insert(GraphError::Undeclared { pass, resource });
            return None;
        }
        bound[index].as_ref().map(|bound| &bound.object)
    }

    pub(crate) fn finish(self) -> Result<(), GraphError> {
        self.error.map_or(Ok(()), Err)
    }
}
