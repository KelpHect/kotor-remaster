use std::collections::BTreeMap;
use std::sync::Arc;

use ke_anim::{Moment, Play, Pose, Skeleton};
use ke_assets::{Assets, Hold, MeshKind, Model, Priority, Shape, ShapePart, State, Texture};
use ke_formats::area::Are;
use ke_formats::gff::Gff;
use ke_formats::model::{EmitterFlags, ModelClass, NodeKind, Property};
use ke_formats::{CodePage, ResRef, ResType, TwoDa};
use ke_gpu::Device;
use ke_graph::Frame;
use ke_math::{Affine3, Vec3, Vec4};

use super::{
    Blade, Flares, Grass, GrassPass, GrassShow, Gust, Obstacle, Placement, QuadList, Quads, Source, SourceInput,
    SourceShow, Surfaces, Surroundings, View, Wind, draw_sources,
};
use crate::scene::{self, Canvas, Figure, FigureId, Scene, Textures};
use crate::{RenderError, Shot};

/// Everything in a world that moves on its own.
#[derive(Debug)]
pub(crate) struct Effects {
    device: Device,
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
    list: QuadList,
    quads: Quads,
    grass: Option<Grass>,
    /// Keeps its textures loaded.
    grass_textures: Vec<Hold<Texture>>,
    grass_pass: GrassPass,
}

