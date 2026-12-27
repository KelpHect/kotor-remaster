//! The GPU scene: everything that is drawn, in tables that shaders index. Only what changed is sent.
//!
//! The snapshots of the game say what is there. The scene holds the assets for that, brings them to the graphics card when
//! they are loaded, and gives every mesh of every model a row in the table of parts.

mod area;
mod figure;
mod guests;
mod lamps;
mod loader;
mod materials;
mod models;
mod moved;
mod plays;
mod rigs;
mod shadows;
mod sight;
mod stage;
mod tasks;
mod textures;
mod view;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use ke_anim::{Moment, Speech};
use ke_assets::{AnyHandle, Assets, Layers};
use ke_formats::model::ModelClass;
use ke_formats::{Lip, ResRef, ResType};
use ke_frame::{Camera, Instance, ObjectId, Snapshot};
use ke_gpu::{Device, ViewIndex};
use ke_graph::{BufferId, Frame, Pass, TextureId};
use ke_math::{Affine3, Vec3};

use crate::effects::Wind;
use crate::rows::{Copies, Table};
use crate::surfaces::{SurfaceBook, SurfaceKind};
use crate::{RenderError, Shot};
use area::Area;
use figure::{Dress, Gaze, Shade, Stance};
use guests::Guests;
use lamps::{LampId, LightsRow, ShadowLamp, Shine, Target};
use loader::Loader;
use materials::Materials;
use models::Models;
use moved::{MovedBuffers, MovedVertices};
use rigs::Rigs;
use stage::Stage;

pub(crate) use figure::{Figure, FigureId, MeshKey, PartRow, Piece};
pub(crate) use guests::{Extra, ExtraId, Extras, Hook, Seat, turn_towards};
pub(crate) use lamps::Lamp;
pub(crate) use materials::{Cover, MaterialRow};
pub(crate) use shadows::{CasterRow, Shadows};
pub(crate) use tasks::Tasks;
pub(crate) use textures::Textures;
pub(crate) use view::{View, ViewConstants};

/// Everything that is drawn.
#[derive(Debug)]
pub(crate) struct Scene {
    device: Device,
    /// The changes of the assets up to here were taken in.
    seen: u64,
    loader: Loader,
    stock: Stock,
    area: Area,
    objects: BTreeMap<ObjectId, Object>,
    /// What visual effects bring.
    guests: Guests,
    /// Those who can't be seen, but bend the picture.
    bent: BTreeSet<ObjectId>,
    stages: Vec<Stage>,
    /// Whether the world has been brought up to this frame, and not yet the stages.
    has_world: bool,
    /// The lamps that shine on the rooms.
    shine: Shine,
    /// The lamp whose shadows are seen.
    shadow: ShadowLamp,
    /// Whom the picture is about: where that one stands.
    focus: Vec3,
    /// When the last frame was, in the seconds of [`Shot::seconds`].
    seconds: f32,
}

/// A thing in the area.
#[derive(Debug)]
struct Object {
    figure: Figure,
    line: Option<Line>,
    /// Where it is in the steps of the game before and after the frame.
    places: [Affine3; 2],
}

/// A line that somebody speaks.
#[derive(Debug)]
struct Line {
    speech: ke_frame::Speech,
    /// The shapes of the mouth, if there is a file with them.
    lip: Option<Lip>,
}

/// What figures are made of, and the tables they write themselves into.
#[derive(Debug)]
pub(crate) struct Stock {
    assets: Assets,
    textures: Textures,
    models: Models,
    rigs: Rigs,
    materials: Materials,
    parts: Table<PartRow>,
    lights: Table<LightsRow>,
    moved: MovedVertices,
    /// The lights in the area, as they are in this frame.
    lamps: Vec<Lamp>,
    /// How many figures there have been.
    figures: u32,
    /// The step of the game before this frame.
    step: u64,
}

impl Stock {
    /// The row of the light on all rooms.
    const ROOM_LIGHTS: u32 = 0;

