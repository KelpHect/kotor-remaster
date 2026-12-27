use std::sync::Arc;

use ke_anim::Moment;
use ke_assets::{Assets, Hold, Priority, State, Texture};
use ke_formats::area::Are;
use ke_formats::gff::Gff;
use ke_formats::{CodePage, ResRef, ResType, TwoDa};
use ke_frame::Camera;
use ke_gpu::Device;
use ke_graph::Frame;
use ke_math::{Affine3, Vec3, Vec4};

use super::carrier::{Carrier, Carriers, Solid};
use super::flights::Flights;
use super::sights::Sights;
use super::weather::{Downfall, lightning};
use super::{
    Grass, GrassPass, GrassShow, Gust, Obstacle, Onto, Placement, QuadList, Quads, Surfaces, Surroundings, View, Wind,
};
use crate::scene::{self, Extras, Figure, FigureId, Scene, Textures};
use crate::{RenderError, Shot};

/// Everything that moves on its own, in a world and on the stages of the interface.
#[derive(Debug)]
pub(crate) struct Effects {
    device: Device,
    assets: Assets,
    sights: Sights,
    flights: Flights,
    layout: ResRef,
    wind: Wind,
    surfaces: Surfaces,
    /// Whether the surfaces have the faces of all rooms.
    has_rooms: bool,
    downfall: Option<Downfall>,
    carriers: Carriers,
    /// For every stage what moves on its models.
    stages: Vec<Carriers>,
    /// What was listed last.
    list: QuadList,
    grass: Option<Grass>,
    /// Keeps its textures loaded.
    grass_textures: Vec<Hold<Texture>>,
    /// Whether the player wants to see grass.
    wants_grass: bool,
}

impl Effects {
    pub(crate) fn new(device: &Device, assets: Assets) -> Self {
        Self {
            device: device.clone(),
            sights: Sights::new(assets.clone()),
            flights: Flights::default(),
            assets,
            layout: ResRef::default(),
            wind: Wind::new(0, 1),
            surfaces: Surfaces::default(),
            has_rooms: false,
            downfall: None,
            carriers: Carriers::default(),
            stages: Vec::new(),
            list: QuadList::default(),
            grass: None,
            grass_textures: Vec::new(),
            wants_grass: true,
        }
    }

    /// Says what the player wants to see: grass, and whether the picture may bend behind somebody who hides.
    pub(crate) fn show(&mut self, grass: bool, bends: bool) {
        self.wants_grass = grass;
        self.sights.set_bends(bends);
    }

    /// The wind of the area.
    pub(crate) fn wind(&self) -> &Wind {
        &self.wind
    }

    /// What the visual effects of the game add to the world in this frame. The scene is still that of the last one.
    pub(crate) fn see(&mut self, scene: &Scene, shot: &Shot<'_>) -> Extras {
        let mut extras = self.sights.update(shot.after, |object, name| scene.node(object, name));
        extras.models.extend(lightning(shot.after));
        self.flights.show(scene, shot, &mut extras);
        let fraction = if shot.before.step == shot.after.step { 1.0 } else { shot.fraction };
        extras.models.extend(self.carriers.thrown(shot.after.step, fraction));
        extras
    }

    /// Lets the steps go by that the game has made since the last frame.
    ///
    /// `aspect` is the width of the picture divided by its height.
    pub(crate) fn update(&mut self, scene: &Scene, shot: &Shot<'_>, aspect: f32) {
        let area = &shot.after.area;
        if self.layout != area.layout {
            self.enter(area.layout);
        }
        let falls = area.weather.map(|weather| weather.kind);
        if self.downfall.as_ref().map(Downfall::kind) != falls {
            self.downfall = falls.map(|kind| Downfall::new(kind, &self.assets));
        }
        let now = shot.after.step;
        let (moment, share) = match shot.before.step {
            step if step == now => (Moment { step, fraction: 0.0 }, 1.0),
            step => (Moment { step, fraction: shot.fraction }, shot.fraction),
        };
        self.carriers.take_over(&scene.figures(), moment, &self.assets, |figure| scene.shows(figure));
        self.load_shapes(scene);
        let camera = shot.moment_camera();
        let sight = scene::View { camera, aspect, fog: None }.sides();
        for step in self.carriers.go_to(now, share) {
            self.make_step(step, camera.eye, &sight, scene);
            if let Some(downfall) = &mut self.downfall {
                let around =
                    Surroundings { eye: camera.eye, sight: &sight, wind: &self.wind, surfaces: &self.surfaces };
                downfall.step(step, &camera, shot.after.focus.z, &around, &self.assets);
            }
        }
        if let Some(grass) = &mut self.grass {
            grass.show(share);
        }
    }

    /// Lets the steps go by on the stages that the interface shows in this frame. There is no wind on them, and nothing that
    /// particles bounce off or that hides a light.
    pub(crate) fn update_stages(&mut self, scene: &Scene, count: usize) {
        self.stages.resize_with(count, Carriers::default);
        let (wind, surfaces) = (Wind::new(0, 1), Surfaces::default());
        for (place, stage) in self.stages.iter_mut().enumerate() {
            let Some((shown, camera)) = scene.stage_at(place).and_then(|shown| Some((shown, shown.camera()?))) else {
                continue;
            };
            let around = Surroundings { eye: camera.eye, sight: &[], wind: &wind, surfaces: &surfaces };
            // The moment lies between its step and the next.
            let moment = shown.moment();
            let now = moment.step + 1;
            stage.take_over(&shown.figures(), moment, &self.assets, |_| true);
            for step in stage.go_to(now, moment.fraction) {
                for (figure, place) in shown.figures_in(step) {
                    let Some(carrier) = stage.all.get_mut(&figure.id()) else { continue };
                    carrier.step(figure.plays(), step, place, None, &around, &mut Vec::new());
                    carrier.lamps.iter_mut().for_each(|lamp| lamp.step(camera.eye, |_| false));
                }
            }
        }
    }

