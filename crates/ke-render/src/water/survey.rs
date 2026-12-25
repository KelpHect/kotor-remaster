use ke_formats::{Blending, ProcedureKind};
use ke_math::{Vec2, Vec3};

use super::ground::DEEPEST;
use super::scenery::{Part, Place, Scenery};
use super::{AreaWater, Below, Body, Fall, Kind, MeshName, Shore, Swell, Wind};

/// Finds the water of an area in the files of the game.
///
/// What counts as water:
///
/// - A surface whose bump map moves. In both games every texture with such a bump map is water, or acid, and nothing else.
/// - A texture that is named after water, for the few surfaces without a bump map.
/// - A sheet that stands and whose texture runs down it, when it is shiny or named after water: a waterfall.
/// - A thin shiny film over ground that sounds like water under the feet: a puddle.
/// - An area from whose ground bubbles rise lies under water.
///
/// Around a sea the original paints things that the remaster has to leave out: a sea floor, surf, and shadows on the sea.
/// They are flat sheets at the height of the sea.
pub fn survey(scenery: &Scenery) -> AreaWater {
    let mut roles: Vec<(&Part, Role)> = scenery.parts.iter().filter_map(|part| Some((part, role(part)?))).collect();
    let films = films(scenery, &roles);
    roles.extend(films);

    let mut water = AreaWater { below: below(scenery), ..AreaWater::default() };
    let mut groups = groups(&roles, Role::Surface, |a, b| {
        let both_seas = a.area() > SEA && b.area() > SEA;
        let near = if both_seas { 1.0 } else { LEVEL };
        a.is_near(b, 0.5) && (a.max.z - b.max.z).abs() < near && a.min.z + LEVEL > a.max.z && b.min.z + LEVEL > b.max.z
    });
    groups.sort_by(|a, b| b.flat.total_cmp(&a.flat));
    for group in &groups {
        water.bodies.push(body(scenery, group));
    }
    let films = groups_of_all(&roles, Role::Film);
    water.bodies.extend(films.iter().map(|group| body(scenery, group)).map(|body| Body { kind: Kind::Puddle, ..body }));

    let falls = self::groups(&roles, Role::Fall, |a, b| a.is_near(b, 2.0));
    water.falls.extend(falls.iter().filter(|group| group.steep > 0.3).map(fall));

    if let Some(sea) = water.bodies.iter_mut().find(|body| body.kind == Kind::Sea) {
        let level = sea.level;
        for part in scenery.parts.iter().filter(|part| is_painted_sea(part, level, &groups[0], scenery)) {
            // What is painted is what one sees, so the sea stands as high.
            if Shape::of(part).flat > SEA {
                sea.level = sea.level.max(rounded(part.triangles[0][0].z));
            }
            water.painted.push(part.name.clone());
        }
        water.swell = Some(Swell { height: 0.4, length: 60.0, direction: 0.0 });
    }
    water.painted.extend(scenery.parts.iter().filter(|part| is_painted_light(part)).map(|part| part.name.clone()));
    water.wind = Wind { speed: [3.0, 5.0, 9.0][scenery.wind.clamp(0, 2) as usize], ..Wind::default() };
    let mut names: Vec<&mut String> = water.bodies.iter_mut().map(|body| &mut body.name).collect();
    names.extend(water.falls.iter_mut().map(|fall| &mut fall.name));
    number(names);
    water
}

/// A flat sheet with more square metres than this is a sea. The largest room of both games has fewer.
const SEA: f32 = 100_000.0;

/// Surfaces whose heights differ by less are one body.
const LEVEL: f32 = 0.1;

/// What a mesh has to do with water.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Surface,
    Film,
    Fall,
}

fn role(part: &Part) -> Option<Role> {
    let shape = Shape::of(part);
    let moves = part.scroll != Vec2::ZERO;
    let stands = shape.steep > shape.flat;
    let is_named = part.place == Place::Room && is_named_after_water(part.texture.as_str());
    let is_shiny = part.settings.bumpy_shiny.is_some() || part.settings.environment.is_some();
    // Every texture of both games whose bump map moves shows a liquid.
    match (!part.bump_is_still(), stands) {
        (_, true) if moves && (is_named || is_shiny && part.settings.bump_map.is_some()) => Some(Role::Fall),
        // Water that stands and doesn't run is in a vessel of glass.
        (_, true) => None,
        (true, false) => Some(Role::Surface),
        (false, false) if is_named && moves => Some(Role::Fall),
        (false, false) if is_named && shape.max.z - shape.min.z < LEVEL => {
            Some(if part.alpha < 0.5 { Role::Film } else { Role::Surface })
        }
        (false, false) => None,
    }
}