    /// Reads the shapes of the mouth for a line. Lines without them are spoken with a still face.
    fn read_lip(&self, name: ResRef) -> Option<Lip> {
        let content = self.assets.layers().find(name.as_str(), ResType::LIP)?.read();
        let lip = content.map_err(|error| error.to_string());
        lip.and_then(|bytes| Lip::read(&bytes).map_err(|error| error.to_string()))
            .inspect_err(|error| ke_log::error!("{name}.lip: {error}"))
            .ok()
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
    looks: BufferId<'f>,
    moved: Option<MovedBuffers<'f>>,
}

ke_gpu::shader_data! {
    /// `Frame` in `scene.hlsli`.
    pub(crate) struct FrameConstants {
        parts: ViewIndex,
        meshes: ViewIndex,
        materials: ViewIndex,
        lights: ViewIndex,
        seconds: f32,
        looks: ViewIndex,
        moved: ViewIndex,
        moved_before: ViewIndex,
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
        let rooms = lights.take([LightsRow::ambient(Vec3::ZERO)].into_iter());
        debug_assert_eq!(rooms, Stock::ROOM_LIGHTS, "the first row");
        Ok(Self {
            device: device.clone(),
            seen: 0,
            loader: Loader::new(device),
            stock: Stock {
                assets,
                textures: Textures::new(),
                models: Models::new(),
                rigs: Rigs::default(),
                materials: Materials::new(no_sampler),
                parts: Table::new("parts"),
                lights,
                moved: MovedVertices::new(device)?,
                lamps: Vec::new(),
                figures: 0,
                step: 0,
            },
            area: Area::default(),
            objects: BTreeMap::new(),
            guests: Guests::default(),
            bent: BTreeSet::new(),
            stages: Vec::new(),
            has_world: false,
            shine: Shine::default(),
            shadow: ShadowLamp::default(),
            focus: Vec3::ZERO,
            seconds: 0.0,
        })
    }

    /// Whether everything that belongs into the picture is loaded.
    pub(crate) fn is_complete(&self) -> bool {
        self.stock.assets.usage().waiting == 0
    }

    /// Takes in what a frame shows, and what visual effects add to it.
    pub(crate) fn update(&mut self, shot: &Shot<'_>, extras: &Extras) -> Result<(), RenderError> {
        self.stock.step = shot.before.step;
        self.stock.textures.go_on(shot.before.step, &mut self.loader)?;
        let figures = self.stock.figures;
        self.enter(shot.after);
        self.cast(shot.after);
        self.guests.cast(extras, shot.after, &mut self.stock);
        self.bent.clone_from(&extras.bent);
        self.refresh(figures)?;
        let Stock { materials, assets, textures, step, .. } = &mut self.stock;
        materials.animate(*step, assets, textures);
        self.stock.moved.begin(&self.device)?;
        self.has_world = true;
        self.pose(shot, extras);
        self.light(shot);
        Ok(())
    }

    /// Takes in the stages that the interface shows in this frame. The world, if there is one, comes before.
    pub(crate) fn update_stages(&mut self, stages: &[&ke_frame::Stage]) -> Result<(), RenderError> {
        let has_world = std::mem::take(&mut self.has_world);
        let figures = self.stock.figures;
        self.stages.drain(stages.len().min(self.stages.len())..).for_each(|stage| stage.leave(&mut self.stock));
        self.stages.resize_with(stages.len(), Stage::default);
        for (shown, stage) in self.stages.iter_mut().zip(stages) {
            shown.cast(stage, &mut self.stock);
        }
        self.refresh(figures)?;
        if has_world {
            self.stock.moved.go_on(&self.device)?;
        } else {
            self.stock.moved.begin(&self.device)?;
        }
        for (shown, stage) in self.stages.iter_mut().zip(stages) {
            shown.pose(stage, &mut self.stock);
        }
        Ok(())
    }

    /// Takes in what was loaded, and gives new figures their bodies. There were `figures` before the new ones.
    fn refresh(&mut self, figures: u32) -> Result<(), RenderError> {
        if self.take_in_assets()? || self.stock.figures != figures {
            self.area.update(&mut self.stock);
            self.objects.values_mut().for_each(|object| object.figure.update(&mut self.stock));
            self.guests.update(&mut self.stock);
            self.stages.iter_mut().for_each(|stage| stage.update(&mut self.stock));
        }
        Ok(())
    }

    /// Goes to the area of a snapshot, if it is another one.
    fn enter(&mut self, snapshot: &Snapshot) {
        let Self { area, stock, .. } = self;
        let settings = &snapshot.area;
        if area.name() != settings.layout {
            area.leave(stock);
            *area = Area::open(settings.layout, stock);
        }
        let surroundings = Some(settings.surroundings).filter(|name| !name.is_empty());
        let surroundings = surroundings.map(|name| stock.assets.handle(name.as_str()));
        area.hold_surroundings(surroundings, stock);
        area.go_to(snapshot.room, stock);
        stock.materials.set_surroundings(surroundings, &stock.assets, &stock.textures);
    }

    /// Makes figures for new objects, and lets those go that aren't there any more.
    fn cast(&mut self, snapshot: &Snapshot) {
        let Self { objects, stock, .. } = self;
        let dress = |instance: &Instance| Dress {
            model: instance.model,
            texture: instance.texture,
            environment: instance.environment,
            clips_of: instance.clips_of,
            is_shell: false,
        };
        let wanted: BTreeMap<ObjectId, Dress> =
            snapshot.instances.iter().map(|instance| (instance.object, dress(instance))).collect();
        objects.retain(|id, object| {
            let stays = wanted.get(id) == Some(object.figure.dress());
            if !stays {
                object.figure.leave(stock);
            }
            stays
        });
        for instance in &snapshot.instances {
            let object = objects.entry(instance.object).or_insert_with(|| Object {
                figure: Figure::new(dress(instance), stock),
                line: None,
                places: [Affine3::IDENTITY; 2],
            });
            object.figure.wear(&instance.attachments, stock);
            if object.line.as_ref().map(|line| line.speech) != instance.speech {
                object.line = instance.speech.map(|speech| Line { speech, lip: stock.read_lip(speech.lip) });
            }
        }
    }

    /// Brings everything to the moment of the frame.
    fn pose(&mut self, shot: &Shot<'_>, extras: &Extras) {
        let Self { area, objects, guests, stock, .. } = self;
        let fraction = if shot.before.step == shot.after.step { 0.0 } else { shot.fraction };
        let moment = Moment { step: shot.before.step, fraction };
        stock.lamps.clear();
        area.pose(moment, &shot.after.rooms, stock);
        let before: BTreeMap<ObjectId, &Instance> =
            shot.before.instances.iter().map(|instance| (instance.object, instance)).collect();
        let gaze = |instance: &Instance| {
            let look = instance.look?;
            let other = &objects.get(&look.at)?.figure;
            let target = other.node_place("camerahook").unwrap_or(other.place()).translation;
            Some((instance.object, Gaze { target, arcs: [look.sideways, look.upwards] }))
        };
        let gazes: BTreeMap<ObjectId, Gaze> = shot.after.instances.iter().filter_map(gaze).collect();
        for instance in &shot.after.instances {
            let Some(object) = objects.get_mut(&instance.object) else { continue };
            let before = before.get(&instance.object).copied().unwrap_or(instance);
            let shade = Shade {
                opacity: before.opacity + (instance.opacity - before.opacity) * shot.fraction,
                tint: before.tint.lerp(instance.tint, shot.fraction),
                glow: before.glow.lerp(instance.glow, shot.fraction),
            };
            object.places = [blend(before, instance, 0.0), blend(before, instance, 1.0)];
            let place = blend(before, instance, shot.fraction);
            let speech = object
                .line
                .as_ref()
                .and_then(|line| Some(Speech { lip: line.lip.as_ref()?, since: line.speech.since }));
            let gaze = gazes.get(&instance.object).copied();
            // The later list also has the clips of the earlier one, as long as something of them can be seen.
            let motions = &instance.motions;
            let ahead = object.places[1];
            let stance = Stance { ahead, shade, motions, speech, gaze, ..Stance::at(place, moment) };
            object.figure.pose(&stance, stock);
            guests.pose_shell(instance.object, &stance, stock);
        }
        guests.pose(extras, objects, moment, stock);
    }

    /// Chooses the lamps for everything.
    fn light(&mut self, shot: &Shot<'_>) {
        let Self { area, objects, guests, stock, shine, shadow, focus, .. } = self;
        let seconds = (shot.seconds - self.seconds).max(0.0);
        self.seconds = shot.seconds;
        let settings = &shot.after.area;
        let mut lamps = std::mem::take(&mut stock.lamps);
        lamps.extend(sun(settings));
        lamps.extend(shot.after.lights.iter().enumerate().map(|(index, light)| loose_lamp(index as u32, light)));
        *focus = shot.before.focus.lerp(shot.after.focus, shot.fraction);
        shadow.follow(*focus, &lamps, seconds);
        let room_lights = shine.on_rooms(*focus, &lamps, seconds);
        stock.lights.set(Stock::ROOM_LIGHTS, room_lights);
        let things = objects.values_mut().map(|object| &mut object.figure).chain(guests.all_figures());
        area.rooms_mut().chain(things).for_each(|figure| {
            figure.light(&lamps, settings.ambient, seconds, stock);
        });
        stock.lamps = lamps;
    }

    /// Brings to the graphics card what was loaded since the last time, and says whether there was anything.
    pub(crate) fn take_in_assets(&mut self) -> Result<bool, RenderError> {
        let Self { stock, loader, device, .. } = self;
        let Stock { assets, textures, models, rigs, materials, .. } = stock;
        let changes = assets.changes(&mut self.seen);
        for change in &changes {
            match *change {
                AnyHandle::Texture(texture) => {
                    textures.update(texture, assets, device, loader)?;
                    materials.texture_changed(texture, assets, textures);
                }
                AnyHandle::Model(model) => models.update(model, assets, materials, textures, loader)?,
                AnyHandle::Rig(rig) => rigs.changed(rig),
                AnyHandle::Shape(_) => {}
            }
        }
        loader.send()?;
        Ok(!changes.is_empty())
    }

    /// The textures that are loaded.
    pub(crate) fn textures(&self) -> &Textures {
        &self.stock.textures
    }

    /// Everything in the area, what hangs on other things, too.
    pub(crate) fn figures(&self) -> Vec<&Figure> {
        let mut figures = Vec::new();
        let mut add = |figure| figures.push(figure);
        let objects = self.objects.values().map(|object| &object.figure);
        let all = self.area.rooms().chain(objects).chain(self.guests.figures());
        all.for_each(|figure| figure.each_placed(&mut add));
        figures
    }

    /// The same, and where each of them is in a whole step of the game: the one before
    /// or after the frame.
    pub(crate) fn figures_in(&self, step: u64) -> Vec<(&Figure, Affine3)> {
        let mut figures = Vec::new();
        let mut add = |figure, place| figures.push((figure, place));
        self.area.rooms().for_each(|room| room.each_in(step, room.place(), &mut add));
        for object in self.objects.values() {
            object.figure.each_in(step, object.places[usize::from(step > self.stock.step)], &mut add);
        }
        self.guests.each_in(step, step > self.stock.step, &mut add);
        figures
    }

    /// Where the beams of models end that visual effects have aimed at somebody, in the same step.
    pub(crate) fn aims_in(&self, step: u64) -> BTreeMap<FigureId, Affine3> {
        self.guests.aims(step > self.stock.step).collect()
    }

    /// Everything that stands in the area by itself, the rooms first, and whether it is a room.
    pub(crate) fn models(&self) -> impl Iterator<Item = (&Figure, bool)> {
        let objects = self.objects.values().map(|object| (&object.figure, false));
        self.area.rooms().map(|room| (room, true)).chain(objects)
    }

    /// The solid parts of the rooms, in the order in which they are drawn.
    pub(crate) fn solid_pieces(&self) -> &[Piece] {
        self.area.solid_pieces()
    }

    /// Everything else, in the order in which the original draws it.
    pub(crate) fn moving_pieces(&self, eye: Vec3) -> impl Iterator<Item = Piece> {
        let shells = self.guests.shells().filter(|shell| self.is_visible(shell));
        let mut figures: Vec<&Figure> = self.area.rooms().chain(self.visible_figures()).collect();
        shells.for_each(|shell| shell.each(&mut |figure| figures.push(figure)));
        let pieces = in_order(figures, eye).into_iter().flat_map(|figure| figure.moving_pieces(&self.stock));
        pieces.collect::<Vec<_>>().into_iter()
    }

    /// The parts of those who bend the picture behind them.
    pub(crate) fn bent_pieces(&self) -> Vec<Piece> {
        let mut figures = Vec::new();
        for object in self.bent.iter().filter_map(|id| self.objects.get(id)) {
            object.figure.each(&mut |figure| figures.push(figure));
        }
        let visible = figures.into_iter().filter(|figure| self.is_visible(figure));
        visible.flat_map(|figure| figure.moving_pieces(&self.stock)).collect()
    }

    /// Everything that isn't a room, isn't in a hidden one, and doesn't hide.
    fn visible_figures(&self) -> Vec<&Figure> {
        let mut figures = Vec::new();
        let mut add = |figure| {
            if self.is_visible(figure) {
                figures.push(figure);
            }
        };
        self.area.rooms().for_each(|room| room.each_child(&mut add));
        let shown = self.objects.iter().filter(|(id, _)| !self.bent.contains(id));
        shown.for_each(|(_, object)| object.figure.each(&mut add));
        self.guests.figures().for_each(|guest| guest.each(&mut add));
        figures
    }

    /// A stage that the interface shows in this frame.
    pub(crate) fn stage_at(&self, place: usize) -> Option<&Stage> {
        self.stages.get(place)
    }

    /// The camera of a stage and what it sees, in the order in which it is drawn. Nothing until its camera is loaded.
    pub(crate) fn stage(&self, place: usize) -> Option<(Camera, Vec<Piece>)> {
        let stage = self.stages.get(place)?;
        Some((stage.camera()?, stage.pieces(&self.stock)))
    }

    /// Whether a room isn't hidden.
    pub(crate) fn shows_room(&self, room: FigureId) -> bool {
        self.area.shows_room(room).unwrap_or(false)
    }

    /// Whether a room isn't hidden, or that of any other figure.
    pub(crate) fn shows(&self, figure: &Figure) -> bool {
        self.area.shows_room(figure.id()).unwrap_or_else(|| self.is_visible(figure))
    }

    /// Whether the room of a figure isn't hidden (K1 0x0046e5c0).
    fn is_visible(&self, figure: &Figure) -> bool {
        match figure.class() {
            ModelClass::Flyer => true,
            ModelClass::Character => self.area.shows(figure.place().translation),
            _ => self.area.shows(figure.middle()),
        }
    }

    /// The solid parts of all rooms, also of hidden ones.
    pub(crate) fn pieces_of_all_rooms(&self) -> impl Iterator<Item = Piece> + '_ {
        self.area.rooms().flat_map(|room| room.solid_pieces().map(|(_, piece)| piece))
    }

