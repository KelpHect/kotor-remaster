use std::ops::Range;

use ke_gpu::{Pipeline, UploadSlice, ViewIndex, shader_data};
use ke_graph::{Commands, Frame};

use super::Piece;
use crate::RenderError;

/// Pieces in the order in which they are drawn, cut into work for the shader that leaves out what the camera doesn't see.
///
/// Pieces that follow each other and share a state `S` are drawn by one pipeline.
#[derive(Clone, Debug)]
pub(crate) struct Tasks<S> {
    /// For every amplification shader group the part, then its first meshlet and how many there are.
    tasks: Vec<[u32; 2]>,
    runs: Vec<(S, Range<u32>)>,
}

/// [`Tasks`] that shaders of a frame can read.
#[derive(Debug)]
pub(crate) struct SentTasks<S> {
    tasks: UploadSlice,
    runs: Vec<(S, Range<u32>)>,
}

shader_data! {
    struct Push {
        /// The buffer with the tasks, and where they start in it.
        tasks: ViewIndex,
        first_task: u32,
        /// What a pass has to tell its own shaders.
        first_more: u32,
        second_more: u32,
    }
}

/// How many meshlets an amplification shader group looks at: `TASK_MESHLETS` in `surface.hlsli`.
const TASK_MESHLETS: u32 = 32;

/// The most groups that one dispatch has room for.
const MOST_GROUPS: u32 = 65_535;

impl<S> Default for Tasks<S> {
    fn default() -> Self {
        Self { tasks: Vec::new(), runs: Vec::new() }
    }
}

impl<S: Copy + PartialEq> Tasks<S> {
    pub(crate) fn add(&mut self, piece: &Piece, state: S) {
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

    pub(crate) fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    pub(crate) fn send(&self, frame: &Frame<'_>) -> Result<SentTasks<S>, RenderError> {
        let bytes: Vec<u8> = self.tasks.as_flattened().iter().flat_map(|word| word.to_le_bytes()).collect();
        let tasks = frame.upload(if bytes.is_empty() { &[0; 8] } else { &bytes })?;
        Ok(SentTasks { tasks, runs: self.runs.clone() })
    }
}

impl<S: Copy> SentTasks<S> {
    /// Draws everything, each run with the pipeline for its state.
    pub(crate) fn draw(&self, commands: &mut Commands<'_>, pipeline: impl Fn(S) -> Pipeline) {
        self.draw_with(commands, pipeline, [0; 2]);
    }

    /// The same for shaders that find two more numbers in `b0`, after the two that say where the tasks are.
    pub(crate) fn draw_with(
        &self,
        commands: &mut Commands<'_>,
        pipeline: impl Fn(S) -> Pipeline,
        [first_more, second_more]: [u32; 2],
    ) {
        for (state, run) in &self.runs {
            commands.pipeline(&pipeline(*state));
            for first in run.clone().step_by(MOST_GROUPS as usize) {
                let first_task = self.tasks.offset() as u32 + first * 8;
                let tasks = self.tasks.buffer().read_view();
                commands.push(&Push { tasks, first_task, first_more, second_more });
                commands.dispatch_mesh([(run.end - first).min(MOST_GROUPS), 1, 1]);
            }
        }
    }
}
