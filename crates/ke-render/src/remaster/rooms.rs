use std::collections::HashMap;
use std::rc::Rc;

use ke_assets::Layers;
use ke_formats::model::{Mesh, MeshKind, Model};
use ke_formats::texture::Texture;
use ke_formats::{Lyt, ResRef, ResType};
use ke_math::{Quat, Vec2, Vec3};

use super::light::to_light;

/// The surfaces of an area's rooms, with the light that their lightmaps say falls on them.
pub(super) struct Rooms {
    surfaces: Vec<Surface>,
    /// Whether the area lies under a sky.
    pub(super) has_sky: bool,
}

/// The triangles of a mesh with their lightmap.
struct Surface {
    corners: Vec<[Vec3; 3]>,
    normals: Vec<[Vec3; 3]>,
    /// The places of the corners on the lightmap.
    places: Vec<[Vec2; 3]>,
    lightmap: Option<Rc<Picture>>,
}

/// The light on a point of a surface.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sample {
    pub(super) place: Vec3,
    pub(super) normal: Vec3,
    pub(super) light: Vec3,
    /// The square metres that it stands for.
    pub(super) weight: f32,
}

/// A picture with all its pixels.
struct Picture {
    size: [u32; 2],
    pixels: Vec<[u8; 4]>,
}

impl Picture {
    /// The light at a place.
    fn at(&self, place: Vec2) -> Vec3 {
        let pixel = |share: f32, size: u32| ((share.rem_euclid(1.0) * size as f32) as u32).min(size - 1);
        let index = pixel(place.y, self.size[1]) * self.size[0] + pixel(place.x, self.size[0]);
        let [red, green, blue, _] = self.pixels[index as usize].map(|part| f32::from(part) / 255.0);
        to_light(Vec3::new(red, green, blue))
    }
}

impl Rooms {
    /// Reads the files of all rooms. Those that are missing or broken are left out.
    pub(super) fn read(layers: &Layers, area: ResRef) -> Self {
        let mut lightmaps = HashMap::new();
        let mut rooms = Self { surfaces: Vec::new(), has_sky: false };
        let file = |name: ResRef, kind| layers.find(name.as_str(), kind)?.read().ok();
        let layout = file(area, ResType::LYT).and_then(|file| Lyt::read(&file).ok()).unwrap_or_default();
        for room in &layout.rooms {
            let files = file(room.model, ResType::MDL).zip(file(room.model, ResType::MDX));
            let Some(model) = files.and_then(|(mdl, mdx)| Model::read(&mdl, &mdx).ok()) else { continue };
            // Fog covers everything but the sky.
            if !model.fog {
                rooms.has_sky = true;
                continue;
            }
            let mut places: Vec<(Quat, Vec3)> = Vec::with_capacity(model.nodes.len());
            for node in &model.nodes {
                let (turn, position) = node.parent.map_or((Quat::IDENTITY, room.position), |parent| places[parent]);
                places.push((turn * node.orientation, position + turn * node.position));
            }
            for (node, (turn, position)) in model.nodes.iter().zip(places) {
                let Some(mesh) = node.mesh().filter(|mesh| mesh.render && !matches!(mesh.kind, MeshKind::Walkmesh(_)))
                else {
                    continue;
                };
                let lightmap = mesh.lightmap.filter(|_| !mesh.lightmap_coordinates.is_empty());
                let lightmap = lightmap.and_then(|name| {
                    lightmaps.entry(name).or_insert_with(|| read_picture(layers, name).map(Rc::new)).clone()
                });
                rooms.surfaces.push(Surface::new(mesh, (turn, position), lightmap));
            }
        }
        rooms
    }

    /// The lowest and the highest corner of what has a lightmap.
    pub(super) fn bounds(&self) -> Option<[Vec3; 2]> {
        let lit = self.surfaces.iter().filter(|surface| surface.lightmap.is_some());
        let corners = lit.flat_map(|surface| surface.corners.iter().flatten().copied());
        corners.map(|corner| [corner; 2]).reduce(|a, b| [a[0].min(b[0]), a[1].max(b[1])])
    }

    /// Points all over the surfaces, `dense` on every square metre.
    pub(super) fn points(&self, dense: f32) -> impl Iterator<Item = Vec3> {
        let triangles = self.surfaces.iter().flat_map(|surface| &surface.corners);
        triangles.flat_map(move |corners| spread(corners, dense)).map(|(place, _)| place)
    }

    /// The light on points all over the surfaces that have a lightmap, `dense` on every square metre.
    pub(super) fn samples(&self, dense: f32) -> Vec<Sample> {
        let mut samples = Vec::new();
        for surface in &self.surfaces {
            let Some(lightmap) = &surface.lightmap else { continue };
            for ((corners, normals), places) in surface.corners.iter().zip(&surface.normals).zip(&surface.places) {
                let found = spread(corners, dense);
                let weight = area_of(corners) / found.len() as f32;
                for (place, shares) in found {
                    let mix = |of: &[Vec3; 3]| of[0] * shares.x + of[1] * shares.y + of[2] * shares.z;
                    let normal = mix(normals).normalize_or_zero();
                    if normal != Vec3::ZERO {
                        let on_lightmap = places[0] * shares.x + places[1] * shares.y + places[2] * shares.z;
                        samples.push(Sample { place, normal, light: lightmap.at(on_lightmap), weight });
                    }
                }
            }
        }
        samples
    }
}

impl Surface {
    fn new(mesh: &Mesh, (turn, position): (Quat, Vec3), lightmap: Option<Rc<Picture>>) -> Self {
        let corner = |index: u16| position + turn * mesh.positions[usize::from(index)];
        let normal = |index: u16| turn * mesh.normals.get(usize::from(index)).copied().unwrap_or_default();
        let place = |index: u16| mesh.lightmap_coordinates.get(usize::from(index)).copied().unwrap_or_default();
        Self {
            corners: mesh.triangles.iter().map(|triangle| triangle.map(corner)).collect(),
            normals: mesh.triangles.iter().map(|triangle| triangle.map(normal)).collect(),
            places: mesh.triangles.iter().map(|triangle| triangle.map(place)).collect(),
            lightmap,
        }
    }
}

fn read_picture(layers: &Layers, name: ResRef) -> Option<Picture> {
    let found = layers.find_texture(name.as_str())?;
    let texture = Texture::read(found.kind(), &found.read().ok()?).ok()?;
    Some(Picture { size: [texture.width, texture.height], pixels: texture.decode(0, 0) })
}

fn area_of([a, b, c]: &[Vec3; 3]) -> f32 {
    (*b - *a).cross(*c - *a).length() * 0.5
}

/// Points spread evenly over a triangle, at least one, each with its shares of the corners.
fn spread(corners: &[Vec3; 3], dense: f32) -> Vec<(Vec3, Vec3)> {
    let count = ((area_of(corners) * dense) as usize).clamp(1, 4000);
    (0..count)
        .map(|index| {
            let along = |step: f32| (0.5 + index as f32 * step).fract();
            let (mut b, mut c) = (along(0.754_877_7), along(0.569_840_3));
            if b + c > 1.0 {
                (b, c) = (1.0 - b, 1.0 - c);
            }
            let shares = Vec3::new(1.0 - b - c, b, c);
            (corners[0] * shares.x + corners[1] * shares.y + corners[2] * shares.z, shares)
        })
        .collect()
}
