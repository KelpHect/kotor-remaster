//! The GPU scene: everything that is drawn, in tables that shaders index. Only what changed is sent.
//!
//! The snapshots of the game say what is there. The scene holds the assets for that, brings them to the graphics card when
//! they are loaded, and gives every mesh of every model a row in the table of parts.

mod area;
mod figure;
mod lights;
mod loader;
mod materials;
mod models;
mod rigs;
mod textures;
mod view;

use std::collections::BTreeMap;

use ke_assets::{AnyHandle, Assets};
use ke_frame::{Instance, ObjectId, Snapshot};
use ke_gpu::{Device, ViewIndex};
use ke_graph::{BufferId, Frame, Pass, TextureId};
use ke_math::{Affine3, Vec3};

use crate::rows::{Copies, Table};
use crate::{RenderError, Shot};
use area::Area;
use loader::Loader;
use models::Models;
use rigs::Rigs;

pub(crate) use figure::{Figure, PartRow};
pub(crate) use lights::LightsRow;
pub(crate) use materials::Materials;
pub(crate) use textures::Textures;
pub(crate) use view::View;

/// Everything that is drawn.
#[derive(Debug)]
pub(crate) struct Scene {
    device: Device,
    assets: Assets,
    /// The changes of the assets up to here were taken in.
    seen: u64,
    loader: Loader,
    textures: Textures,
    models: Models,
    rigs: Rigs,
    pub(crate) materials: Materials,
    parts: Table<PartRow>,
    lights: Table<LightsRow>,
    area: Area,
    objects: BTreeMap<ObjectId, Object>,
}

/// A thing in the area, with what hangs on it.
#[derive(Debug)]
struct Object {
    model: ke_formats::ResRef,
    figure: Figure,
    /// The middle of the figure in the last frame.
    position: Vec3,
    lights: u32,
}

/// Which figure of the world something belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum FigureId {
    /// A room, by its place in the layout.
    Room(u32),
    /// An object.
    Object(ObjectId),
}

impl FigureId {
    /// A number to begin random numbers with, another one for every figure.
    pub(crate) fn seed(self) -> u32 {
        match self {
            Self::Room(room) => room,
            Self::Object(object) => object.raw() ^ 0x8000_0000,
        }
    }
}

/// What the passes that draw into one picture have in common.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Canvas<'a, 'f> {
    pub(crate) tables: SceneTables<'f>,
    pub(crate) view: &'a View,
    /// The picture so far. Its alpha means nothing.
    pub(crate) color: TextureId<'f>,
    /// Depth is reversed: 1 is near and 0 is far.
    pub(crate) depth: TextureId<'f>,
}

/// The tables of the scene in one frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SceneTables<'f> {
    parts: BufferId<'f>,
    meshes: BufferId<'f>,
    materials: BufferId<'f>,
    lights: BufferId<'f>,
}

ke_gpu::shader_data! {
    /// `Frame` in `scene.hlsli`.
    pub(crate) struct FrameConstants {
        parts: ViewIndex,
        meshes: ViewIndex,
        materials: ViewIndex,
        lights: ViewIndex,
        seconds: f32,
    }
}

impl Scene {
    pub(crate) fn new(device: &Device, assets: Assets) -> Result<Self, RenderError> {
        let no_sampler = device.sampler(ke_gpu::SamplerDesc {
            filter: ke_gpu::Filter::Nearest,
            outside: [ke_gpu::Outside::Repeat; 2],
            sampling: ke_gpu::Sampling::Value,
        })?;
        let mut lights = Table::new("lights");
        // The first row is that of the rooms.
        lights.take([LightsRow::ambient(Vec3::ZERO)].into_iter());
        Ok(Self {
            device: device.clone(),
            assets,
            seen: 0,
            loader: Loader::new(device),
            textures: Textures::default(),
            models: Models::new(),
            rigs: Rigs::default(),
            materials: Materials::new(no_sampler),
            parts: Table::new("parts"),
            lights,
            area: Area::default(),
            objects: BTreeMap::new(),
        })
    }

    /// Whether everything that belongs into the picture is loaded.
    pub(crate) fn is_complete(&self) -> bool {
        self.assets.usage().waiting == 0
    }

    /// Takes in what a frame shows.
    pub(crate) fn update(&mut self, shot: &Shot<'_>) -> Result<(), RenderError> {
        self.enter(shot.after);
        self.place_objects(shot);
        self.take_in_assets()?;
        let Self { area, objects, models, rigs, assets, parts, .. } = self;
        let figures = area.figures_mut().chain(objects.values_mut().map(|object| &mut object.figure));
        figures.for_each(|figure| figure.update(models, rigs, assets, parts));
        Ok(())
    }

