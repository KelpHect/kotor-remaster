//! New versions of pipelines while the program runs, for shaders that somebody is working on.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use ke_hlsl::ShaderSource;

use crate::pipeline::{PipelineInner, PipelineState};
use crate::{Device, GpuError};

/// The pipelines whose shaders know their files, and the files that changed since the program was built.
#[derive(Debug, Default)]
pub(crate) struct Watched {
    pipelines: Vec<Weak<PipelineInner>>,
    newest: HashMap<ShaderSource, &'static [u8]>,
}

/// Pipelines made anew from changed shaders. The old ones stay in use until [`apply`](Self::apply).
#[derive(Debug, Default)]
pub struct RemadePipelines {
    ready: Vec<(Weak<PipelineInner>, PipelineState)>,
    /// The pipelines that the driver refused, by name. They stay as they are.
    pub refused: Vec<(String, GpuError)>,
}

impl Device {
    /// The files of all shaders that the living pipelines use, each one once. Empty in a release build, whose shaders don't
    /// know their files.
    pub fn watch_list(&self) -> Vec<ShaderSource> {
        let mut known = HashSet::new();
        let mut sources = Vec::new();
        for pipeline in self.watched().living() {
            let mut recipe = pipeline.state().recipe.clone();
            let of_pipeline = recipe.shaders_mut().filter_map(|shader| shader.source);
            sources.extend(of_pipeline.filter(|source| known.insert(*source)));
        }
        sources
    }

    /// Takes the new DXIL of changed files and makes every pipeline anew that isn't made from the newest version of its
    /// shaders. A pipeline with several changed shaders gets all of them at once, because they may only fit together.
    ///
    /// Call it now and then without new files as well: a pipeline that the program creates after a change starts with the
    /// shader that was built into the program.
    pub fn remake_pipelines(&self, compiled: Vec<(ShaderSource, Vec<u8>)>) -> RemadePipelines {
        let (pipelines, newest) = {
            let mut watched = self.watched();
            // Pipelines borrow their shaders for as long as the program runs. A few kilobytes for every change are fine.
            let compiled = compiled.into_iter().map(|(source, dxil)| (source, &*Vec::leak(dxil)));
            watched.newest.extend(compiled);
            (watched.living(), watched.newest.clone())
        };
        let mut remade = RemadePipelines::default();
        for pipeline in pipelines {
            let mut recipe = pipeline.state().recipe.clone();
            let mut changed = false;
            for shader in recipe.shaders_mut() {
                let new = shader.source.and_then(|source| newest.get(&source));
                if let Some(dxil) = new.filter(|dxil| **dxil != shader.dxil) {
                    shader.dxil = dxil;
                    changed = true;
                }
            }
            if changed {
                match self.compile(&pipeline.name, recipe.clone()) {
                    Ok(state) => remade.ready.push((Arc::downgrade(&pipeline), state)),
                    Err(error) => {
                        // Not again before the next change.
                        pipeline.note(recipe);
                        remade.refused.push((pipeline.name.to_string(), error));
                    }
                }
            }
        }
        remade
    }

    /// Remembers a pipeline if a file belongs to it.
    pub(crate) fn watch(&self, pipeline: &Arc<PipelineInner>) {
        if pipeline.state().recipe.clone().shaders_mut().any(|shader| shader.source.is_some()) {
            self.watched().pipelines.push(Arc::downgrade(pipeline));
        }
    }

    fn watched(&self) -> std::sync::MutexGuard<'_, Watched> {
        self.0.watched.lock().expect("nothing panics while the list is locked")
    }
}

impl Watched {
    fn living(&mut self) -> Vec<Arc<PipelineInner>> {
        self.pipelines.retain(|pipeline| pipeline.strong_count() > 0);
        self.pipelines.iter().filter_map(Weak::upgrade).collect()
    }
}

impl RemadePipelines {
    /// How many pipelines are ready.
    pub fn count(&self) -> usize {
        self.ready.len()
    }

    /// Puts the new pipelines in the place of the old ones. Call it between two frames: lists that are being recorded would
    /// use the old and the new one.
    pub fn apply(self) {
        for (pipeline, state) in self.ready {
            if let Some(pipeline) = pipeline.upgrade() {
                pipeline.replace(state);
            }
        }
    }
}
