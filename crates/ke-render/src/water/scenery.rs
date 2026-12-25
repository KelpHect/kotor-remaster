use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use ke_assets::Layers;
use ke_formats::area::{Are, Git};
use ke_formats::gff::Gff;
use ke_formats::model::{Keys, MeshKind, Model, NodeKind, Property};
use ke_formats::objects::Source;
use ke_formats::texture::Texture;
use ke_formats::{CodePage, FormatError, Lyt, ProcedureKind, ReadError, ResRef, ResType, TwoDa, Txi, Walkmesh};
use ke_math::{Quat, Vec2, Vec3};

use super::MeshName;

/// The meshes of an area as the water needs them: every triangle in its place, with what its texture says about it.
#[derive(Clone, Debug, Default)]
pub struct Scenery {
    /// The drawn meshes of the rooms, and of the objects that stand in the area for good.
    pub parts: Vec<Part>,
    /// The ground that creatures walk on.
    pub ground: Vec<GroundFace>,
    /// Where particles come from, with their texture.
    pub sources: Vec<(Vec3, ResRef)>,
    /// How much wind the area has: 0 none, 1 weak, 2 strong.
    pub wind: i32,
}

/// A mesh of the area.
#[derive(Clone, Debug)]
pub struct Part {
    /// Its name.
    pub name: MeshName,
    /// Its triangles in the space of the area, counter-clockwise when seen from the front.
    pub triangles: Vec<[Vec3; 3]>,
    /// The places of their corners on the texture. Empty without a texture.
    pub coordinates: Vec<[Vec2; 3]>,
    /// The texture, in small letters.
    pub texture: ResRef,
    /// What the texture is used for.
    pub settings: Txi,
    /// The mean colour of the texture, from 0 to 1 as it is stored.
    pub color: Vec3,
    /// What its bump map is used for, if it has one.
    pub bump: Option<Txi>,
    /// How far the texture moves in a second.
    pub scroll: Vec2,
    /// 1 is solid, 0 invisible.
    pub alpha: f32,
    /// Where it stands in the order of transparent meshes. 0 is among the solid ones.
    pub transparency_hint: u32,
    /// What it is a part of.
    pub place: Place,
}

/// What a mesh is a part of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// A room.
    Room,
    /// The sky, or something else beyond the fog.
    Sky,
    /// An object that stands in the area.
    Object,
}

/// A triangle of a walkmesh.
#[derive(Clone, Copy, Debug)]
pub struct GroundFace {
    /// The corners in the space of the area.
    pub corners: [Vec3; 3],
    /// Its row in `surfacemat.2da`.
    pub surface: u32,
}

/// Why the meshes of an area can't be had.
#[derive(Debug)]
#[non_exhaustive]
pub enum SceneryError {
    /// The area has no layout.
    NoLayout(ResRef),
    /// A file can't be read.
    Read(ReadError),
    /// A file is damaged.
    Format(FormatError),
}

impl Scenery {
    /// Reads the meshes of an area. Models and textures that are missing or damaged are left out, as the engine does it.
    ///
    /// # Errors
    ///
    /// Fails when the layout of the area is missing or damaged.
    pub fn read(layers: &Layers, area: ResRef) -> Result<Self, SceneryError> {
        let layout = layers.find(area.as_str(), ResType::LYT).ok_or(SceneryError::NoLayout(area))?;
        let layout = Lyt::read(&layout.read()?)?;
        let mut reader = Reader { layers, settings: BTreeMap::new(), scenery: Self::default() };
        for room in layout.rooms.iter().chain(&layout.tracks) {
            let Some(model) = reader.model(room.model) else { continue };
            let place = if model.fog { Place::Room } else { Place::Sky };
            reader.add(room.model, &model, (Quat::IDENTITY, room.position), place);
            if let Some(mesh) = reader.file(room.model, ResType::WOK).and_then(|file| Walkmesh::read(&file).ok()) {
                let corner = |index: u32| mesh.vertices[index as usize];
                let faces = mesh.faces.iter();
                let faces = faces.map(|face| GroundFace { corners: face.vertices.map(corner), surface: face.surface });
                reader.scenery.ground.extend(faces);
            }
        }
        if let Some(are) = reader.gff(area, ResType::ARE) {
            reader.scenery.wind = Are::read(&are.root, CodePage::Western).weather.wind;
        }
        reader.add_objects(area);
        Ok(reader.scenery)
    }

    /// The meshes with these names.
    pub fn parts_of(&self, meshes: &[MeshName]) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(|part| meshes.iter().any(|name| name.is(part.name.model, &part.name.node)))
    }

    /// The middle of the surface of these meshes, and how many square metres it has.
    pub fn middle_and_size(&self, meshes: &[MeshName]) -> (Vec3, f32) {
        let triangles = self.parts_of(meshes).flat_map(|part| &part.triangles);
        let (moment, size) = triangles.fold((Vec3::ZERO, 0.0), |(moment, size), [a, b, c]| {
            let own = (*b - *a).cross(*c - *a).length() * 0.5;
            (moment + (*a + *b + *c) / 3.0 * own, size + own)
        });
        (if size > 0.0 { moment / size } else { moment }, size)
    }
}

impl Part {
    /// Whether it stops water: it can't be seen through, and belongs to the area and not to the sky.
    pub(super) fn is_solid(&self) -> bool {
        self.place != Place::Sky && self.transparency_hint == 0 && self.alpha > 0.9
    }

    /// Whether it has no bump map that moves. Every surface with one is water.
    pub(super) fn bump_is_still(&self) -> bool {
        let procedure = self.bump.as_ref().and_then(|bump| bump.procedure.as_ref());
        !procedure.is_some_and(|procedure| {
            matches!(procedure.kind, ProcedureKind::Cycle { .. } | ProcedureKind::Water { .. })
        })
    }
}

