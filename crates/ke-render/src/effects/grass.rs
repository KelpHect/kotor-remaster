mod pass;

use std::collections::{BTreeMap, HashMap};
use std::ops::Range;

use ke_assets::ShapePart;
use ke_formats::{ResRef, Rgb, area};
use ke_math::{Affine3, Vec2, Vec3};

use super::{Gust, STEP, Wind};
use crate::rows::{Table, rows};
use crate::scene::FigureId;

pub(crate) use pass::{GrassPass, GrassShow};

/// The grass of an area (K1 0x004a7860, 0x004a68b0, 0x004a6d30, K2 0x0050dac0).
///
/// Its blades are flat pictures on the faces of the ground. A face always has the same ones, so nobody stores them: the mesh
/// shader makes them from the face. They hang together in patches of 2.6 m, which appear 30 m from the camera and sway from
/// 15 m on. The wind has one strength for every square metre, and repeats after four of them along each side.
#[derive(Debug)]
pub(crate) struct Grass {
    kind: Kind,
    /// Which rows of `surfacemat.2da` have grass.
    surfaces: Vec<bool>,
    faces: Table<FaceRow>,
    patches: Vec<Patch>,
    pushes: Vec<Push>,
}

/// What the grass of an area is like.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Kind {
    texture: ResRef,
    /// Blades on a square metre.
    density: f32,
    /// The width and height of a blade in metres.
    size: f32,
    /// How often each quarter of the texture is used, together 1: lower left, lower right, upper left, upper right.
    chances: [f32; 4],
    /// The light on blades that stand on ground without a lightmap. All ground with grass in KOTOR 2 is so, and none in
    /// KOTOR 1.
    light: Vec3,
}

/// Faces that are near each other.
#[derive(Clone, Debug)]
struct Patch {
    room: FigureId,
    /// The middle of the box around its faces, and the distance from there to a corner.
    middle: Vec3,
    radius: f32,
    lightmap: Option<ResRef>,
    /// Its rows in the table of faces, and how many blades each of them has.
    faces: Range<u32>,
    blades: Vec<u32>,
    /// How it stands after the step before and the last one.
    before: Sway,
    now: Sway,
    /// How the last picture showed it and how the next one does.
    shown_before: Sway,
    shown: Sway,
}

/// How far the tops of blades are from where they would be without wind.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sway {
    /// For every square metre of four by four.
    tops: [Vec2; CELLS],
    /// What is left of the form they grew in, from 1 to 0: at first the top is wider or narrower than the foot.
    grown: f32,
}

/// A gust and how far it has bent the blades. It moves all in its reach, each by the push at its place.
#[derive(Clone, Copy, Debug)]
struct Push {
    gust: Gust,
    seconds_left: f32,
    before: f32,
    now: f32,
    /// In the last picture and in the next one.
    shown_before: f32,
    shown: f32,
}

rows! {
    /// A face with grass: `Face` in `grass/blades.hlsli`.
    pub(crate) struct FaceRow {
        a: Vec3,
        b: Vec3,
        c: Vec3,
        /// The places of the corners on the lightmap.
        light_a: [f32; 2],
        light_b: [f32; 2],
        light_c: [f32; 2],
        /// Where the random numbers of its blades begin.
        seed: u32,
    }
}

/// How many different strengths the wind has at one moment.
const CELLS: usize = 16;

/// The side of a patch in metres (K1 0x0078e428).
const PATCH: f32 = 2.6;

/// Patches nearer than this sway and are there in full, and those farther than that aren't drawn. In metres.
const NEAR: f32 = 15.0;
const FAR: f32 = 30.0;

impl Grass {
    /// What the file of an area says about its grass, or nothing when it has none. `surfaces` says which kinds of ground
    /// have it.
    pub(crate) fn new(area: &area::Grass, surfaces: Vec<bool>) -> Option<Self> {
        let sum: f32 = area.chances.iter().sum();
        let grows = !area.texture.is_empty() && area.density > 0.0 && area.size > 0.0 && sum > 0.0;
        let color = |color: Rgb| Vec3::from_array(color.0.map(|part| f32::from(part) / 255.0));
        let kind = Kind {
            texture: area.texture,
            density: area.density,
            size: area.size,
            chances: area.chances.map(|chance| chance / sum),
            light: color(area.emissive),
        };
        grows.then(|| Self { kind, surfaces, faces: Table::new("grass"), patches: Vec::new(), pushes: Vec::new() })
    }

