use std::collections::BTreeMap;
use std::sync::Arc;

use ke_anim::{Play, Skeleton};
use ke_assets::{Assets, Hold, Priority, Texture};
use ke_formats::ResRef;
use ke_gpu::Device;
use ke_graph::Frame;
use ke_math::Affine3;

use super::{Gust, QuadList, Quads, Source, SourceInput, SourceShow, Surfaces, Surroundings, View, Wind, draw_sources};
use crate::scene::{Canvas, FigureId, Scene, Textures};
use crate::{RenderError, Shot};

/// Everything in a world that moves on its own.
#[derive(Debug)]
pub(crate) struct Effects {
    assets: Assets,
    layout: ResRef,
    wind: Wind,
    surfaces: Surfaces,
    carriers: BTreeMap<FigureId, Carrier>,
    /// The last step that has gone by.
    step: Option<u64>,
    /// How far the moment of the frame is on the way from the step before to that one.
    share: f32,
    list: QuadList,
    quads: Quads,
}

/// A model in the world, and what moves on it.
#[derive(Debug)]
struct Carrier {
    skeleton: Arc<Skeleton>,
    source: Option<Source>,
    /// Keeps the textures of the particles loaded.
    _textures: Vec<Hold<Texture>>,
    /// Where the model is at the moment of the frame.
    place: Affine3,
    scale: f32,
    opacity: f32,
}

/// The most steps that go by in a frame. After a longer pause the original goes on as if only a tenth of a second had
/// passed (K1 0x004509b0).
const MOST_STEPS: u64 = 6;

impl Effects {
    pub(crate) fn new(device: &Device, assets: Assets) -> Result<Self, RenderError> {
        Ok(Self {
            assets,
            layout: ResRef::default(),
            wind: Wind::new(0, 1),
            surfaces: Surfaces::default(),
            carriers: BTreeMap::new(),
            step: None,
            share: 1.0,
            list: QuadList::default(),
            quads: Quads::new(device)?,
        })
    }

    /// Lets the steps go by that the game has made since the last frame.
    pub(crate) fn update(&mut self, scene: &Scene, shot: &Shot<'_>) {
        let area = &shot.after.area;
        if self.layout != area.layout {
            self.layout = area.layout;
            self.carriers.clear();
        }
        let now = shot.after.step;
        let mut there = BTreeMap::new();
        for (figure, _) in scene.figures_in(now) {
            let (id, Some(skeleton)) = (figure.id(), figure.skeleton()) else { continue };
            let known = self.carriers.remove(&id).filter(|carrier| Arc::ptr_eq(&carrier.skeleton, skeleton));
            let mut carrier = known.unwrap_or_else(|| Carrier::new(id, skeleton, &self.assets));
            (carrier.place, carrier.scale, carrier.opacity) = (figure.place(), figure.scale(), figure.opacity());
            there.insert(id, carrier);
        }
        self.carriers = there;

        // Nothing has gone by before the first frame, but what it shows has to begin.
        let steps = self.step.map_or(1, |last| now.saturating_sub(last)).min(MOST_STEPS);
        self.step = Some(now);
        self.share = if shot.before.step == now { 1.0 } else { shot.fraction };
        for step in (now + 1).saturating_sub(steps)..=now {
            self.wind.step();
            let around = Surroundings { eye: shot.moment_camera().eye, wind: &self.wind, surfaces: &self.surfaces };
            let mut gusts: Vec<Gust> = Vec::new();
            for (figure, place) in scene.figures_in(step) {
                if let Some(carrier) = self.carriers.get_mut(&figure.id()) {
                    carrier.step(figure.plays(), step, place, &around, &mut gusts);
                }
            }
            gusts.into_iter().for_each(|gust| self.wind.push(gust));
        }
    }

    /// Adds the pass that draws particles and bolts. The original does that after everything else but blades and flares.
    pub(crate) fn add_particles<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        canvas: &Canvas<'_, 'f>,
        textures: &Textures,
    ) -> Result<(), RenderError> {
        let camera = &canvas.view.camera;
        let sources = self.carriers.values().filter_map(|carrier| {
            let source = carrier.source.as_ref()?;
            let Carrier { place, scale, opacity, .. } = *carrier;
            Some(SourceShow { source, position: place.translation, scale, opacity })
        });
        self.list.clear();
        let view = View::new(camera.eye, camera.forward, camera.up);
        draw_sources(&sources.collect::<Vec<_>>(), self.share, &view, &mut self.list);
        self.quads.add(frame, "particles", canvas, textures, &self.assets, &self.list)
    }
}

impl Carrier {
    fn new(id: FigureId, skeleton: &Arc<Skeleton>, assets: &Assets) -> Self {
        let source = Source::new(skeleton, id.seed());
        let textures = source.iter().flat_map(Source::emitters).filter_map(|emitter| emitter.node().texture);
        let hold = |name: ResRef| assets.hold(assets.handle(name.as_str()), Priority::Now);
        Self {
            skeleton: Arc::clone(skeleton),
            _textures: textures.map(hold).collect(),
            source,
            place: Affine3::IDENTITY,
            scale: 1.0,
            opacity: 1.0,
        }
    }

    /// Lets a step go by. The model is at `place` at its end.
    fn step(&mut self, plays: &[Play], step: u64, place: Affine3, around: &Surroundings<'_>, gusts: &mut Vec<Gust>) {
        let Self { skeleton, scale, source, .. } = self;
        if let Some(source) = source {
            source.step(&SourceInput { skeleton, plays, step, place, scale: *scale, target: None }, around, gusts);
        }
    }
}