/// A model in the world, and what moves on it.
#[derive(Debug)]
struct Carrier {
    skeleton: Arc<Skeleton>,
    source: Option<Source>,
    lamps: Vec<Lamp>,
    blades: Vec<Saber>,
    /// Keeps the textures of the particles and flares loaded.
    _textures: Vec<Hold<Texture>>,
    /// Its triangles, once something can bounce off them or be hidden by them.
    shape: Option<Hold<Shape>>,
    solid: Solid,
    /// Where the model is at the moment of the frame.
    place: Affine3,
    scale: f32,
    opacity: f32,
    /// Whether the room it stands in isn't hidden.
    is_shown: bool,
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

/// The blade of a lightsaber.
#[derive(Debug)]
struct Saber {
    model: Arc<Model>,
    /// Its mesh, by its place in the model.
    mesh: usize,
    /// Where it was after the last three steps, from old to new.
    places: [Option<Affine3>; 3],
    /// Where it is at the moment of the frame.
    now: Affine3,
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
            device: device.clone(),
            assets,
            layout: ResRef::default(),
            wind: Wind::new(0, 1),
            surfaces: Surfaces::default(),
            has_rooms: false,
            carriers: BTreeMap::new(),
            step: None,
            share: 1.0,
            list: QuadList::default(),
            quads: Quads::new(device)?,
            grass: None,
            grass_textures: Vec::new(),
            grass_pass: GrassPass::new(device)?,
        })
    }

    /// Lets the steps go by that the game has made since the last frame.
    ///
    /// `aspect` is the width of the picture divided by its height.
    pub(crate) fn update(&mut self, scene: &Scene, shot: &Shot<'_>, aspect: f32) {
        let area = &shot.after.area;
        if self.layout != area.layout {
            self.enter(area.layout);
        }
        let now = shot.after.step;
        self.share = if shot.before.step == now { 1.0 } else { shot.fraction };
        let moment = match shot.before.step {
            step if step == now => Moment { step, fraction: 0.0 },
            step => Moment { step, fraction: shot.fraction },
        };
        self.take_over(scene, now, moment);
        self.load_shapes(scene);

        // Nothing has gone by before the first frame, but what it shows has to begin.
        let steps = self.step.map_or(1, |last| now.saturating_sub(last)).min(MOST_STEPS);
        self.step = Some(now);
        let camera = shot.moment_camera();
        let sight = scene::View { camera, aspect, fog: None }.sides();
        for step in (now + 1).saturating_sub(steps)..=now {
            self.make_step(step, camera.eye, &sight, &scene.figures_in(step));
        }
    }

    fn enter(&mut self, layout: ResRef) {
        self.layout = layout;
        self.carriers.clear();
        self.surfaces = Surfaces::default();
        self.has_rooms = false;
        let layers = self.assets.layers();
        let read = |name: &str, kind| layers.find(name, kind).and_then(|file| file.read().ok());
        let area = read(layout.as_str(), ResType::ARE).and_then(|bytes| Gff::read(&bytes).ok());
        let area = area.map(|area| Are::read(&area.root, CodePage::Western));
        self.wind = Wind::new(area.as_ref().map_or(0, |area| area.weather.wind), 1);
        let surfaces = read("surfacemat", ResType::TWO_DA).and_then(|bytes| TwoDa::read(&bytes).ok());
        self.grass = area.zip(surfaces).and_then(|(area, surfaces)| {
            let column = surfaces.column("Grass");
            let has_grass = |row| surfaces.int(row, column).is_some_and(|value| value != 0);
            Grass::new(&area.grass, (0..surfaces.rows()).map(has_grass).collect())
        });
        self.grass_textures.clear();
    }

    /// Keeps what moves on the figures that are still there, and begins with it on new ones.
    fn take_over(&mut self, scene: &Scene, step: u64, moment: Moment) {
        let mut there = BTreeMap::new();
        for (figure, _) in scene.figures_in(step) {
            let (id, Some(skeleton)) = (figure.id(), figure.skeleton()) else { continue };
            let known = self.carriers.remove(&id).filter(|carrier| Arc::ptr_eq(&carrier.skeleton, skeleton));
            let mut carrier = known.unwrap_or_else(|| Carrier::new(figure, skeleton, &self.assets));
            carrier.follow(figure, moment);
            carrier.is_shown = scene.shows(figure);
            there.insert(id, carrier);
        }
        self.carriers = there;
    }

    /// Brings together what particles bounce off and what hides flares, once there is something that needs it.
    fn load_shapes(&mut self, scene: &Scene) {
        if self.grass.is_none() && !self.carriers.values().any(Carrier::needs_shapes) {
            return;
        }
        let Self { assets, carriers, surfaces, grass, grass_textures, .. } = self;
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
                if let Some(grass) = grass {
                    let nodes = carrier.nodes(&[], Moment::default());
                    for part in &shape.parts {
                        grass.add_room(figure.id(), part, &(carrier.place * nodes[part.node as usize]));
                    }
                    let hold = |name: ResRef| assets.hold(assets.handle(name.as_str()), Priority::Now);
                    *grass_textures = grass.textures().map(hold).collect();
                }
                Solid::Room
            } else {
                Solid::Object(Obstacle::new(shape, &carrier.skeleton))
            };
        }
        self.has_rooms = missing == 0;
    }

    fn make_step(&mut self, step: u64, eye: Vec3, sight: &[Vec4], figures: &[(&Figure, Affine3)]) {
        self.wind.step();
        if let Some(grass) = &mut self.grass {
            grass.step(eye, &self.wind);
        }
        let around = Surroundings { eye, sight, wind: &self.wind, surfaces: &self.surfaces };
        let mut gusts: Vec<Gust> = Vec::new();
        for (figure, place) in figures {
            if let Some(carrier) = self.carriers.get_mut(&figure.id()) {
                carrier.step(figure.plays(), step, *place, &around, &mut gusts);
            }
        }
        for gust in gusts {
            self.wind.push(gust);
            if let Some(grass) = &mut self.grass {
                grass.push(gust);
            }
        }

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

    /// Adds the pass that draws the grass. The original does that after the rooms and before everything that stands in them.
    pub(crate) fn add_grass<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        canvas: &Canvas<'_, 'f>,
        scene: &Scene,
    ) -> Result<(), RenderError> {
        let Some(grass) = &mut self.grass else { return Ok(()) };
        let texture = |name: ResRef| {
            let texture = scene.textures().get(self.assets.handle(name.as_str()))?;
            Some((texture.view, texture.sampler))
        };
        let show = GrassShow { share: self.share, shows: &|room| scene.shows_room(room), texture: &texture };
        self.grass_pass.add(&self.device, frame, canvas, grass, &show)
    }

    /// Adds the pass that draws particles and bolts, then the blades of lightsabers, and lens flares last (K1 0x004514f0).
    /// Everything else is in the picture before.
    pub(crate) fn add<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        canvas: &Canvas<'_, 'f>,
        textures: &Textures,
    ) -> Result<(), RenderError> {
        let sources = self.carriers.values().filter_map(|carrier| {
            let source = carrier.source.as_ref().filter(|_| carrier.is_shown)?;
            let Carrier { place, scale, opacity, .. } = *carrier;
            Some(SourceShow { source, position: place.translation, scale, opacity })
        });
        let camera = &canvas.view.camera;
        let view = View::new(camera.eye, camera.forward, camera.up);
        self.list.clear();
        draw_sources(&sources.collect::<Vec<_>>(), self.share, &view, &mut self.list);
        for (carrier, saber) in
            self.carriers.values().flat_map(|carrier| carrier.blades.iter().map(move |it| (carrier, it)))
        {
            if let Some(blade) = saber.blade(carrier, self.share) {
                blade.draw(&mut self.list);
            }
        }
        for lamp in self.carriers.values().flat_map(|carrier| &carrier.lamps) {
            let Some([before, now]) = lamp.places else { continue };
            let light = before.lerp(now, self.share);
            lamp.flares.draw(light, lamp.color, self.share, &view, &mut self.list);
        }
        self.quads.add(frame, canvas, textures, &self.assets, &self.list)
    }
}

