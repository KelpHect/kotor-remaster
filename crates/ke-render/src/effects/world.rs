use std::collections::BTreeMap;
use std::sync::Arc;

use ke_anim::{Moment, Play, Pose, Skeleton};
use ke_assets::{Assets, Hold, Priority, Shape, ShapePart, State, Texture};
use ke_formats::area::Are;
use ke_formats::gff::Gff;
use ke_formats::model::{EmitterFlags, NodeKind, Property};
use ke_formats::{CodePage, ResRef, ResType};
use ke_gpu::Device;
use ke_graph::Frame;
use ke_math::{Affine3, Vec3};

use super::{
    Flares, Gust, Obstacle, QuadList, Quads, Source, SourceInput, SourceShow, Surfaces, Surroundings, View, Wind,
    draw_sources,
};
use crate::scene::{Canvas, Figure, FigureId, Scene, Textures};
use crate::{RenderError, Shot};

/// Everything in a world that moves on its own.
#[derive(Debug)]
pub(crate) struct Effects {
    assets: Assets,
    layout: ResRef,
    wind: Wind,
    surfaces: Surfaces,
    /// Whether the surfaces have the faces of all rooms.
    has_rooms: bool,
    carriers: BTreeMap<FigureId, Carrier>,
    /// The last step that has gone by.
    step: Option<u64>,
    /// How far the moment of the frame is on the way from the step before to that one.
    share: f32,
    particles: QuadList,
    flares: QuadList,
    quads: Quads,
}

/// A model in the world, and what moves on it.
#[derive(Debug)]
struct Carrier {
    skeleton: Arc<Skeleton>,
    source: Option<Source>,
    lamps: Vec<Lamp>,
    /// Keeps the textures of the particles and flares loaded.
    _textures: Vec<Hold<Texture>>,
    /// Its triangles, once something can bounce off them or be hidden by them.
    shape: Option<Hold<Shape>>,
    solid: Solid,
    /// Where the model is at the moment of the frame.
    place: Affine3,
    scale: f32,
    opacity: f32,
}

/// A light with flares.
#[derive(Debug)]
struct Lamp {
    node: usize,
    flares: Flares,
    /// Where it was after the step before and the last one. Nothing before the first.
    places: Option<[Vec3; 2]>,
    color: Vec3,
}