    /// The textures of the blades and of the light on them.
    pub(crate) fn textures(&self) -> impl Iterator<Item = ResRef> {
        std::iter::once(self.kind.texture).chain(self.patches.iter().filter_map(|patch| patch.lightmap))
    }

    /// Lets grass grow on the ground of a room. `place` takes its vertices to the world.
    pub(crate) fn add_room(&mut self, room: FigureId, part: &ShapePart, place: &Affine3) {
        let Some(ground) = &part.ground else { return };
        let positions: Vec<Vec3> = part.positions.iter().map(|at| place.transform_point3(*at)).collect();
        let Some(low) = positions.iter().copied().reduce(Vec3::min) else { return };
        // The faces of each patch, by where it is in the grid.
        let mut patches: BTreeMap<[i32; 2], Vec<(FaceRow, u32)>> = BTreeMap::new();
        for (triangle, surface) in part.triangles.iter().zip(&ground.surfaces) {
            if !self.surfaces.get(*surface as usize).is_some_and(|has_grass| *has_grass) {
                continue;
            }
            let [a, b, c] = triangle.map(|vertex| positions[usize::from(vertex)]);
            let area = f64::from((b - a).cross(c - b).length()) * 0.5;
            let blades = (area * f64::from(self.kind.density)).round_ties_even() as u32;
            if blades == 0 {
                continue;
            }
            let light =
                |vertex: u16| ground.lightmap_coordinates.get(usize::from(vertex)).map_or([0.0; 2], |at| at.to_array());
            let [light_a, light_b, light_c] = triangle.map(light);
            let seed = (f64::from(c.z) + f64::from(b.y) + f64::from(a.x)).round_ties_even() as i32;
            let middle = (a + b + c) / 3.0;
            let cell = |axis: usize| {
                let middle = ((f64::from(middle[axis]) / 0.001 + 0.5).floor() * 0.001) as f32;
                ((middle - low[axis]) / PATCH).floor().max(0.0) as i32
            };
            let face = FaceRow { a, b, c, light_a, light_b, light_c, seed: seed.cast_unsigned() };
            patches.entry([cell(0), cell(1)]).or_default().push((face, blades));
        }
        for faces in patches.into_values() {
            let corners = faces.iter().flat_map(|(face, _)| [face.a, face.b, face.c]);
            let (min, max) = corners.fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(min, max), corner| {
                (min.min(corner), max.max(corner))
            });
            let blades = faces.iter().map(|(_, blades)| *blades).collect();
            let first = self.faces.take(faces.iter().map(|(face, _)| *face));
            self.patches.push(Patch {
                room,
                middle: (min + max) * 0.5,
                radius: (max - min).length() * 0.5,
                lightmap: ground.lightmap,
                faces: first..first + faces.len() as u32,
                blades,
                before: Sway::GROWN,
                now: Sway::GROWN,
                shown_before: Sway::GROWN,
                shown: Sway::GROWN,
            });
        }
    }

    /// Lets a gust bend the blades around it.
    pub(crate) fn push(&mut self, gust: Gust) {
        let still = Push { gust, seconds_left: gust.seconds, before: 0.0, now: 0.0, shown_before: 0.0, shown: 0.0 };
        self.pushes.push(still);
    }

    /// Lets a step go by. The tops near the camera go towards where the wind wants them, large blades faster than small ones.
    /// The others stay as they are.
    pub(crate) fn step(&mut self, eye: Vec3, wind: &Wind) {
        let share = self.kind.size * STEP;
        let winds = wind.square_metres();
        for patch in &mut self.patches {
            patch.before = patch.now;
            if patch.middle.distance_squared(eye) < NEAR * NEAR {
                patch.now.grown *= 1.0 - share;
                for (top, wind) in patch.now.tops.iter_mut().zip(winds) {
                    *top += (wind - *top) * share;
                }
            }
        }
        for push in &mut self.pushes {
            push.before = push.now;
            push.seconds_left -= STEP;
            let goal = if push.seconds_left >= 0.0 { 1.0 } else { 0.0 };
            push.now += (goal - push.now) * share;
        }
        self.pushes.retain(|push| push.seconds_left >= 0.0 || push.now > 1e-3);
    }

    /// Gets ready for a picture of the moment that is `share` of the way from the step before to the last one. To be called once
    /// for each picture.
    pub(crate) fn show(&mut self, share: f32) {
        for patch in &mut self.patches {
            patch.shown_before = patch.shown;
            patch.shown = Sway::between(&patch.before, &patch.now, share);
        }
        for push in &mut self.pushes {
            push.shown_before = push.shown;
            push.shown = push.before * (1.0 - share) + push.now * share;
        }
    }
}

