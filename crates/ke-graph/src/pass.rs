use ke_gpu::{LoadOp, Pipeline, ShaderData, Stages, TextureUsage, Uses, ViewIndex};

use crate::declare::UseDecl;
use crate::frame::{DepthUse, Push, Source, Work};
use crate::graph::ViewKind;
use crate::handle::sealed::Index as _;
use crate::pool::Object;
use crate::{Commands, Frame, GraphError, Name, ResourceId, TextureId};

/// A pass that is being declared: first what it uses, then its work, with [`dispatch`](Self::dispatch),
/// [`fullscreen`](Self::fullscreen) or [`record`](Self::record).
///
/// [`read`](Self::read), [`write`](Self::write) and [`modify`](Self::modify) return the index under which the shader finds
/// the resource, as in `ResourceDescriptorHeap[index]`. There is no other way to get one, so a shader can't use what the
/// pass didn't declare.
///
/// Resources are tracked as a whole. Passes that read one mip level and write the next use a texture for each level.
#[derive(Debug)]
#[must_use = "a pass without work is a mistake"]
pub struct Pass<'a, 'f> {
    pub(crate) frame: &'a mut Frame<'f>,
    has_work: bool,
}

/// What a pass does with what an attachment held before.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Contents<T> {
    /// Keeps it and draws over it.
    Keep,
    /// Fills everything with a value first.
    Clear(T),
    /// Draws every pixel, so what was there doesn't matter.
    Replace,
}

impl<'a, 'f> Pass<'a, 'f> {
    pub(crate) fn new(frame: &'a mut Frame<'f>) -> Self {
        Self { frame, has_work: false }
    }

    /// Says that the pass would rather run beside the drawing, on the compute queue. It does when it only computes and
    /// copies, and when the direct queue has something else to do meanwhile.
    pub fn prefer_compute_queue(&mut self) {
        self.declaration().prefers_compute = true;
    }

    /// Makes the pass run even if no other pass uses what it makes.
    pub fn keep(&mut self) {
        self.declaration().essential = true;
    }

    /// Reads a texture or buffer in the shaders. Returns its index for them.
    pub fn read(&mut self, resource: impl ResourceId<'f>) -> ViewIndex {
        self.uses(resource.index(), Uses::SHADER_READ, true);
        self.view(resource.index(), ViewKind::Read)
    }

    /// Reads a texture or buffer in some of the shader stages alone, so that the others don't wait for it.
    pub fn read_in(&mut self, stages: Stages, resource: impl ResourceId<'f>) -> ViewIndex {
        let all = [
            (Stages::GEOMETRY, Uses::GEOMETRY_READ),
            (Stages::PIXEL, Uses::PIXEL_READ),
            (Stages::COMPUTE, Uses::COMPUTE_READ),
        ];
        let these = all.iter().filter(|(stage, _)| stages.contains(*stage));
        self.uses(resource.index(), these.fold(Uses::NONE, |uses, (_, more)| uses | *more), true);
        self.view(resource.index(), ViewKind::Read)
    }

    /// Writes a texture or buffer anew in the shaders; what was in it before is lost. Returns the index of its first mip
    /// level for them.
    pub fn write(&mut self, resource: impl ResourceId<'f>) -> ViewIndex {
        self.uses(resource.index(), Uses::SHADER_WRITE, false);
        self.view(resource.index(), ViewKind::Write(0))
    }

    /// Changes a texture or buffer in the shaders, which can also read it through the same index. What isn't written stays.
    pub fn modify(&mut self, resource: impl ResourceId<'f>) -> ViewIndex {
        self.uses(resource.index(), Uses::SHADER_WRITE, true);
        self.view(resource.index(), ViewKind::Write(0))
    }

    /// The index of one mip level of a texture that the pass [writes](Self::write) or [modifies](Self::modify).
    pub fn mip(&mut self, texture: TextureId<'f>, mip: u16) -> ViewIndex {
        let resource = texture.index();
        let range = self.declaration().uses.clone();
        let writes = |used: &UseDecl| used.resource == resource && used.uses.intersects(Uses::SHADER_WRITE);
        if !self.frame.graph.declared.uses[range].iter().any(writes) {
            let (pass, resource) = (self.declaration().name, self.name_of(resource));
            self.frame.fail(GraphError::Undeclared { pass, resource });
        }
        self.view(resource, ViewKind::Write(mip))
    }