/// What rays hit of a model.
#[derive(Debug)]
enum Solid {
    /// It isn't loaded yet, or nobody asked for it.
    Unknown,
    /// It is a room, and among the surfaces of the area.
    Room,
    Object(Obstacle),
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
            has_rooms: false,
            carriers: BTreeMap::new(),
            step: None,
            share: 1.0,
            particles: QuadList::default(),
            flares: QuadList::default(),
            quads: Quads::new(device)?,
        })
    }

    /// Lets the steps go by that the game has made since the last frame.
    pub(crate) fn update(&mut self, scene: &Scene, shot: &Shot<'_>) {
        let area = &shot.after.area;
        if self.layout != area.layout {
            self.enter(area.layout);
        }
        let now = shot.after.step;
        self.take_over(&scene.figures_in(now));
        self.load_shapes(scene);

        // Nothing has gone by before the first frame, but what it shows has to begin.
        let steps = self.step.map_or(1, |last| now.saturating_sub(last)).min(MOST_STEPS);
        self.step = Some(now);
        self.share = if shot.before.step == now { 1.0 } else { shot.fraction };
        let eye = shot.moment_camera().eye;
        for step in (now + 1).saturating_sub(steps)..=now {
            self.make_step(step, eye, &scene.figures_in(step));
        }
    }

    fn enter(&mut self, layout: ResRef) {
        self.layout = layout;
        self.carriers.clear();
        self.surfaces = Surfaces::default();
        self.has_rooms = false;
        let file = self.assets.layers().find(layout.as_str(), ResType::ARE);
        let area = file.and_then(|file| Gff::read(&file.read().ok()?).ok());
        let area = area.map(|area| Are::read(&area.root, CodePage::Western));
        self.wind = Wind::new(area.map_or(0, |area| area.weather.wind), 1);
    }

    /// Keeps what moves on the figures that are still there, and begins with it on new ones.
    fn take_over(&mut self, figures: &[(&Figure, Affine3)]) {
        let mut there = BTreeMap::new();
        for (figure, _) in figures {
            let (id, Some(skeleton)) = (figure.id(), figure.skeleton()) else { continue };
            let known = self.carriers.remove(&id).filter(|carrier| Arc::ptr_eq(&carrier.skeleton, skeleton));
            let mut carrier = known.unwrap_or_else(|| Carrier::new(id, skeleton, &self.assets));
            (carrier.place, carrier.scale, carrier.opacity) = (figure.place(), figure.scale(), figure.opacity());
            there.insert(id, carrier);
        }
        self.carriers = there;
    }

    /// Brings together what particles bounce off and what hides flares, once there is something that needs it.
    fn load_shapes(&mut self, scene: &Scene) {
        if !self.carriers.values().any(Carrier::needs_shapes) {
            return;
        }
        let Self { assets, carriers, surfaces, .. } = self;
        let mut missing = 0;
        for (figure, is_room) in scene.models() {
            let Some(carrier) = carriers.get_mut(&figure.id()) else { continue };
            if !matches!(carrier.solid, Solid::Unknown) {
                continue;
            }
            let hold = || assets.hold(assets.handle(figure.dress().model.as_str()), Priority::Now);
            let shape = match carrier.shape.get_or_insert_with(hold).get() {
                State::Ready(shape) => shape,
                State::StandIn(_) => Arc::default(),
                State::Waiting => {
                    missing += usize::from(is_room);
                    continue;
                }
            };
            carrier.solid = if is_room {
                surfaces.add_room(carrier.faces(&shape));
                Solid::Room
            } else {
                Solid::Object(Obstacle::new(shape, &carrier.skeleton))
            };
        }
        self.has_rooms = missing == 0;
    }

    fn make_step(&mut self, step: u64, eye: Vec3, figures: &[(&Figure, Affine3)]) {
        self.wind.step();
        let around = Surroundings { eye, wind: &self.wind, surfaces: &self.surfaces };
        let mut gusts: Vec<Gust> = Vec::new();
        for (figure, place) in figures {
            if let Some(carrier) = self.carriers.get_mut(&figure.id()) {
                carrier.step(figure.plays(), step, *place, &around, &mut gusts);
            }
        }
        gusts.into_iter().for_each(|gust| self.wind.push(gust));

        let has_lamps = |figure: &Figure| self.carriers.get(&figure.id()).is_some_and(|it| !it.lamps.is_empty());
        let lit: Vec<FigureId> = figures.iter().filter(|(it, _)| has_lamps(it)).map(|(it, _)| it.id()).collect();
        for id in lit {
            let mut lamps = self.carriers.get_mut(&id).map(|it| std::mem::take(&mut it.lamps)).unwrap_or_default();
            for lamp in &mut lamps {
                let Some([_, light]) = lamp.places else { continue };
                lamp.flares.step(light, eye, || self.hides(eye, light, step, figures));
            }
            if let Some(carrier) = self.carriers.get_mut(&id) {
                carrier.lamps = lamps;
            }
        }
    }

    /// Whether something stands between the camera and a light. As long as rooms are missing, they could.
    fn hides(&self, eye: Vec3, light: Vec3, step: u64, figures: &[(&Figure, Affine3)]) -> bool {
        !self.has_rooms
            || self.surfaces.blocks(eye, light)
            || figures.iter().any(|(figure, place)| {
                let carrier = self.carriers.get(&figure.id());
                carrier.is_some_and(|carrier| carrier.hides(eye, light, figure, step, place))
            })
    }

    /// Adds the pass that draws particles and bolts. The original does that after everything else but blades and flares.
    pub(crate) fn add_particles<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        canvas: &Canvas<'_, 'f>,
        textures: &Textures,
    ) -> Result<(), RenderError> {
        let sources = self.carriers.values().filter_map(|carrier| {
            let source = carrier.source.as_ref()?;
            let Carrier { place, scale, opacity, .. } = *carrier;
            Some(SourceShow { source, position: place.translation, scale, opacity })
        });
        self.particles.clear();
        draw_sources(&sources.collect::<Vec<_>>(), self.share, &sight(canvas), &mut self.particles);
        self.quads.add(frame, "particles", canvas, textures, &self.assets, &self.particles)
    }

    /// Adds the pass that draws lens flares. The original does that last.
    pub(crate) fn add_flares<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        canvas: &Canvas<'_, 'f>,
        textures: &Textures,
    ) -> Result<(), RenderError> {
        let view = sight(canvas);
        self.flares.clear();
        for lamp in self.carriers.values().flat_map(|carrier| &carrier.lamps) {
            let Some([before, now]) = lamp.places else { continue };
            let light = before.lerp(now, self.share);
            lamp.flares.draw(light, lamp.color, self.share, &view, &mut self.flares);
        }
        self.quads.add(frame, "flares", canvas, textures, &self.assets, &self.flares)
    }
}