impl Sway {
    /// As blades grow.
    const GROWN: Self = Self { tops: [Vec2::ZERO; CELLS], grown: 1.0 };

    /// Between two steps.
    fn between(before: &Self, now: &Self, share: f32) -> Self {
        Self {
            tops: std::array::from_fn(|cell| before.tops[cell].lerp(now.tops[cell], share)),
            grown: before.grown * (1.0 - share) + now.grown * share,
        }
    }
}

/// How much of a patch can be seen at a distance: those with a lightmap in full until they are gone.
fn strength(distance_squared: f32, has_lightmap: bool) -> f32 {
    let (near, far) = (NEAR * NEAR, FAR * FAR);
    match distance_squared {
        distance if distance >= far => 0.0,
        distance if distance < near || has_lightmap => 1.0,
        distance => 1.0 - (distance - near) / (far - near),
    }
}

/// The lightmaps by name, for the patches that name them.
type Lightmaps<T> = HashMap<ResRef, T>;

#[cfg(test)]
mod tests {
    use ke_assets::Ground;

    use super::*;

    fn settings() -> area::Grass {
        area::Grass {
            texture: ResRef::new("lda_grass2").expect("short"),
            density: 1.0,
            size: 0.75,
            ambient: Rgb::default(),
            diffuse: Rgb::default(),
            emissive: Rgb([51, 102, 255]),
            chances: [0.02, 0.45, 0.08, 0.45],
        }
    }

    /// Triangles of 4 by 4 metres along X, each with an area of 8, on ground of this kind.
    fn ground(surfaces: &[u32]) -> ShapePart {
        let corners = |index: usize| {
            let x = index as f32 * 4.0;
            [Vec3::new(x, 0.0, 0.0), Vec3::new(x + 4.0, 0.0, 0.0), Vec3::new(x, 4.0, 0.0)]
        };
        let count = surfaces.len();
        ShapePart {
            node: 0,
            is_drawn: false,
            positions: (0..count).flat_map(corners).collect(),
            triangles: (0..count as u16).map(|index| [index * 3, index * 3 + 1, index * 3 + 2]).collect(),
            ground: Some(Box::new(Ground {
                surfaces: surfaces.to_vec(),
                boxes: Vec::new(),
                lightmap: None,
                lightmap_coordinates: Vec::new(),
            })),
        }
    }

    fn meadow(surfaces: &[u32]) -> Grass {
        // Like the C++ test `grass_round_area_times_density_004a7860`: only the fourth kind of ground has grass.
        let mut grass = Grass::new(&settings(), vec![false, false, false, true]).expect("it has all it needs");
        grass.add_room(
            FigureId::for_tests(1),
            &ground(surfaces),
            &Affine3::from_translation(Vec3::new(10.0, 0.0, 0.0)),
        );
        grass
    }

    #[test]
    fn a_face_has_as_many_blades_as_its_area_asks_for() {
        let grass = meadow(&[3, 2, 3, 9]);
        let patches: Vec<_> = grass.patches.iter().map(|patch| (patch.middle, patch.blades.clone())).collect();
        // 8 square metres with one blade on each. The other two kinds of ground have none.
        assert_eq!(patches, [(Vec3::new(12.0, 2.0, 0.0), vec![8]), (Vec3::new(20.0, 2.0, 0.0), vec![8])]);
        let seeds: Vec<u32> = (0..2).map(|row| grass.faces.get(row).seed).collect();
        assert_eq!(seeds, [10, 18], "the sum of one coordinate of each corner");
        assert_eq!(grass.kind.light, Vec3::new(0.2, 0.4, 1.0));
    }