fn is_named_after_water(texture: &str) -> bool {
    ["water", "watr", "wtr", "ocean", "puddle"].iter().any(|word| texture.contains(word))
}

/// Thin shiny sheets over ground that is water to the feet.
fn films<'a>(scenery: &'a Scenery, known: &[(&'a Part, Role)]) -> Vec<(&'a Part, Role)> {
    /// The rows `Water`, `Puddles` and `Swamp` of `surfacemat.2da`, on which one can walk.
    const WET: [u32; 3] = [6, 11, 12];
    let wet: Vec<Shape> = scenery
        .ground
        .iter()
        .filter(|face| WET.contains(&face.surface))
        .map(|face| Shape::around(&[face.corners]))
        .collect();
    let is_film = |part: &&Part| {
        let shape = Shape::of(part);
        let is_sheer = part.alpha < 0.5 && part.settings.environment.is_some();
        let is_known = known.iter().any(|(other, _)| other.name == part.name);
        let lies_there = |ground: &Shape| shape.is_near(ground, LEVEL) && (shape.max.z - ground.max.z).abs() < LEVEL;
        part.place == Place::Room && is_sheer && shape.steep == 0.0 && !is_known && wet.iter().any(lies_there)
    };
    let mut films: Vec<&Part> = scenery.parts.iter().filter(is_film).collect();
    // The same film also lies where nobody can walk.
    let textures: Vec<_> = films.iter().map(|part| part.texture).collect();
    let more = scenery.parts.iter().filter(|part| textures.contains(&part.texture) && part.alpha < 0.5);
    films.extend(more.filter(|part| !is_film(part)));
    films.into_iter().map(|part| (part, Role::Film)).collect()
}

fn below(scenery: &Scenery) -> Option<Below> {
    let bubbles = scenery.sources.iter().filter(|(_, texture)| texture.as_str().contains("bubble")).count();
    let ground = scenery.ground.iter().flat_map(|face| face.corners).map(|corner| corner.z).fold(f32::MAX, f32::min);
    (bubbles >= 10).then(|| Below {
        level: ground.round() + 60.0,
        liquid: "sea".to_owned(),
        drift: Vec3::new(0.1, 0.0, 0.0),
    })
}

/// A flat sheet that the original shows in place of the sea, or on it.
fn is_painted_sea(part: &Part, level: f32, sea: &Group<'_>, scenery: &Scenery) -> bool {
    let shape = Shape::of(part);
    let is_near = |shape: &Shape| (-0.1..2.0).contains(&(shape.max.z - level));
    if sea.parts.iter().any(|known| known.name == part.name) || shape.steep > 0.0 || !is_near(&shape) {
        return false;
    }
    let is_surf = scenery.sources.iter().any(|(_, texture)| *texture == part.texture);
    let is_floor = |other: &Part| {
        let floor = Shape::of(other);
        floor.flat > SEA && is_near(&floor) && other.texture == part.texture
    };
    let lies_on_floor = |other: &Part| {
        let floor = Shape::of(other);
        floor.flat > SEA && (floor.max.z - shape.max.z).abs() < 0.01 && shape.flat > 1000.0
    };
    is_surf || scenery.parts.iter().any(|other| is_floor(other) || lies_on_floor(other))
}

/// Light from the water that the original paints on walls.
fn is_painted_light(part: &Part) -> bool {
    let procedure = part.settings.procedure.as_ref();
    let is_plasma = procedure.is_some_and(|procedure| matches!(procedure.kind, ProcedureKind::Arturo { .. }));
    is_plasma && part.settings.decal && part.settings.blending == Blending::Additive
}

/// Size and place of some triangles.
#[derive(Clone, Copy, Debug)]
struct Shape {
    min: Vec3,
    max: Vec3,
    /// The square metres of the triangles that are less steep than 45 degrees.
    flat: f32,
    /// The square metres of the others.
    steep: f32,
}

impl Shape {
    fn of(part: &Part) -> Self {
        Self::around(&part.triangles)
    }

    fn around(triangles: &[[Vec3; 3]]) -> Self {
        let mut shape = Self { min: Vec3::splat(f32::MAX), max: Vec3::splat(f32::MIN), flat: 0.0, steep: 0.0 };
        for triangle in triangles {
            let (normal, area) = normal_and_area(triangle);
            if normal.z.abs() > std::f32::consts::FRAC_1_SQRT_2 {
                shape.flat += area
            } else {
                shape.steep += area
            }
            for corner in triangle {
                shape.min = shape.min.min(*corner);
                shape.max = shape.max.max(*corner);
            }
        }
        shape
    }

    fn area(&self) -> f32 {
        (self.max.x - self.min.x) * (self.max.y - self.min.y)
    }

    /// Whether the boxes touch when each is made larger by `margin`.
    fn is_near(&self, other: &Self, margin: f32) -> bool {
        let margin = Vec3::splat(margin);
        let (low, high) = (self.min.max(other.min), self.max.min(other.max) + margin * 2.0);
        low.x <= high.x && low.y <= high.y && low.z <= high.z
    }
}

/// Meshes that are one piece of water.
#[derive(Debug)]
struct Group<'a> {
    parts: Vec<&'a Part>,
    flat: f32,
    steep: f32,
}