fn sight(canvas: &Canvas<'_, '_>) -> View {
    let camera = &canvas.view.camera;
    View::new(camera.eye, camera.forward, camera.up)
}

impl Carrier {
    fn new(id: FigureId, skeleton: &Arc<Skeleton>, assets: &Assets) -> Self {
        let source = Source::new(skeleton, id.seed());
        let lamps = skeleton.model().nodes.iter().enumerate().filter_map(|(node, it)| {
            let NodeKind::Light(light) = &it.kind else { return None };
            Some(Lamp { node, flares: Flares::new(light)?, places: None, color: Vec3::ZERO })
        });
        let lamps: Vec<Lamp> = lamps.collect();
        let textures = source.iter().flat_map(Source::emitters).filter_map(|emitter| emitter.node().texture);
        let textures = textures.chain(lamps.iter().flat_map(|lamp| lamp.flares.textures()));
        let hold = |name: ResRef| assets.hold(assets.handle(name.as_str()), Priority::Now);
        Self {
            skeleton: Arc::clone(skeleton),
            _textures: textures.map(hold).collect(),
            source,
            lamps,
            shape: None,
            solid: Solid::Unknown,
            place: Affine3::IDENTITY,
            scale: 1.0,
            opacity: 1.0,
        }
    }

    /// Whether something on it bounces off rooms, or can be hidden.
    fn needs_shapes(&self) -> bool {
        let mut emitters = self.source.iter().flat_map(Source::emitters);
        !self.lamps.is_empty() || emitters.any(|emitter| emitter.node().flags.contains(EmitterFlags::BOUNCE))
    }

    /// Where the nodes are in the space of the model.
    fn nodes(&self, plays: &[Play], step: u64) -> Vec<Affine3> {
        let mut nodes = vec![Affine3::IDENTITY; self.skeleton.model().nodes.len()];
        Pose::new(&self.skeleton, plays, None, Moment { step, fraction: 0.0 }).places(&mut nodes);
        nodes
    }

    /// The faces of a room in the world, one part after the other.
    fn faces(&self, shape: &Shape) -> Vec<Vec<[Vec3; 3]>> {
        let nodes = self.nodes(&[], 0);
        let part = |part: &ShapePart| {
            let place = self.place * nodes.get(part.node as usize).copied().unwrap_or(Affine3::IDENTITY);
            let positions: Vec<Vec3> = part.positions.iter().map(|at| place.transform_point3(*at)).collect();
            part.triangles.iter().map(|corners| corners.map(|vertex| positions[usize::from(vertex)])).collect()
        };
        shape.parts.iter().map(part).collect()
    }

    /// Lets a step go by. The model is at `place` at its end.
    fn step(&mut self, plays: &[Play], step: u64, place: Affine3, around: &Surroundings<'_>, gusts: &mut Vec<Gust>) {
        if self.source.is_none() && self.lamps.is_empty() {
            return;
        }
        let mut nodes = self.nodes(plays, step);
        nodes.iter_mut().for_each(|node| *node = place * *node);
        let pose = Pose::new(&self.skeleton, plays, None, Moment { step, fraction: 0.0 });
        for lamp in &mut self.lamps {
            let now = nodes[lamp.node].translation;
            lamp.places = Some([lamp.places.map_or(now, |[_, last]| last), now]);
            lamp.color = pose.vector(lamp.node, Property::LIGHT_COLOR, Vec3::ZERO);
        }
        if let Some(source) = &mut self.source {
            let mut events = plays.iter().flat_map(|play| self.skeleton.events(play, step));
            let detonates = events.any(|event| event.name.eq_ignore_ascii_case("detonate"));
            let input = SourceInput { pose: &pose, nodes: &nodes, place, scale: self.scale, detonates, target: None };
            source.step(&input, around, gusts);
        }
    }

    /// Whether this object stands between the camera and a light.
    fn hides(&self, eye: Vec3, light: Vec3, figure: &Figure, step: u64, place: &Affine3) -> bool {
        let Solid::Object(obstacle) = &self.solid else { return false };
        Obstacle::hides(self.skeleton.model().class, figure.opacity())
            && obstacle.blocks(eye, light, place, || self.nodes(figure.plays(), step))
    }
}