    #[test]
    fn an_area_that_leaves_something_out_has_no_grass() {
        let without = |change: fn(&mut area::Grass)| {
            let mut settings = settings();
            change(&mut settings);
            Grass::new(&settings, vec![true]).is_none()
        };
        assert!(without(|grass| grass.texture = ResRef::default()));
        assert!(without(|grass| grass.density = 0.0));
        assert!(without(|grass| grass.chances = [0.0; 4]));
        assert!(!without(|_| {}));
    }

    #[test]
    fn faces_near_each_other_make_one_patch() {
        let mut grass = Grass::new(&settings(), vec![true]).expect("it has all it needs");
        // Middles at 1.33, 5.33 and 9.33 m along X: 2.6 m apart they are in the squares 0, 2 and 3.
        grass.add_room(FigureId::for_tests(1), &ground(&[0, 0, 0]), &Affine3::IDENTITY);
        assert_eq!(grass.patches.len(), 3);
        let mut small = ground(&[0, 0, 0]);
        small.positions.iter_mut().for_each(|at| *at *= 0.5);
        let mut grass = Grass::new(&area::Grass { density: 4.0, ..settings() }, vec![true]).expect("the same");
        grass.add_room(FigureId::for_tests(1), &small, &Affine3::IDENTITY);
        let counts: Vec<usize> = grass.patches.iter().map(|patch| patch.blades.len()).collect();
        assert_eq!(counts, [1, 2], "middles at 0.67, 2.67 and 4.67 m");
    }

    #[test]
    fn only_near_grass_goes_with_the_wind() {
        let mut grass = meadow(&[3, 2, 3]);
        let mut wind = Wind::new(2, 5);
        // The first patch is 14 m away and the second one 22 m.
        let eye = Vec3::new(-2.0, 2.0, 0.0);
        for _ in 0..600 {
            wind.step();
            grass.step(eye, &wind);
        }
        let [near, far] = [&grass.patches[0].now, &grass.patches[1].now];
        assert_eq!(*far, Sway::GROWN);
        assert!(near.grown < 0.001 && near.tops.iter().all(|top| (0.01..2.0).contains(&top.length())), "{near:?}");
        // Ten seconds later they stand within what the wind does in that time.
        let goal = wind.square_metres();
        let farthest = near.tops.iter().zip(goal).map(|(top, goal)| top.distance(goal)).fold(0.0, f32::max);
        assert!((0.001..1.0).contains(&farthest), "{farthest}");
        // One step moves them by the size of a blade times its length of the way that is left.
        let before = grass.patches[0].now;
        wind.step();
        grass.step(eye, &wind);
        let goal = wind.square_metres()[5];
        let expected = before.tops[5] + (goal - before.tops[5]) * (0.75 / 60.0);
        assert!(grass.patches[0].now.tops[5].distance(expected) < 1e-6);
        assert_eq!(grass.patches[0].before, before);
    }

    #[test]
    fn a_gust_bends_grass_while_it_lasts() {
        let mut grass = meadow(&[3]);
        let calm = Wind::new(0, 1);
        grass.push(Gust { position: Vec3::ZERO, radius: 9.0, seconds: 1.0, strength: 2.0 });
        let mut bends = Vec::new();
        for _ in 0..600 {
            grass.step(Vec3::ZERO, &calm);
            bends.push(grass.pushes.first().map_or(0.0, |push| push.now));
        }
        let highest = bends.iter().copied().fold(0.0, f32::max);
        // 1 - (1 - 0.75 / 60) ^ 60, and then it goes back.
        assert!((highest - 0.5299).abs() < 1e-2, "{highest}");
        assert!(bends[58] > 0.5 && bends[180] < 0.15 && bends[599] == 0.0);
        assert!(grass.pushes.is_empty());
    }

    #[test]
    fn grass_without_a_lightmap_fades_from_15_to_30_metres() {
        // The values of the C++ tests `grass_whole_within_15m` to `lightmapped_grass_does_not_fade`.
        let at = |distance_squared, has_lightmap| strength(distance_squared, has_lightmap);
        assert_eq!([at(100.0, false), at(562.5, false), at(900.0, false)], [1.0, 0.5, 0.0]);
        assert_eq!([at(100.0, true), at(562.5, true), at(900.0, true)], [1.0, 1.0, 0.0]);
    }
}
