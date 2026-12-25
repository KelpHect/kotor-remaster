use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use ke_assets::Layers;
use ke_formats::model::{Mesh, MeshKind, Model};
use ke_formats::texture::Texture;
use ke_formats::{Lyt, ResRef, ResType};
use ke_math::{Quat, Vec2, Vec3};
use ke_reflect::Reflect;
use ke_reflect::json::{self, JsonError};

use super::light::to_light;

/// The light over an area, as `content/light/<area>.json` holds it.
///
/// The files of the games know no sun: their light lies in lightmaps, and the colours of sun and sky that an area names are
/// black nearly everywhere. [`AreaLight::find`] reads the light back from the lightmaps.
///
/// Light is counted in what a white matte surface gives back of it. 1 is what a white wall shows in Classic in full light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
#[reflect(default)]
pub struct AreaLight {
    /// The sun or the moon. Nothing where none shines.
    pub sun: Option<Sun>,
    /// The light from all around, without the sun.
    pub sky: Vec3,
}

/// The sun or the moon.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Sun {
    /// Where it stands, counted from the area's X towards its Y.
    #[reflect(unit = "°", range = -360.0..=360.0)]
    pub direction: f32,
    /// How high it stands above the horizon.
    #[reflect(unit = "°", range = 0.0..=90.0)]
    pub height: f32,
    /// Its light on a surface that faces it.
    pub light: Vec3,
}

impl Sun {
    /// The way to it, of length 1.
    pub fn way(&self) -> Vec3 {
        way(self.direction, self.height)
    }
}

fn way(direction: f32, height: f32) -> Vec3 {
    let (sine, cosine) = height.to_radians().sin_cos();
    (Vec2::from_angle(direction.to_radians()) * cosine).extend(sine)
}

impl AreaLight {
    /// Reads the file of an area.
    ///
    /// # Errors
    ///
    /// Fails when the text isn't such a file, and says where.
    pub fn from_text(text: &str) -> Result<Self, JsonError> {
        json::from_document(text)
    }

    /// The file of an area.
    pub fn to_text(&self) -> String {
        json::to_document(self)
    }

    /// Finds the light under which the lightmaps of an area were made.
    ///
    /// A lightmap holds light alone, whatever colour the surface has. So the way to the sun is the one that explains best why
    /// open surfaces of some directions are brighter than others, and what it doesn't explain is the light of the sky.
    pub fn find(layers: &Layers, area: ResRef) -> Self {
        let rooms = Rooms::read(layers, area);
        let samples = rooms.open_samples();
        let directions = Direction::all(&samples);
        let Some(fit) = Fit::best(&directions) else {
            return Self { sun: None, sky: rounded(mean_light(&samples)) };
        };
        let (direction, height) = fit.sun;
        let sun = Sun { direction, height, light: rounded(fit.light) };
        Self { sun: Some(sun), sky: rounded(fit.sky) }
    }
}

/// The light of the area that the player is in.
#[derive(Debug, Default)]
pub(super) struct LightFile {
    pub(super) now: AreaLight,
    /// The area, and where its files came from.
    area: Option<(ResRef, Arc<Layers>)>,
}

impl LightFile {
    /// Takes the light of an area from its content file, or else finds it. Costs nothing while the area and the files are the
    /// same as in the last frame.
    pub(super) fn enter(&mut self, layers: &Arc<Layers>, area: ResRef) {
        if self.area.as_ref().is_some_and(|(known, from)| *known == area && Arc::ptr_eq(from, layers)) {
            return;
        }
        self.area = Some((area, layers.clone()));
        let file = format!("light/{area}.json");
        let written = layers
            .text(&file)
            .and_then(|text| AreaLight::from_text(&text).inspect_err(|error| ke_log::error!("{file}: {error}")).ok());
        self.now = written.unwrap_or_else(|| AreaLight::find(layers, area));
    }
}

fn rounded(light: Vec3) -> Vec3 {
    Vec3::from_array(light.to_array().map(|part| (part * 1000.0).round() / 1000.0))
}