    /// Where content comes from now.
    pub(crate) fn layers(&self) -> Arc<Layers> {
        self.stock.assets.layers()
    }

    /// Every light in the area, as it is in this frame.
    pub(crate) fn lamps(&self) -> &[Lamp] {
        &self.stock.lamps
    }

    /// What a piece is made of.
    pub(crate) fn kind_of(&self, piece: &Piece) -> SurfaceKind {
        self.stock.textures.looks.get(self.material(piece.material).look()).kind()
    }

    /// Takes what surfaces are made of from another book.
    pub(crate) fn set_surfaces(&mut self, book: SurfaceBook) {
        let Stock { textures, assets, .. } = &mut self.stock;
        textures.set_book(book, assets);
    }

    pub(crate) fn part(&self, row: u32) -> &PartRow {
        self.stock.parts.get(row)
    }

    pub(crate) fn material(&self, row: u32) -> &MaterialRow {
        self.stock.materials.table.get(row)
    }

    /// Sends what changed to the graphics card, and sets the constants of the frame. Cloth swings in the `wind`.
    pub(crate) fn send<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        seconds: f32,
        wind: Option<&Wind>,
    ) -> Result<SceneTables<'f>, RenderError> {
        let mut copies = Copies::default();
        let device = &self.device;
        let Stock { parts, models, materials, lights, textures, moved, .. } = &mut self.stock;
        let mut tables = SceneTables {
            parts: parts.send(device, frame, &mut copies)?,
            meshes: models.meshes.send(device, frame, &mut copies)?,
            materials: materials.table.send(device, frame, &mut copies)?,
            lights: lights.send(device, frame, &mut copies)?,
            looks: textures.looks.send(device, frame, &mut copies)?,
            moved: None,
        };
        copies.add_pass(frame);
        let [moved_now, moved_before] = moved.views();
        frame.constants(&FrameConstants {
            parts: parts.view(),
            meshes: models.meshes.view(),
            materials: materials.table.view(),
            lights: lights.view(),
            seconds,
            looks: textures.looks.view(),
            moved: moved_now,
            moved_before,
        });
        tables.moved = moved.add_pass(frame, tables.meshes, wind)?;
        Ok(tables)
    }
}