/// Joins the meshes of a role, as far as any two of them belong together.
fn groups<'a>(roles: &[(&'a Part, Role)], role: Role, joined: impl Fn(&Shape, &Shape) -> bool) -> Vec<Group<'a>> {
    let mut groups: Vec<Vec<(&'a Part, Shape)>> = Vec::new();
    // Steep parts of a surface are a fall, too.
    let takes = |part: &Part, found: Role| {
        found == role || role == Role::Fall && found == Role::Surface && steep_part(part) > 10.0
    };
    for (part, _) in roles.iter().filter(|(part, found)| takes(part, *found)) {
        let shape = Shape::of(part);
        let belongs = |group: &Vec<(&Part, Shape)>| group.iter().any(|(_, other)| joined(&shape, other));
        let mut group = vec![(*part, shape)];
        let mut apart = Vec::new();
        for other in groups {
            if belongs(&other) { group.extend(other) } else { apart.push(other) }
        }
        apart.push(group);
        groups = apart;
    }
    groups.into_iter().map(Group::new).collect()
}

/// Joins all meshes of a role.
fn groups_of_all<'a>(roles: &[(&'a Part, Role)], role: Role) -> Vec<Group<'a>> {
    groups(roles, role, |_, _| true)
}

fn steep_part(part: &Part) -> f32 {
    Shape::of(part).steep
}