    fn enter(&mut self, layout: ResRef) {
        self.layout = layout;
        self.carriers.all.clear();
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

    /// Brings together what particles bounce off and what hides flares, once there is something that needs it.
    fn load_shapes(&mut self, scene: &Scene) {
        if self.grass.is_none() && !self.carriers.all.values().any(Carrier::needs_shapes) {
            return;
        }
        let Self { assets, carriers, surfaces, grass, grass_textures, .. } = self;
        let mut missing = 0;
        for (figure, is_room) in scene.models() {
            let Some(carrier) = carriers.all.get_mut(&figure.id()) else { continue };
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
                Solid::Object(Obstacle::new(shape, carrier.skeleton()))
            };
        }
        self.has_rooms = missing == 0;
    }

    fn make_step(&mut self, step: u64, eye: Vec3, sight: &[Vec4], scene: &Scene) {
        let (figures, aims) = (&scene.figures_in(step)[..], scene.aims_in(step));
        self.wind.step();
        if let Some(grass) = &mut self.grass {
            grass.step(eye, &self.wind);
        }
        let around = Surroundings { eye, sight, wind: &self.wind, surfaces: &self.surfaces };
        let mut gusts: Vec<Gust> = Vec::new();
        for (figure, place) in figures {
            if let Some(carrier) = self.carriers.all.get_mut(&figure.id()) {
                let aim = aims.get(&figure.id()).map(|place| Placement::from(*place));
                carrier.step(figure.plays(), step, *place, aim, &around, &mut gusts);
            }
        }
        for gust in gusts {
            self.wind.push(gust);
            if let Some(grass) = &mut self.grass {
                grass.push(gust);
            }
        }

        let has_lamps = |figure: &Figure| self.carriers.all.get(&figure.id()).is_some_and(|it| !it.lamps.is_empty());
        let lit: Vec<FigureId> = figures.iter().filter(|(it, _)| has_lamps(it)).map(|(it, _)| it.id()).collect();
        for id in lit {
            let mut lamps = self.carriers.all.get_mut(&id).map(|it| std::mem::take(&mut it.lamps)).unwrap_or_default();
            lamps.iter_mut().for_each(|lamp| lamp.step(eye, |light| self.hides(eye, light, step, figures)));
            if let Some(carrier) = self.carriers.all.get_mut(&id) {
                carrier.lamps = lamps;
            }
        }
    }

    /// Whether something stands between the camera and a light. As long as rooms are missing, they could. The original looks
    /// from the camera too (K1 0x004580c8), so a roof hides the sun from those below it.
    fn hides(&self, eye: Vec3, light: Vec3, step: u64, figures: &[(&Figure, Affine3)]) -> bool {
        !self.has_rooms
            || self.surfaces.blocks(eye, light)
            || figures.iter().any(|(figure, place)| {
                let carrier = self.carriers.all.get(&figure.id());
                carrier.is_some_and(|carrier| carrier.hides(eye, light, figure, step, place))
            })
    }

    /// Whether there is grass to draw.
    pub(crate) fn has_grass(&self) -> bool {
        self.wants_grass && self.grass.is_some()
    }

    /// Adds the pass that draws the grass.
    pub(crate) fn add_grass<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        pass: &GrassPass,
        onto: &Onto<'_, 'f>,
        scene: &Scene,
    ) -> Result<(), RenderError> {
        let Some(grass) = self.grass.as_mut().filter(|_| self.wants_grass) else { return Ok(()) };
        let texture = |name: ResRef| {
            let texture = scene.textures().get(self.assets.handle(name.as_str()))?;
            Some((texture.view, texture.sampler))
        };
        let show = GrassShow { shows: &|room| scene.shows_room(room), texture: &texture };
        pass.add(&self.device, frame, onto, grass, &show)
    }

    /// Lists what moves in the world for a camera, and says whether there is anything.
    pub(crate) fn list(&mut self, camera: &Camera) -> bool {
        self.list.clear();
        let falling = self.downfall.iter().flat_map(Downfall::sources);
        self.carriers.draw(falling, &View::new(camera.eye, camera.forward, camera.up), &mut self.list);
        !self.list.quads().is_empty()
    }

    /// Lists what moves on a stage.
    pub(crate) fn list_stage(&mut self, stage: usize, camera: &Camera) {
        self.list.clear();
        if let Some(stage) = self.stages.get(stage) {
            stage.draw(std::iter::empty(), &View::new(camera.eye, camera.forward, camera.up), &mut self.list);
        }
    }

    /// Adds the pass that draws what was listed last. Everything else is in the picture before.
    pub(crate) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        quads: &Quads,
        onto: &Onto<'_, 'f>,
        textures: &Textures,
    ) -> Result<(), RenderError> {
        quads.add(frame, onto, textures, &self.assets, &self.list)
    }
}