impl<'f> SceneTables<'f> {
    /// Lets the shaders of a pass read the scene.
    pub(crate) fn read_in(&self, pass: &mut Pass<'_, 'f>) {
        for table in [self.parts, self.meshes, self.materials, self.lights, self.looks] {
            pass.read(table);
        }
        if let Some(moved) = self.moved {
            pass.read(moved.now);
            pass.read(moved.before);
        }
    }
}

/// Puts figures into the order in which the original draws them, seen from `eye` (K1 0x00450270).
fn in_order(figures: Vec<&Figure>, eye: Vec3) -> Vec<&Figure> {
    let is = |figure: &Figure, class| figure.class() == class;
    let compare = |(a, a_distance): &(&Figure, f32), (b, b_distance): &(&Figure, f32)| {
        b.opacity()
            .total_cmp(&a.opacity())
            .then(is(a, ModelClass::Effect).cmp(&is(b, ModelClass::Effect)))
            .then(is(b, ModelClass::Character).cmp(&is(a, ModelClass::Character)))
            .then(is(a, ModelClass::Lightsaber).cmp(&is(b, ModelClass::Lightsaber)))
            .then(is(a, ModelClass::Door).cmp(&is(b, ModelClass::Door)))
            .then(b_distance.total_cmp(a_distance))
    };
    let mut figures: Vec<(&Figure, f32)> =
        figures.into_iter().map(|figure| (figure, figure.middle().distance_squared(eye))).collect();
    figures.sort_by(compare);
    figures.into_iter().map(|(figure, _)| figure).collect()
}