impl Saber {
    /// The blade at the moment of the frame, unless it can't be seen.
    fn blade(&self, carrier: &Carrier, share: f32) -> Option<Blade<'_>> {
        let mesh = &self.model.meshes[self.mesh];
        let MeshKind::LightsaberBlade(shape) = &mesh.kind else { return None };
        let [earlier, before, _] = self.places;
        let before = earlier.or(before).zip(before).map(|(earlier, before)| {
            let [from, to] = [earlier, before].map(Placement::from);
            Affine3::from_rotation_translation(from.turn.slerp(to.turn, share), from.position.lerp(to.position, share))
        });
        (carrier.is_shown && carrier.opacity > 0.0).then_some(Blade {
            shape,
            texture: mesh.material.texture.unwrap_or_default(),
            has_fog: carrier.skeleton.model().fog,
            now: self.now,
            before,
        })
    }
}

impl Carrier {
    fn new(figure: &Figure, skeleton: &Arc<Skeleton>, assets: &Assets) -> Self {
        let source = Source::new(skeleton, figure.id().seed());
        let lamps = skeleton.model().nodes.iter().enumerate().filter_map(|(node, it)| {
            let NodeKind::Light(light) = &it.kind else { return None };
            Some(Lamp { node, flares: Flares::new(light)?, places: None, color: Vec3::ZERO })
        });
        let lamps: Vec<Lamp> = lamps.collect();
        let textures = source.iter().flat_map(Source::emitters).filter_map(|emitter| emitter.node().texture);
        let textures = textures.chain(lamps.iter().flat_map(|lamp| lamp.flares.textures()));
        let hold = |name: ResRef| assets.hold(assets.handle(name.as_str()), Priority::Now);
        let blades = figure.loaded().into_iter().flat_map(|(model, _)| {
            let meshes = model.asset.meshes.iter().enumerate();
            let blades = meshes.filter(|(_, mesh)| matches!(mesh.kind, MeshKind::LightsaberBlade(_)));
            blades.map(|(mesh, _)| Saber {
                model: Arc::clone(&model.asset),
                mesh,
                places: [None; 3],
                now: Affine3::IDENTITY,
            })
        });
        Self {
            skeleton: Arc::clone(skeleton),
            _textures: textures.map(hold).collect(),
            source,
            lamps,
            blades: blades.collect(),
            shape: None,
            solid: Solid::Unknown,
            place: Affine3::IDENTITY,
            scale: 1.0,
            opacity: 1.0,
            is_shown: true,
        }
    }

