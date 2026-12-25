use std::ops::Range;

use ke_gpu::{
    BlendMode, DepthTest, Device, Filter, MeshDesc, Outside, Pipeline, SamplerDesc, SamplerIndex, Sampling, ViewIndex,
    shader_data,
};
use ke_graph::{Contents, Frame, TextureId};
use ke_math::Vec4;

use super::{COLOR, DEPTH};
use crate::RenderError;
use crate::scene::{Canvas, MaterialRow, Piece};
use crate::shaders::classic::{BENT_PS, SURFACE_AS, SURFACE_MS, SURFACE_PS};

/// Draws the parts of models.
#[derive(Debug)]
pub(super) struct Surfaces {
    /// By [`State::number`].
    pipelines: Vec<Pipeline>,
    /// Shows a copy of the picture out of place instead of the surface.
    bent: Pipeline,
    ends: SamplerIndex,
}

/// What can't change while the graphics card draws one run of parts.
///
/// How a surface is mixed with what is behind it isn't part of it: the shader multiplies its colour with its alpha, and
/// alpha then says how much of the background is left. That covers, adds and hides with one and the same setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct State {
    writes_depth: bool,
    is_two_sided: bool,
}

/// Parts in the order in which they are drawn.
///
/// The order counts, because surfaces are mixed with what is there already. Mesh shader groups keep it: what an earlier one
/// makes is drawn before what a later one makes.
#[derive(Debug, Default)]
pub(super) struct Draw {
    /// For every amplification shader group the part, then its first meshlet and how many there are.
    tasks: Vec<[u32; 2]>,
    runs: Vec<(State, Range<u32>)>,
}

shader_data! {
    struct Push {
        /// The buffer with the tasks, and where they start in it.
        tasks: ViewIndex,
        first_task: u32,
        /// The copy of the picture for parts that bend it, and how it is read.
        behind: ViewIndex,
        ends: SamplerIndex,
    }
}

/// How many meshlets an amplification shader group looks at: `TASK_MESHLETS` in `surface.hlsli`.
const TASK_MESHLETS: u32 = 32;

impl State {
    const ALL: [Self; 4] = [
        Self { writes_depth: false, is_two_sided: false },
        Self { writes_depth: false, is_two_sided: true },
        Self { writes_depth: true, is_two_sided: false },
        Self { writes_depth: true, is_two_sided: true },
    ];

    fn number(self) -> usize {
        usize::from(self.writes_depth) * 2 + usize::from(self.is_two_sided)
    }
}

impl Draw {
    pub(super) fn add(&mut self, piece: &Piece, material: &MaterialRow) {
        let state = State { writes_depth: material.writes_depth(), is_two_sided: material.is_two_sided() };
        let start = self.tasks.len() as u32;
        let [first, count] = piece.meshlets;
        for at in (first..first + count).step_by(TASK_MESHLETS as usize) {
            self.tasks.push([piece.part, at | (first + count - at).min(TASK_MESHLETS) << 24]);
        }
        let end = self.tasks.len() as u32;
        match self.runs.last_mut() {
            Some((last, tasks)) if *last == state => tasks.end = end,
            _ => self.runs.push((state, start..end)),
        }
    }
}

impl Surfaces {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let surface = |state: State| MeshDesc {
            name: "surface",
            amplification: Some(&SURFACE_AS),
            mesh: &SURFACE_MS,
            pixel: Some(&SURFACE_PS),
            colors: &[COLOR],
            depth_format: Some(DEPTH),
            depth: if state.writes_depth { DepthTest::Write } else { DepthTest::ReadOnly },
            blend: BlendMode::Premultiplied,
            two_sided: state.is_two_sided,
        };
        let pipelines = State::ALL.into_iter().map(|state| device.create_mesh_pipeline(&surface(state)));
        let bent = MeshDesc {
            name: "bent",
            pixel: Some(&BENT_PS),
            blend: BlendMode::Opaque,
            ..surface(State { writes_depth: false, is_two_sided: true })
        };
        Ok(Self {
            pipelines: pipelines.collect::<Result<_, _>>()?,
            bent: device.create_mesh_pipeline(&bent)?,
            ends: device.sampler(SamplerDesc {
                filter: Filter::Linear,
                outside: [Outside::Clamp; 2],
                sampling: Sampling::Value,
            })?,
        })
    }

    /// Draws into the picture. The first pass gives the `background` that fills it before.
    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        name: &'static str,
        canvas: &Canvas<'_, 'f>,
        draw: &Draw,
        background: Option<Vec4>,
    ) -> Result<(), RenderError> {
        self.add_pass(frame, name, canvas, draw, background, None)
    }

    /// Lets the picture bend where these parts are, and doesn't show them (K1 0x004503a0, 0x004331d0).
    pub(super) fn bend<'f>(
        &self,
        frame: &mut Frame<'f>,
        canvas: &Canvas<'_, 'f>,
        draw: &Draw,
    ) -> Result<(), RenderError> {
        let (picture, size) = (canvas.color, frame.size_of(canvas.color));
        let behind = frame.texture("picture behind", COLOR, size);
        let mut copy = frame.pass("copy picture");
        copy.copy_from(picture);
        copy.copy_to(behind, Contents::Replace);
        copy.record(move |commands| commands.copy_texture(picture, behind));
        self.add_pass(frame, "bent", canvas, draw, None, Some(behind))
    }

    fn add_pass<'f>(
        &self,
        frame: &mut Frame<'f>,
        name: &'static str,
        canvas: &Canvas<'_, 'f>,
        draw: &Draw,
        background: Option<Vec4>,
        behind: Option<TextureId<'f>>,
    ) -> Result<(), RenderError> {
        let bytes: Vec<u8> = draw.tasks.as_flattened().iter().flat_map(|word| word.to_le_bytes()).collect();
        let tasks = frame.upload(if bytes.is_empty() { &[0; 8] } else { &bytes })?;
        let mut pass = frame.pass(name);
        canvas.tables.read_in(&mut pass);
        pass.constants(&canvas.view.constants());
        pass.color(canvas.color, background.map_or(Contents::Keep, |color| Contents::Clear(color.to_array())));
        pass.depth(canvas.depth, if background.is_some() { Contents::Clear(()) } else { Contents::Keep });
        let pipeline = |state: &State| if behind.is_some() { &self.bent } else { &self.pipelines[state.number()] };
        let runs: Vec<(Pipeline, Range<u32>)> =
            draw.runs.iter().map(|(state, run)| (pipeline(state).clone(), run.clone())).collect();
        let behind = behind.map_or(ViewIndex::NONE, |behind| pass.read(behind));
        let ends = self.ends;
        pass.record(move |commands| {
            for (pipeline, run) in runs {
                commands.pipeline(&pipeline);
                // A dispatch has room for 65535 groups.
                for first in run.clone().step_by(65_535) {
                    let first_task = tasks.offset() as u32 + first * 8;
                    commands.push(&Push { tasks: tasks.buffer().read_view(), first_task, behind, ends });
                    commands.dispatch_mesh([(run.end - first).min(65_535), 1, 1]);
                }
            }
        });
        Ok(())
    }
}