struct Reader<'a> {
    layers: &'a Layers,
    /// The settings and the mean colour of every texture that was looked up.
    settings: BTreeMap<ResRef, Option<(Txi, Vec3)>>,
    scenery: Scenery,
}

impl Reader<'_> {
    fn file(&self, name: ResRef, kind: ResType) -> Option<Vec<u8>> {
        self.layers.find(name.as_str(), kind)?.read().ok()
    }

    fn gff(&self, name: ResRef, kind: ResType) -> Option<Gff> {
        Gff::read(&self.file(name, kind)?).ok()
    }

    fn model(&self, name: ResRef) -> Option<Model> {
        Model::read(&self.file(name, ResType::MDL)?, &self.file(name, ResType::MDX)?).ok()
    }

    /// What a texture is used for and its mean colour, or `None` without such a texture.
    fn settings(&mut self, name: ResRef) -> Option<(Txi, Vec3)> {
        if let Some(known) = self.settings.get(&name) {
            return known.clone();
        }
        let found = self.layers.find_texture(name.as_str());
        let picture = found.and_then(|found| Texture::read(found.kind(), &found.read().ok()?).ok());
        let settings = picture.map(|picture| {
            let color = mean_color(&picture);
            let beside = || self.file(name, ResType::TXI).map(|text| Txi::read(&text));
            (picture.settings.or_else(beside).unwrap_or_default(), color)
        });
        self.settings.insert(name, settings.clone());
        settings
    }

    /// Adds the placeables. They stand where the area's file puts them.
    fn add_objects(&mut self, area: ResRef) {
        let table = ResRef::new("placeables").and_then(|name| self.file(name, ResType::TWO_DA));
        let Some(table) = table.and_then(|table| TwoDa::read(&table).ok()) else { return };
        let Some(git) = self.gff(area, ResType::GIT) else { return };
        let models = table.column("modelname");
        for placed in Git::read(&git.root, CodePage::Western).placeables {
            let appearance = match &placed.source {
                Source::Template(name) => {
                    self.gff(*name, ResType::UTP).and_then(|template| template.root.u32("Appearance"))
                }
                Source::Here(object) => Some(object.appearance),
            };
            let name = appearance.and_then(|row| ResRef::new(table.text(row as usize, models)?));
            let Some((name, model)) = name.and_then(|name| Some((name, self.model(name)?))) else { continue };
            let turn = Quat::from_rotation_z(placed.place.bearing);
            self.add(name, &model, (turn, placed.place.position), Place::Object);
        }
    }

    fn add(&mut self, name: ResRef, model: &Model, base: (Quat, Vec3), place: Place) {
        let mut places: Vec<(Quat, Vec3)> = Vec::with_capacity(model.nodes.len());
        for node in &model.nodes {
            let (turn, position) = node.parent.map_or(base, |parent| places[parent]);
            places.push((turn * node.orientation, position + turn * node.position));
        }
        for (node, (turn, position)) in model.nodes.iter().zip(places) {
            if let NodeKind::Emitter(emitter) = &node.kind {
                self.scenery.sources.extend(emitter.texture.map(|texture| (position, texture)));
            }
            let Some(mesh) = node.mesh() else { continue };
            let is_drawn = mesh.render && !matches!(mesh.kind, MeshKind::Walkmesh(_) | MeshKind::LightsaberBlade);
            let Some(texture) = mesh.texture.filter(|_| is_drawn) else { continue };
            let Some((settings, color)) = self.settings(texture) else { continue };
            let bump = settings.bump_map.and_then(|bump| Some(self.settings(bump)?.0));
            let mut alpha = 1.0;
            for track in model.rest_tracks(node) {
                if let (Property::ALPHA, Keys::Scalars(keys)) = (track.property, track.keys) {
                    alpha = keys[0];
                }
            }
            let corners: Vec<Vec3> = mesh.positions.iter().map(|corner| position + turn * *corner).collect();
            let coordinates = mesh.triangles.iter().filter(|_| !mesh.texture_coordinates.is_empty());
            self.scenery.parts.push(Part {
                name: MeshName::new(name, &node.name),
                triangles: mesh
                    .triangles
                    .iter()
                    .map(|corner| corner.map(|index| corners[usize::from(index)]))
                    .collect(),
                coordinates: coordinates
                    .map(|corner| corner.map(|index| mesh.texture_coordinates[usize::from(index)]))
                    .collect(),
                texture,
                settings,
                color,
                bump,
                scroll: mesh.scroll.map_or(Vec2::ZERO, |scroll| scroll.direction),
                alpha,
                transparency_hint: mesh.transparency_hint,
                place,
            });
        }
    }
}

/// The mean colour of the first image, from its smallest level.
fn mean_color(picture: &Texture) -> Vec3 {
    let pixels = picture.decode(0, picture.levels - 1);
    let sum: Vec3 = pixels.iter().map(|[r, g, b, _]| Vec3::new(f32::from(*r), f32::from(*g), f32::from(*b))).sum();
    sum / (255.0 * pixels.len() as f32)
}

impl fmt::Display for SceneryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoLayout(area) => write!(f, "there is no area `{area}`: it has no layout"),
            Self::Read(error) => error.fmt(f),
            Self::Format(error) => error.fmt(f),
        }
    }
}

impl Error for SceneryError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::NoLayout(_) => None,
            Self::Read(error) => error.source(),
            Self::Format(error) => error.source(),
        }
    }
}

impl From<ReadError> for SceneryError {
    fn from(error: ReadError) -> Self {
        Self::Read(error)
    }
}

impl From<FormatError> for SceneryError {
    fn from(error: FormatError) -> Self {
        Self::Format(error)
    }
}