    /// Goes to the area of a snapshot, if it is another one.
    fn enter(&mut self, snapshot: &Snapshot) {
        let settings = &snapshot.area;
        if self.area.name() != settings.layout {
            self.area.leave(&mut self.parts);
            self.area = Area::open(settings.layout, &self.assets);
        }
        let surroundings = Some(settings.surroundings).filter(|name| !name.is_empty());
        let surroundings = surroundings.map(|name| self.assets.handle(name.as_str()));
        self.area.hold_surroundings(surroundings, &self.assets);
        self.materials.set_surroundings(surroundings, &self.assets, &self.textures);
    }

    fn place_objects(&mut self, shot: &Shot<'_>) {
        let Self { objects, parts, lights, assets, .. } = self;
        let is_here = |id: &ObjectId, object: &Object| {
            shot.after.instances.iter().any(|instance| instance.object == *id && instance.model == object.model)
        };
        objects.retain(|id, object| {
            let stays = is_here(id, object);
            if !stays {
                object.figure.leave(parts);
                lights.give_back(object.lights, 1);
            }
            stays
        });
        for instance in &shot.after.instances {
            let before = shot.before.instances.iter().find(|before| before.object == instance.object);
            let place = blend(before.unwrap_or(instance), instance, shot.fraction);
            let light = LightsRow::ambient(shot.after.area.ambient);
            let object = objects.entry(instance.object).or_insert_with(|| {
                let lights = lights.take([light].into_iter());
                let figure = Figure::new(assets, instance.model.as_str(), place, lights);
                Object { model: instance.model, figure, position: place.translation, lights }
            });
            object.position = place.translation;
            object.figure.put(place, parts);
            lights.set(object.lights, light);
        }
    }

    /// Brings to the graphics card what was loaded since the last time.
    pub(crate) fn take_in_assets(&mut self) -> Result<(), RenderError> {
        let Self { assets, textures, models, rigs, materials, loader, device, .. } = self;
        for change in assets.changes(&mut self.seen) {
            match change {
                AnyHandle::Texture(texture) => {
                    textures.update(texture, assets, device, loader)?;
                    materials.texture_changed(texture, assets, textures);
                }
                AnyHandle::Model(model) => models.update(model, assets, materials, textures, loader)?,
                AnyHandle::Rig(rig) => rigs.changed(rig),
                AnyHandle::Shape(_) => {}
            }
        }
        Ok(loader.send()?)
    }

    /// The textures that are loaded.
    pub(crate) fn textures(&self) -> &Textures {
        &self.textures
    }

    /// Everything that is drawn, with a name for each that it keeps from frame to frame.
    pub(crate) fn figures(&self) -> impl Iterator<Item = (FigureId, &Figure)> {
        let rooms = self.area.figures().zip(0..).map(|(figure, room)| (FigureId::Room(room), figure));
        rooms.chain(self.objects.iter().map(|(id, object)| (FigureId::Object(*id), &object.figure)))
    }

    /// The rooms of the area.
    pub(crate) fn rooms(&self) -> impl Iterator<Item = &Figure> {
        self.area.figures()
    }

    /// The things in the area, the one farthest from `eye` first.
    pub(crate) fn objects_from_afar(&self, eye: Vec3) -> impl Iterator<Item = &Figure> {
        let mut objects: Vec<&Object> = self.objects.values().collect();
        objects.sort_by(|a, b| b.position.distance_squared(eye).total_cmp(&a.position.distance_squared(eye)));
        objects.into_iter().map(|object| &object.figure)
    }

    /// Sends what changed to the graphics card, and sets the constants of the frame.
    pub(crate) fn send<'f>(&mut self, frame: &mut Frame<'f>, seconds: f32) -> Result<SceneTables<'f>, RenderError> {
        let mut copies = Copies::default();
        let device = &self.device;
        let tables = SceneTables {
            parts: self.parts.send(device, frame, &mut copies)?,
            meshes: self.models.meshes.send(device, frame, &mut copies)?,
            materials: self.materials.table.send(device, frame, &mut copies)?,
            lights: self.lights.send(device, frame, &mut copies)?,
        };
        copies.add_pass(frame);
        frame.constants(&FrameConstants {
            parts: self.parts.view(),
            meshes: self.models.meshes.view(),
            materials: self.materials.table.view(),
            lights: self.lights.view(),
            seconds,
        });
        Ok(tables)
    }
}

impl<'f> SceneTables<'f> {
    /// Lets the shaders of a pass read the scene.
    pub(crate) fn read_in(&self, pass: &mut Pass<'_, 'f>) {
        for table in [self.parts, self.meshes, self.materials, self.lights] {
            pass.read(table);
        }
    }
}

/// Where an object is between two steps.
fn blend(before: &Instance, after: &Instance, fraction: f32) -> Affine3 {
    let (before, after) = (before.place, after.place);
    let position = before.position.lerp(after.position, fraction);
    Affine3::from_rotation_translation(before.turn.slerp(after.turn, fraction), position)
}
