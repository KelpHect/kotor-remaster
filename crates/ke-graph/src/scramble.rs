use ke_gpu::{ComputeDesc, Format, LoadOp, Pipeline, Uses, ViewIndex, shader_data};

use crate::declare::{PassDecl, UseDecl};
use crate::frame::{PassWork, Source, Work};
use crate::graph::ViewKind;
use crate::{BufferId, Extent, Graph, GraphError, Pass, shaders};

shader_data! {
    /// The constants of `scramble.cs.hlsl`.
    struct Scramble {
        target: ViewIndex,
        kind: u32,
        width: u32,
        height: u32,
        number: f32,
        /// The word of a buffer to start at.
        first: u32,
    }
}

/// Words in a row when a buffer is treated like a texture.
const ROW: u32 = 4096;

/// What a buffer is filled with, as in `scramble.cs.hlsl`.
const NONSENSE: u32 = 0x7fc0_dead;

/// What a target is filled with that the pass promises to cover.
const LOUD: [f32; 4] = [0.9, 0.1, 0.7, 0.3];

impl Graph {
    /// Fills everything that a pass declares as written anew with nonsense before the pass runs, or stops doing so.
    ///
    /// What memory holds before it is written differs from one machine and run to the next. A pass that reads it by mistake
    /// works most of the time. With this it goes wrong every time, so a test can compare pictures with and without. Covers
    /// what shaders write, buffers that a pass copies into, and colour targets of one frame that a pass says it replaces.
    ///
    /// # Errors
    ///
    /// Fails when the driver refuses the pipeline.
    pub fn scramble_leftovers(&mut self, scramble: bool) -> Result<(), GraphError> {
        self.scramble = if scramble {
            let desc = ComputeDesc { name: "scramble", shader: &shaders::SCRAMBLE_CS };
            Some(self.device.create_compute_pipeline(&desc)?)
        } else {
            None
        };
        Ok(())
    }
}

impl<'f> Pass<'_, 'f> {
    /// Puts passes before this one that fill with nonsense what it writes anew. It then counts as one that needs what is
    /// there, so everything about the order follows as for any other pass.
    pub(crate) fn scramble(&mut self) {
        let Some(pipeline) = self.frame.graph.scramble.clone() else { return };
        let position = self.frame.passes.len() - 1;
        for index in self.frame.graph.declared.passes[position].uses.clone() {
            let UseDecl { resource, uses, needs_old } = self.frame.graph.declared.uses[index];
            let work = if needs_old {
                None
            } else if uses.intersects(Uses::SHADER_WRITE) {
                self.fill(resource, &pipeline).map(|work| (work, Uses::COMPUTE_WRITE))
            } else if uses.intersects(Uses::COPY_DEST) {
                self.flood(resource).map(|work| (work, Uses::COPY_DEST))
            } else {
                self.paint(resource).map(|work| (work, Uses::RENDER_TARGET))
            };
            if let Some((work, uses)) = work {
                self.frame.graph.declared.uses[index].needs_old = true;
                self.insert_before(work, UseDecl { resource, uses, needs_old: false });
            }
        }
    }

    /// Commands that fill all mip levels of a texture, or a buffer.
    fn fill(&mut self, resource: usize, pipeline: &Pipeline) -> Option<PassWork<'f>> {
        let graph = &mut self.frame.graph;
        let (shape, format, bytes) = {
            let source = &graph.sources[resource];
            (source.shape(), source.format(), source.bytes())
        };
        let mut parts = Vec::new();
        if graph.declared.resources[resource].is_texture {
            let integers = matches!(format, Format::R8Uint | Format::R32Uint);
            let kind = 2 * u32::from(integers) + u32::from(shape.layers > 1);
            let is_float = matches!(
                format,
                Format::R16Float
                    | Format::Rg16Float
                    | Format::Rgba16Float
                    | Format::R32Float
                    | Format::Rgba32Float
                    | Format::Rg11B10Float
            );
            // The other formats can't hold "not a number".
            let number = if is_float { f32::NAN } else { LOUD[0] };
            for mip in 0..shape.mips {
                let target = graph.view(resource, ViewKind::Write(mip)).ok()?;
                let size = Extent::new((shape.size.width >> mip).max(1), (shape.size.height >> mip).max(1));
                let push = Scramble { target, kind, width: size.width, height: size.height, number, first: 0 };
                let [x, y, _] = size.groups(8);
                parts.push((push, [x, y, shape.layers.into()]));
            }
        } else {
            let target = graph.view(resource, ViewKind::Write(0)).ok()?;
            let words = (bytes / 4) as u32;
            // Whole rows, and then what is left as a shorter one.
            let rows = [(Extent::new(ROW, words / ROW), 0), (Extent::new(words % ROW, 1), words / ROW * ROW)];
            for (size, first) in rows.into_iter().filter(|(size, _)| size.width > 0 && size.height > 0) {
                let push = Scramble { target, kind: 4, width: size.width, height: size.height, number: 0.0, first };
                parts.push((push, size.groups(8)));
            }
        }
        let pipeline = pipeline.clone();
        let work = Work::Record(Box::new(move |commands| {
            commands.pipeline(&pipeline);
            for (push, groups) in parts {
                commands.push(&push);
                commands.dispatch(groups);
            }
        }));
        Some(PassWork { work, ..PassWork::default() })
    }

    /// Commands that copy nonsense into a whole buffer. Shaders may not be allowed to write it. Textures are only ever
    /// copied as a whole, so nothing can be left of what was in them.
    fn flood(&mut self, resource: usize) -> Option<PassWork<'f>> {
        if self.frame.graph.declared.resources[resource].is_texture {
            return None;
        }
        let nonsense = self.frame.upload(&NONSENSE.to_le_bytes().repeat(1024)).ok()?;
        let work = Work::Record(Box::new(move |commands| commands.repeat_upload(&nonsense, BufferId::new(resource))));
        Some(PassWork { work, ..PassWork::default() })
    }

    /// A loud colour in a target that this pass promises to cover.
    fn paint(&mut self, resource: usize) -> Option<PassWork<'f>> {
        let colors = &self.frame.passes.last()?.colors;
        let replaces = colors.iter().flatten().any(|(target, load)| *target == resource && *load == LoadOp::Keep);
        // Direct3D warns about clearing to another colour than the one a texture was made for, so this is for those that
        // the graph makes itself.
        let Source::Texture { clear, .. } = &mut self.frame.graph.sources[resource] else { return None };
        if !replaces {
            return None;
        }
        *clear = LOUD;
        let mut work = PassWork { work: Work::Record(Box::new(|_| ())), ..PassWork::default() };
        work.colors[0] = Some((resource, LoadOp::Clear(LOUD)));
        Some(work)
    }

    fn insert_before(&mut self, work: PassWork<'f>, used: UseDecl) {
        let declared = &mut self.frame.graph.declared;
        let position = declared.passes.len() - 1;
        let PassDecl { name, prefers_compute, .. } = declared.passes[position];
        let start = declared.uses.len();
        declared.uses.push(used);
        declared.passes.insert(position, PassDecl { name, prefers_compute, essential: false, uses: start..start + 1 });
        self.frame.passes.insert(position, work);
    }
}