fn brightness(light: Vec3) -> f32 {
    light.dot(Vec3::new(0.2126, 0.7152, 0.0722))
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

/// The triangles of a mesh with their lightmap.
struct Surface {
    corners: Vec<[Vec3; 3]>,
    normals: Vec<[Vec3; 3]>,
    /// The places of the corners on the lightmap.
    places: Vec<[Vec2; 3]>,
    lightmap: Option<Rc<Picture>>,
}

/// The meshes of an area.
struct Rooms {
    surfaces: Vec<Surface>,
    has_sky: bool,
}

impl Rooms {
    fn read(layers: &Layers, area: ResRef) -> Self {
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

    /// The light on surfaces that have nothing above them.
    fn open_samples(&self) -> Vec<Sample> {
        let mut tops: HashMap<[i32; 2], f32> = HashMap::new();
        for corners in self.surfaces.iter().flat_map(|surface| &surface.corners) {
            for (place, _) in points(corners) {
                let top = tops.entry(cell(place)).or_insert(f32::MIN);
                *top = top.max(place.z);
            }
        }
        // Without a sky nothing is open.
        let surfaces = self.surfaces.iter().filter(|_| self.has_sky);
        let mut samples = Vec::new();
        for (surface, lightmap) in surfaces.filter_map(|surface| Some((surface, surface.lightmap.as_ref()?))) {
            for ((corners, normals), places) in surface.corners.iter().zip(&surface.normals).zip(&surface.places) {
                let size = area_of(corners);
                let found = points(corners);
                let weight = size / found.len() as f32;
                for (place, shares) in found {
                    let mix = |of: &[Vec3; 3]| of[0] * shares.x + of[1] * shares.y + of[2] * shares.z;
                    let normal = mix(normals).normalize_or_zero();
                    let before = place + normal * 0.8 + Vec3::Z * 0.3;
                    let is_open = tops.get(&cell(before)).is_none_or(|top| *top <= before.z + 0.4);
                    if is_open && normal != Vec3::ZERO {
                        let on_lightmap = places[0] * shares.x + places[1] * shares.y + places[2] * shares.z;
                        samples.push(Sample { normal, light: lightmap.at(on_lightmap), weight });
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

fn cell(place: Vec3) -> [i32; 2] {
    [place.x.floor() as i32, place.y.floor() as i32]
}

fn area_of([a, b, c]: &[Vec3; 3]) -> f32 {
    (*b - *a).cross(*c - *a).length() * 0.5
}

/// Points spread evenly over a triangle, about two for every square metre, each with its shares of the corners.
fn points(corners: &[Vec3; 3]) -> Vec<(Vec3, Vec3)> {
    let count = ((area_of(corners) * 2.0) as usize).clamp(1, 4000);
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

/// The light on a point of a surface.
struct Sample {
    normal: Vec3,
    light: Vec3,
    /// The square metres that it stands for.
    weight: f32,
}

fn mean_light(samples: &[Sample]) -> Vec3 {
    let up = || samples.iter().filter(|sample| sample.normal.z > 0.7);
    let weight: f32 = up().map(|sample| sample.weight).sum();
    up().map(|sample| sample.light * sample.weight).sum::<Vec3>() / weight.max(1.0)
}

/// The light on surfaces that face the same way and lie in no shadow.
struct Direction {
    normal: Vec3,
    light: Vec3,
    weight: f32,
}

impl Direction {
    /// How many directions are told apart.
    const COUNT: usize = 256;

    fn all(samples: &[Sample]) -> Vec<Self> {
        // Points on a spiral from pole to pole lie evenly on a sphere.
        let normals: Vec<Vec3> = (0..Self::COUNT)
            .map(|index| {
                let z = 1.0 - (2.0 * index as f32 + 1.0) / Self::COUNT as f32;
                (Vec2::from_angle(index as f32 * 2.399_963) * (1.0 - z * z).sqrt()).extend(z)
            })
            .collect();
        let mut sorted: Vec<Vec<&Sample>> = normals.iter().map(|_| Vec::new()).collect();
        for sample in samples {
            let near = |index: &usize| normals[*index].dot(sample.normal);
            let nearest = (0..Self::COUNT).max_by(|a, b| near(a).total_cmp(&near(b))).unwrap_or(0);
            sorted[nearest].push(sample);
        }
        sorted.into_iter().filter_map(|samples| Self::of(samples)).collect()
    }

    /// Shadows make some of the surfaces darker, so the brighter ones say how the light is.
    fn of(mut samples: Vec<&Sample>) -> Option<Self> {
        let weight: f32 = samples.iter().map(|sample| sample.weight).sum();
        if weight < 4.0 {
            return None;
        }
        samples.sort_by(|a, b| brightness(a.light).total_cmp(&brightness(b.light)));
        let (mut passed, mut sum, mut taken) = (0.0, (Vec3::ZERO, Vec3::ZERO), 0.0);
        for sample in samples {
            passed += sample.weight;
            if (0.7 * weight..=0.97 * weight).contains(&passed) || passed >= 0.7 * weight && taken == 0.0 {
                sum = (sum.0 + sample.light * sample.weight, sum.1 + sample.normal * sample.weight);
                taken += sample.weight;
            }
        }
        // Large plains count more, but not for everything.
        Some(Self { normal: sum.1.normalize(), light: sum.0 / taken, weight: weight.sqrt().min(40.0) })
    }
}

/// How the light of the sun and of the sky explain what is seen.
struct Fit {
    /// Direction and height.
    sun: (f32, f32),
    light: Vec3,
    /// On a surface that faces up.
    sky: Vec3,
}

impl Fit {
    /// `None` when no sun explains it.
    fn best(directions: &[Direction]) -> Option<Self> {
        let weight: f32 = directions.iter().map(|direction| direction.weight).sum();
        let mean =
            directions.iter().map(|direction| brightness(direction.light) * direction.weight).sum::<f32>() / weight;
        let all: f32 = directions.iter().map(|d| (brightness(d.light) - mean).powi(2) * d.weight).sum();
        let rest = |sun: (f32, f32)| {
            let towards = way(sun.0, sun.1);
            let parts = explain(directions, towards, brightness);
            let light = |d: &Direction| shares(d.normal, towards).iter().zip(parts).map(|(a, b)| a * b).sum::<f32>();
            directions.iter().map(|d| (brightness(d.light) - light(d)).powi(2) * d.weight).sum::<f32>()
        };
        let nearest = |ways: &mut dyn Iterator<Item = (f32, f32)>| {
            ways.map(|sun| (rest(sun), sun)).min_by(|a, b| a.0.total_cmp(&b.0))
        };
        let (_, coarse) = nearest(
            &mut (0..18).flat_map(|height| (0..72).map(move |step| (step as f32 * 5.0, height as f32 * 5.0 + 2.0))),
        )?;
        let fine = (-5..=5).flat_map(|y| (-5..=5).map(move |x| (coarse.0 + x as f32, coarse.1 + y as f32)));
        let (rest, sun) = nearest(&mut fine.filter(|(_, height)| (1.0..=89.0).contains(height)))?;
        ke_log::debug!("{} directions, a sun at {sun:?} explains {:.2}", directions.len(), 1.0 - rest / all);
        let [red, green, blue] =
            [0, 1, 2].map(|channel| explain(directions, way(sun.0, sun.1), |light| light.to_array()[channel]));
        let part = |of: fn([f32; 3]) -> f32| Vec3::new(of(red), of(green), of(blue));
        let fit = Self { sun, light: part(|[_, _, sun]| sun), sky: part(|[around, above, _]| around + above) };
        (rest < 0.7 * all && brightness(fit.light) > 0.04).then_some(fit)
    }
}

/// How much a surface gets of the light from all around, of the light from above, and of the sun.
fn shares(normal: Vec3, towards: Vec3) -> [f32; 3] {
    [1.0, 0.5 + 0.5 * normal.z, normal.dot(towards).max(0.0)]
}

/// How strong these three lights are when the sun stands in this direction. None is less than nothing.
fn explain(directions: &[Direction], towards: Vec3, light: impl Fn(Vec3) -> f32) -> [f32; 3] {
    let (mut products, mut sums) = ([[0.0; 3]; 3], [0.0; 3]);
    for direction in directions {
        let shares = shares(direction.normal, towards);
        for i in 0..3 {
            for j in 0..3 {
                products[i][j] += direction.weight * shares[i] * shares[j];
            }
            sums[i] += direction.weight * shares[i] * light(direction.light);
        }
    }
    let mut lights = [0.0_f32; 3];
    for round in 0..150 {
        let i = round % 3;
        let others: f32 = (0..3).filter(|j| *j != i).map(|j| products[i][j] * lights[j]).sum();
        lights[i] = ((sums[i] - others) / products[i][i].max(1e-6)).max(0.0);
    }
    lights
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Surfaces of all directions under a sun and a sky.
    fn under(sun: Vec3, light: Vec3, sky: Vec3) -> Vec<Direction> {
        let samples: Vec<Sample> = (0..3000)
            .map(|index| {
                let z = 1.0 - (2.0 * index as f32 + 1.0) / 3000.0;
                let normal = (Vec2::from_angle(index as f32 * 2.399_963) * (1.0 - z * z).sqrt()).extend(z);
                let lit = sky * (0.5 + 0.5 * normal.z) + light * normal.dot(sun).max(0.0);
                // Every third one lies in a shadow.
                let light = if index % 3 == 0 { sky * (0.5 + 0.5 * normal.z) } else { lit };
                Sample { normal, light: light.min(Vec3::ONE), weight: 1.0 }
            })
            .collect();
        Direction::all(&samples)
    }

    #[test]
    fn the_sun_is_found_in_what_it_shone_on() {
        for (direction, height) in [(147.0, 25.0), (-20.0, 60.0), (300.0, 8.0)] {
            let (light, sky) = (Vec3::new(0.8, 0.7, 0.5), Vec3::new(0.05, 0.1, 0.2));
            let fit = Fit::best(&under(way(direction, height), light, sky)).expect("there is a sun");
            let apart = way(fit.sun.0, fit.sun.1).dot(way(direction, height)).min(1.0).acos().to_degrees();
            assert!(apart < 4.0, "{:?} is {apart} degrees from {direction}, {height}", fit.sun);
            assert!((fit.light - light).abs().max_element() < 0.08, "{:?}", fit.light);
            assert!((fit.sky - sky).abs().max_element() < 0.05, "{:?}", fit.sky);
        }
    }

    #[test]
    fn lamps_here_and_there_are_no_sun() {
        let samples: Vec<Sample> = under(Vec3::Z, Vec3::ZERO, Vec3::ZERO)
            .iter()
            .enumerate()
            .map(|(index, direction)| {
                let light = Vec3::splat(0.2 + 0.6 * (index as f32 * 0.754_877).fract());
                Sample { normal: direction.normal, light, weight: 10.0 }
            })
            .collect();
        assert!(Fit::best(&Direction::all(&samples)).is_none());
        assert!(Fit::best(&[]).is_none(), "an area without lightmaps");
    }

    #[test]
    fn files_say_the_same_after_reading_and_writing() {
        let light = AreaLight {
            sun: Some(Sun { direction: 146.0, height: 27.0, light: Vec3::new(1.06, 1.06, 0.95) }),
            sky: Vec3::new(0.0, 0.06, 0.15),
        };
        assert_eq!(AreaLight::from_text(&light.to_text()).expect("it wrote it"), light);
        assert_eq!(AreaLight::from_text(&AreaLight::default().to_text()).expect("it wrote it").sun, None);
    }
}