    /// Takes over how the model is at the moment of the frame.
    fn follow(&mut self, figure: &Figure, moment: Moment) {
        (self.place, self.scale, self.opacity) = (figure.place(), figure.scale(), figure.opacity());
        if !self.blades.is_empty() {
            let nodes = self.nodes(figure.plays(), moment);
            for blade in &mut self.blades {
                blade.now = self.place * nodes[blade.model.meshes[blade.mesh].node as usize];
            }
        }
    }

    /// Whether something on it bounces off rooms, or can be hidden.
    fn needs_shapes(&self) -> bool {
        let mut emitters = self.source.iter().flat_map(Source::emitters);
        !self.lamps.is_empty() || emitters.any(|emitter| emitter.node().flags.contains(EmitterFlags::BOUNCE))
    }

    /// Where the nodes are in the space of the model.
    fn nodes(&self, plays: &[Play], moment: Moment) -> Vec<Affine3> {
        let mut nodes = vec![Affine3::IDENTITY; self.skeleton.model().nodes.len()];
        Pose::new(&self.skeleton, plays, None, moment).places(&mut nodes);
        nodes
    }

    /// The faces of a room in the world, one part after the other.
    fn faces(&self, shape: &Shape) -> Vec<Vec<[Vec3; 3]>> {
        let nodes = self.nodes(&[], Moment::default());
        let part = |part: &ShapePart| {
            let place = self.place * nodes.get(part.node as usize).copied().unwrap_or(Affine3::IDENTITY);
            let positions: Vec<Vec3> = part.positions.iter().map(|at| place.transform_point3(*at)).collect();
            part.triangles.iter().map(|corners| corners.map(|vertex| positions[usize::from(vertex)])).collect()
        };
        shape.parts.iter().map(part).collect()
    }

    /// Lets a step go by. The model is at `place` at its end.
    fn step(&mut self, plays: &[Play], step: u64, place: Affine3, around: &Surroundings<'_>, gusts: &mut Vec<Gust>) {
        if self.source.is_none() && self.lamps.is_empty() && self.blades.is_empty() {
            return;
        }
        let moment = Moment { step, fraction: 0.0 };
        let mut nodes = self.nodes(plays, moment);
        nodes.iter_mut().for_each(|node| *node = place * *node);
        for blade in &mut self.blades {
            let now = nodes[blade.model.meshes[blade.mesh].node as usize];
            blade.places = [blade.places[1], blade.places[2], Some(now)];
        }
        let pose = Pose::new(&self.skeleton, plays, None, moment);
        for lamp in &mut self.lamps {
            let now = nodes[lamp.node].translation;
            lamp.places = Some([lamp.places.map_or(now, |[_, last]| last), now]);
            lamp.color = pose.vector(lamp.node, Property::LIGHT_COLOR, Vec3::ZERO);
        }
        if let Some(source) = &mut self.source {
            if !self.is_shown {
                return source.wait();
            }
            let mut events = plays.iter().flat_map(|play| self.skeleton.events(play, step));
            let detonates = events.any(|event| event.name.eq_ignore_ascii_case("detonate"));
            let input = SourceInput {
                pose: &pose,
                nodes: &nodes,
                place,
                scale: self.scale,
                detonates,
                is_effect: self.skeleton.model().class == ModelClass::Effect,
                target: None,
            };
            source.step(&input, around, gusts);
        }
    }

    /// Whether this object stands between the camera and a light.
    fn hides(&self, eye: Vec3, light: Vec3, figure: &Figure, step: u64, place: &Affine3) -> bool {
        let Solid::Object(obstacle) = &self.solid else { return false };
        Obstacle::hides(self.skeleton.model().class, figure.opacity())
            && obstacle.blocks(eye, light, place, || self.nodes(figure.plays(), Moment { step, fraction: 0.0 }))
    }
}