/// The sun or the moon: two lamps far away, one that shines on all sides and one that doesn't (K1 0x00607610).
fn sun(settings: &ke_frame::AreaSettings) -> [Lamp; 2] {
    let lamp = |number, color, is_ambient| Lamp {
        id: LampId(0, number),
        position: Vec3::new(4000.0, 4500.0, 7000.0),
        color,
        strength: 1.0,
        radius: Lamp::FAR,
        priority: 1,
        target: Target::Everything,
        is_ambient,
        fades: false,
        is_baked: false,
        // The files of areas can ask for them, but none of KOTOR 1 does.
        shadow: None,
    };
    [lamp(0, settings.sun_ambient, true), lamp(1, settings.sun, false)]
}

/// A light that doesn't belong to a model.
fn loose_lamp(index: u32, light: &ke_frame::Light) -> Lamp {
    Lamp {
        // The sun has the first two numbers.
        id: LampId(0, index + 2),
        position: light.position,
        color: light.color,
        strength: 1.0,
        radius: light.radius,
        priority: 5,
        target: Target::Objects,
        is_ambient: false,
        fades: false,
        is_baked: false,
        shadow: None,
    }
}

/// Where an object is between two steps.
fn blend(before: &Instance, after: &Instance, fraction: f32) -> Affine3 {
    let position = before.place.position.lerp(after.place.position, fraction);
    let turn = before.place.turn.slerp(after.place.turn, fraction);
    let scale = before.scale + (after.scale - before.scale) * fraction;
    Affine3::from_scale_rotation_translation(Vec3::splat(scale), turn, position)
}