    /// Draws into a colour texture. The shaders' first output goes to the first one, and so on, up to eight.
    ///
    /// # Panics
    ///
    /// Panics at the ninth.
    pub fn color(&mut self, texture: TextureId<'f>, contents: Contents<[f32; 4]>) {
        self.uses(texture.index(), Uses::RENDER_TARGET, contents == Contents::Keep);
        if let (Contents::Clear(value), Source::Texture { clear, .. }) =
            (contents, &mut self.frame.graph.sources[texture.index()])
        {
            *clear = value;
        }
        let slot = self.work().colors.iter_mut().find(|slot| slot.is_none());
        *slot.expect("a pass has at most eight colour attachments") = Some((texture.index(), load(contents)));
        self.check_attachment(texture);
    }

    /// Tests against a depth texture and writes it. Depth is reversed, so it is cleared to 0, the far plane.
    pub fn depth(&mut self, texture: TextureId<'f>, contents: Contents<()>) {
        self.uses(texture.index(), Uses::DEPTH_WRITE, contents == Contents::Keep);
        let load = if contents == Contents::Clear(()) { LoadOp::Clear((0.0, 0)) } else { LoadOp::Keep };
        self.work().depth = Some(DepthUse { resource: texture.index(), load, writes: true });
        self.check_attachment(texture);
    }

    /// Tests against a depth texture without writing it. The shaders may [`read`](Self::read) it too.
    pub fn test_depth(&mut self, texture: TextureId<'f>) {
        self.uses(texture.index(), Uses::DEPTH_READ, true);
        self.work().depth = Some(DepthUse { resource: texture.index(), load: LoadOp::Keep, writes: false });
        self.check_attachment(texture);
    }

    /// Lets the commands copy from a resource.
    pub fn copy_from(&mut self, resource: impl ResourceId<'f>) {
        self.uses(resource.index(), Uses::COPY_SOURCE, true);
    }

    /// Lets the commands copy into a resource. What was in it before is lost, unless `Contents::Keep` says otherwise.
    pub fn copy_to(&mut self, resource: impl ResourceId<'f>, contents: Contents<()>) {
        self.uses(resource.index(), Uses::COPY_DEST, contents == Contents::Keep);
    }

    /// Sets the constants that the shaders find in `b2`, for those too large to push.
    pub fn constants<T: ShaderData>(&mut self, data: &T) {
        let constants = self.frame.push_data(data);
        self.work().constants = constants;
    }

    /// Runs a compute shader over a grid of thread groups. It finds `push` in `b0`.
    pub fn dispatch<T: ShaderData>(mut self, pipeline: &Pipeline, push: &T, groups: [u32; 3]) {
        if let Some(target) = self.first_attachment() {
            let (pass, resource) = (self.declaration().name, self.name_of(target));
            self.frame.fail(GraphError::Stage { pass, resource });
        }
        self.finish(Uses::COMPUTE_READ | Uses::COMPUTE_WRITE);
        self.work().work = Work::Dispatch { pipeline: pipeline.clone(), push: Push::of(push), groups };
    }

    /// Runs a pixel shader over the whole target, with a pipeline from
    /// [`fullscreen_pipeline`](crate::fullscreen_pipeline). It finds `push` in `b0`.
    pub fn fullscreen<T: ShaderData>(mut self, pipeline: &Pipeline, push: &T) {
        self.finish(Uses::PIXEL_READ | Uses::PIXEL_WRITE);
        self.work().work = Work::Fullscreen { pipeline: pipeline.clone(), push: Push::of(push) };
    }