impl<'a> Group<'a> {
    fn new(mut parts: Vec<(&'a Part, Shape)>) -> Self {
        parts.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        let sum = |of: fn(&Shape) -> f32| parts.iter().map(|(_, shape)| of(shape)).sum();
        let (flat, steep) = (sum(|shape| shape.flat), sum(|shape| shape.steep));
        Self { parts: parts.into_iter().map(|(part, _)| part).collect(), flat, steep }
    }

    fn meshes(&self) -> Vec<MeshName> {
        let mut names: Vec<MeshName> = self.parts.iter().map(|part| part.name.clone()).collect();
        names.dedup();
        names
    }

    fn triangles(&self) -> impl Iterator<Item = &[Vec3; 3]> {
        self.parts.iter().flat_map(|part| &part.triangles)
    }

    /// The colour of the textures.
    fn color(&self) -> Vec3 {
        self.parts.iter().map(|part| part.color).sum::<Vec3>() / self.parts.len() as f32
    }
}

fn body(scenery: &Scenery, group: &Group<'_>) -> Body {
    let heights = group.triangles().flatten().map(|corner| corner.z);
    let (low, high) = heights.fold((f32::MAX, f32::MIN), |(low, high), z| (low.min(z), high.max(z)));
    let flows = group.parts.iter().any(|part| part.scroll != Vec2::ZERO);
    let (is_open, bed) = surroundings(scenery, group);
    let kind = if group.flat > SEA {
        Kind::Sea
    } else if flows {
        Kind::Stream { speed: 0.4 }
    } else if is_open && group.flat > 150.0 {
        Kind::Sheltered
    } else {
        Kind::Pool
    };
    let (name, exposure, depth) = match kind {
        Kind::Sea => ("sea", 1.0, 40.0),
        Kind::Sheltered => ("lake", 0.25, 3.0),
        Kind::Stream { .. } => ("stream", 0.1, 1.0),
        Kind::Pool | Kind::Puddle => ("pool", 0.03, 1.5),
    };
    Body {
        name: name.to_owned(),
        kind,
        meshes: group.meshes(),
        level: rounded(if flows { low } else { high }),
        liquid: liquid(group.color(), kind).to_owned(),
        exposure,
        depth: rounded(bed.unwrap_or(depth)).max(0.05),
        bed: Body::SAND,
        room_light: (!is_open).then_some(Vec3::splat(0.2)),
        shore: if is_open { Shore { wet: 0.15, ..Shore::default() } } else { Shore::default() },
    }
}

/// Whether the sky is above most of a body, and how deep its ground lies in the middle, if there is ground.
fn surroundings(scenery: &Scenery, group: &Group<'_>) -> (bool, Option<f32>) {
    let mut largest: Vec<&[Vec3; 3]> = group.triangles().collect();
    largest.sort_by(|a, b| normal_and_area(b).1.total_cmp(&normal_and_area(a).1));
    largest.truncate(24);
    let is_solid = |part: &&Part| part.is_solid() && !group.parts.iter().any(|own| own.name == part.name);
    let solid: Vec<&Part> = scenery.parts.iter().filter(is_solid).collect();
    let (mut open, mut depths) = (0, Vec::new());
    for triangle in &largest {
        let middle = (triangle[0] + triangle[1] + triangle[2]) / 3.0;
        let hits =
            solid.iter().flat_map(|part| &part.triangles).filter_map(|other| height_at(other, middle.truncate()));
        let (mut floor, mut covered) = (f32::MIN, false);
        for height in hits {
            covered |= height > middle.z + 1.0;
            if (0.0..DEEPEST).contains(&(middle.z - height)) {
                floor = floor.max(height);
            }
        }
        open += usize::from(!covered);
        if floor > f32::MIN {
            depths.push(middle.z - floor);
        }
    }
    depths.sort_by(f32::total_cmp);
    (open * 2 >= largest.len(), depths.get(depths.len() / 2).copied())
}

/// The name of a liquid that has about this colour. A file of the area can name one that fits the place better.
fn liquid(color: Vec3, kind: Kind) -> &'static str {
    let is_green = color.y > color.z * 1.15;
    match kind {
        _ if is_green && color.y > 0.4 => "acid",
        _ if is_green => "swamp",
        Kind::Sea => "sea",
        Kind::Sheltered | Kind::Stream { .. } => "fresh",
        Kind::Pool | Kind::Puddle => "clear",
    }
}

fn fall(group: &Group<'_>) -> Fall {
    let density = if group.steep > 50.0 { 0.9 } else { 0.6 };
    let kind = Kind::Stream { speed: 0.0 };
    let mist = rounded((group.steep / 100.0).min(1.0));
    Fall {
        name: "fall".to_owned(),
        meshes: group.meshes(),
        liquid: liquid(group.color(), kind).to_owned(),
        density,
        mist,
    }
}

/// With two digits behind the point, as people write it.
fn rounded(value: f32) -> f32 {
    (value * 100.0).round() / 100.0
}

/// Adds a number to every name that isn't the first of its kind.
fn number(names: Vec<&mut String>) {
    let mut seen: Vec<(String, u32)> = Vec::new();
    for name in names {
        match seen.iter_mut().find(|(known, _)| known == name) {
            Some((_, count)) => {
                *count += 1;
                name.push_str(&format!("_{count}"));
            }
            None => seen.push((name.clone(), 1)),
        }
    }
}

/// Where a triangle faces and how many square metres it has. One without an area faces nowhere.
pub(super) fn normal_and_area([a, b, c]: &[Vec3; 3]) -> (Vec3, f32) {
    let cross = (*b - *a).cross(*c - *a);
    (cross.normalize_or_zero(), cross.length() * 0.5)
}

/// How high a triangle is at a place on the map, if it covers it.
pub(super) fn height_at([a, b, c]: &[Vec3; 3], place: Vec2) -> Option<f32> {
    let (u, v) = (b.truncate() - a.truncate(), c.truncate() - a.truncate());
    let area = u.perp_dot(v);
    let to_place = place - a.truncate();
    let (s, t) = (to_place.perp_dot(v) / area, u.perp_dot(to_place) / area);
    (s >= 0.0 && t >= 0.0 && s + t <= 1.0).then_some(a.z + s * (b.z - a.z) + t * (c.z - a.z))
}
