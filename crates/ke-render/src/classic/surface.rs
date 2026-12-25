use std::ops::Range;

use ke_gpu::{BlendMode, DepthTest, Device, MeshDesc, Pipeline, ViewIndex, shader_data};
use ke_graph::{Contents, Frame};
use ke_math::Vec3;

use super::{COLOR, DEPTH};
use crate::RenderError;
use crate::scene::{Canvas, Figure, Materials};
use crate::shaders::classic::{SURFACE_AS, SURFACE_MS, SURFACE_PS};

/// Draws the parts of models.
#[derive(Debug)]
pub(super) struct Surfaces {
    /// By [`State::number`].
    pipelines: Vec<Pipeline>,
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
    /// Adds all meshes of a figure.
    pub(super) fn add(&mut self, figure: &Figure, materials: &Materials) {
        for part in figure.parts() {
            let material = materials.table.get(part.material);
            let state = State { writes_depth: material.writes_depth(), is_two_sided: material.is_two_sided() };
            let start = self.tasks.len() as u32;
            let level = &part.mesh.levels[0];
            for first in (level.first..level.first + level.count).step_by(TASK_MESHLETS as usize) {
                let count = (level.first + level.count - first).min(TASK_MESHLETS);
                self.tasks.push([part.part, first | count << 24]);
            }
            let end = self.tasks.len() as u32;
            match self.runs.last_mut() {
                Some((last, tasks)) if *last == state => tasks.end = end,
                _ => self.runs.push((state, start..end)),
            }
        }
    }
}

impl Surfaces {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let pipeline = |state: State| {
            device.create_mesh_pipeline(&MeshDesc {
                name: "surface",
                amplification: Some(&SURFACE_AS),
                mesh: &SURFACE_MS,
                pixel: Some(&SURFACE_PS),
                colors: &[COLOR],
                depth_format: Some(DEPTH),
                depth: if state.writes_depth { DepthTest::Write } else { DepthTest::ReadOnly },
                blend: BlendMode::Premultiplied,
                two_sided: state.is_two_sided,
            })
        };
        Ok(Self { pipelines: State::ALL.into_iter().map(pipeline).collect::<Result<_, _>>()? })
    }

    /// Draws into the picture. The first pass of a frame gives the `background` that fills it before.
    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        name: &'static str,
        canvas: &Canvas<'_, 'f>,
        draw: &Draw,
        background: Option<Vec3>,
    ) -> Result<(), RenderError> {
        let bytes: Vec<u8> = draw.tasks.as_flattened().iter().flat_map(|word| word.to_le_bytes()).collect();
        let tasks = frame.upload(if bytes.is_empty() { &[0; 8] } else { &bytes })?;
        let mut pass = frame.pass(name);
        canvas.tables.read_in(&mut pass);
        pass.constants(&canvas.view.constants());
        pass.color(
            canvas.color,
            background.map_or(Contents::Keep, |color| Contents::Clear(color.extend(1.0).to_array())),
        );
        pass.depth(canvas.depth, if background.is_some() { Contents::Clear(()) } else { Contents::Keep });
        let runs: Vec<(Pipeline, Range<u32>)> =
            draw.runs.iter().map(|(state, run)| (self.pipelines[state.number()].clone(), run.clone())).collect();
        pass.record(move |commands| {
            for (pipeline, run) in runs {
                commands.pipeline(&pipeline);
                // A dispatch has room for 65535 groups.
                for first in run.clone().step_by(65_535) {
                    let first_task = tasks.offset() as u32 + first * 8;
                    commands.push(&Push { tasks: tasks.buffer().read_view(), first_task });
                    commands.dispatch_mesh([(run.end - first).min(65_535), 1, 1]);
                }
            }
        });
        Ok(())
    }
}