    /// Records any other commands. They run on a worker thread, after the attachments are set.
    ///
    /// A pass with attachments can draw but not dispatch, and one without can dispatch and copy but not draw.
    pub fn record(mut self, commands: impl FnOnce(&mut Commands<'_>) + Send + 'f) {
        let stages = if self.first_attachment().is_some() {
            Uses::GEOMETRY_READ | Uses::PIXEL_READ | Uses::GEOMETRY_WRITE | Uses::PIXEL_WRITE
        } else {
            Uses::COMPUTE_READ | Uses::COMPUTE_WRITE
        };
        self.finish(stages);
        self.work().work = Work::Record(Box::new(commands));
    }

    /// Limits the uses by shaders to the stages that the work has.
    fn finish(&mut self, stages: Uses) {
        self.has_work = true;
        let in_shaders = Uses::SHADER_READ | Uses::SHADER_WRITE;
        let pass = self.declaration().name;
        let range = self.declaration().uses.clone();
        for index in range {
            let used = &mut self.frame.graph.declared.uses[index];
            let shaders = used.uses & in_shaders;
            if shaders.is_empty() {
                continue;
            }
            let possible = shaders & stages;
            used.uses = used.uses.without(in_shaders) | possible;
            if possible.is_empty() {
                let resource = self.frame.graph.declared.resources[used.resource].name;
                self.frame.fail(GraphError::Stage { pass, resource });
            }
        }
        self.scramble();
    }

    fn uses(&mut self, resource: usize, uses: Uses, needs_old: bool) {
        self.check_usage(resource, uses);
        let declared = &mut self.frame.graph.declared;
        let Some(pass) = declared.passes.last_mut() else { return };
        let known = declared.uses[pass.uses.clone()].iter_mut().find(|used| used.resource == resource);
        match known {
            // Any reads go together. The same write twice is one that needs what was there if either does.
            Some(known) if !(known.uses.writes() || uses.writes()) || known.uses == uses => {
                known.uses |= uses;
                known.needs_old |= needs_old;
            }
            Some(_) => {
                let (pass, resource) = (pass.name, declared.resources[resource].name);
                self.frame.fail(GraphError::Conflict { pass, resource });
            }
            None => {
                declared.uses.push(UseDecl { resource, uses, needs_old });
                pass.uses.end += 1;
            }
        }
    }

    /// Resources from outside were created for certain uses.
    fn check_usage(&mut self, resource: usize, uses: Uses) {
        let missing = match &self.frame.graph.sources[resource] {
            Source::Imported(Object::Texture(texture)) => {
                let needs = [
                    (Uses::SHADER_READ, TextureUsage::SAMPLED, "TextureUsage::SAMPLED"),
                    (Uses::SHADER_WRITE, TextureUsage::STORAGE, "TextureUsage::STORAGE"),
                    (Uses::RENDER_TARGET, TextureUsage::RENDER_TARGET, "TextureUsage::RENDER_TARGET"),
                    (Uses::DEPTH_READ | Uses::DEPTH_WRITE, TextureUsage::DEPTH, "TextureUsage::DEPTH"),
                ];
                let missing =
                    needs.iter().find(|(kind, usage, _)| uses.intersects(*kind) && !texture.usage().contains(*usage));
                missing.map(|(.., name)| *name)
            }
            Source::Imported(Object::Buffer(buffer)) => {
                (uses.intersects(Uses::SHADER_WRITE) && buffer.write_view().is_none()).then_some("`shader_writes`")
            }
            Source::Texture { .. } | Source::Buffer { .. } => None,
        };
        if let Some(needs) = missing {
            let (pass, resource) = (self.declaration().name, self.name_of(resource));
            self.frame.fail(GraphError::Usage { pass, resource, needs });
        }
    }

    fn check_attachment(&mut self, texture: TextureId<'f>) {
        let size = self.frame.size_of(texture);
        if self.first_attachment().is_some_and(|first| self.frame.size_of(TextureId::new(first)) != size) {
            let pass = self.declaration().name;
            self.frame.fail(GraphError::Sizes { pass });
        }
    }

    fn first_attachment(&mut self) -> Option<usize> {
        let work = self.work();
        work.colors[0].map(|(resource, _)| resource).or(work.depth.map(|depth| depth.resource))
    }

    /// An index for the shaders. There is none after a mistake, but then the frame doesn't run.
    fn view(&mut self, resource: usize, kind: ViewKind) -> ViewIndex {
        match self.frame.graph.view(resource, kind) {
            Ok(index) => index,
            Err(error) => {
                self.frame.fail(error);
                ViewIndex::NONE
            }
        }
    }

    fn declaration(&mut self) -> &mut crate::declare::PassDecl {
        self.frame.graph.declared.passes.last_mut().expect("the pass was declared when it started")
    }

    fn work(&mut self) -> &mut crate::frame::PassWork<'f> {
        self.frame.passes.last_mut().expect("the pass was declared when it started")
    }

    fn name_of(&self, resource: usize) -> Name {
        self.frame.graph.declared.resources[resource].name
    }
}

impl Drop for Pass<'_, '_> {
    fn drop(&mut self) {
        if !self.has_work && !std::thread::panicking() {
            let pass = self.declaration().name;
            self.frame.fail(GraphError::NoWork { pass });
        }
    }
}

fn load<T>(contents: Contents<T>) -> LoadOp<T> {
    match contents {
        // The barrier before the pass has thrown away what isn't kept.
        Contents::Keep | Contents::Replace => LoadOp::Keep,
        Contents::Clear(value) => LoadOp::Clear(value),
    }
}
