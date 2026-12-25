//! Where pictures of the surroundings are taken in an area.

use ke_assets::Layers;
use ke_formats::{Lyt, ResRef, ResType, Walkmesh};
use ke_math::Vec3;

/// A place for a probe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ProbePlace {
    pub(crate) position: Vec3,
    /// How far away things may be that it is good for.
    pub(crate) reach: f32,
}

/// The most probes in an area. The words in `lamps.hlsli` have a bit for each.
const MOST: usize = 48;
/// The height of an eye above the ground.
const EYES: f32 = 1.6;
/// Rows of `surfacemat.2da` on which nobody can stand: hidden, not to be walked on, seen through, pits, deep water and
/// grass at the edge.
const NOT_WALKED_ON: [u32; 6] = [2, 7, 8, 16, 17, 19];

/// Spreads probes over the ground of an area on which people walk, so that every part of it has one near by.
pub(crate) fn find_places(layers: &Layers, area: ResRef) -> Vec<ProbePlace> {
    let layout = layers.find(area.as_str(), ResType::LYT).and_then(|file| Lyt::read(&file.read().ok()?).ok());
    let rooms = layout.map(|layout| layout.rooms).unwrap_or_default();
    let grounds = rooms.iter().filter_map(|room| {
        let file = layers.find(room.model.as_str(), ResType::WOK)?;
        Walkmesh::read(&file.read().ok()?).ok()
    });
    let mut ground = Ground::default();
    grounds.for_each(|mesh| ground.add(&mesh));
    ground.spread()
}

/// Points on the ground, spread evenly.
#[derive(Default)]
struct Ground {
    points: Vec<Vec3>,
    /// Its size in square metres.
    size: f32,
}

impl Ground {
    fn add(&mut self, mesh: &Walkmesh) {
        /// About so far apart are the points.
        const STEP: f32 = 2.0;
        let walked = mesh.faces.iter().filter(|face| face.normal.z > 0.5 && !NOT_WALKED_ON.contains(&face.surface));
        for face in walked {
            let [a, b, c] = face.vertices.map(|index| mesh.vertices[index as usize]);
            let size = (b - a).cross(c - a).length() * 0.5;
            self.size += size;
            // Cuts the triangle into smaller ones with the same form, and takes the middle of each.
            let steps = (size.sqrt() / STEP).ceil().clamp(1.0, 40.0) as u32;
            let at = |x: f32, y: f32| a + (b - a) * (x / steps as f32) + (c - a) * (y / steps as f32);
            for (x, y) in (0..steps).flat_map(|x| (0..steps - x).map(move |y| (x as f32, y as f32))) {
                self.points.push(at(x + 1.0 / 3.0, y + 1.0 / 3.0));
                if x + y + 2.0 <= steps as f32 {
                    self.points.push(at(x + 2.0 / 3.0, y + 2.0 / 3.0));
                }
            }
        }
    }

    fn spread(&self) -> Vec<ProbePlace> {
        if self.points.is_empty() {
            return Vec::new();
        }
        let spacing = (self.size / (MOST as f32 * 0.8)).sqrt().clamp(5.0, 60.0);
        let mut places = self.farthest_points(spacing);
        // Moves each into the middle of the ground that is nearest to it, away from the walls.
        for _ in 0..2 {
            let mut sums = vec![(Vec3::ZERO, 0.0); places.len()];
            for point in &self.points {
                let (nearest, _) = nearest(&places, *point);
                sums[nearest].0 += *point;
                sums[nearest].1 += 1.0;
            }
            for (place, (sum, count)) in places.iter_mut().zip(sums) {
                if count > 0.0 {
                    *place = self.points[nearest(&self.points, sum * (1.0 / count)).0];
                }
            }
        }
        let place = |ground: Vec3| ProbePlace { position: ground + Vec3::Z * EYES, reach: spacing * 2.2 };
        places.into_iter().map(place).collect()
    }

    /// Takes the point that is farthest from all it has, again and again, until none is farther than `spacing`.
    fn farthest_points(&self, spacing: f32) -> Vec<Vec3> {
        let middle = self.points.iter().fold(Vec3::ZERO, |sum, point| sum + *point) * (1.0 / self.points.len() as f32);
        let mut places = vec![self.points[nearest(&self.points, middle).0]];
        let mut away: Vec<f32> = self.points.iter().map(|point| point.distance_squared(places[0])).collect();
        while places.len() < MOST {
            let farthest = away.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1));
            let Some((point, _)) = farthest.filter(|(_, away)| **away > spacing * spacing) else { break };
            let place = self.points[point];
            places.push(place);
            for (away, point) in away.iter_mut().zip(&self.points) {
                *away = away.min(point.distance_squared(place));
            }
        }
        places
    }
}

/// The nearest of some points, and the square of its distance.
fn nearest(points: &[Vec3], to: Vec3) -> (usize, f32) {
    let away = points.iter().map(|point| point.distance_squared(to)).enumerate();
    away.min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, f32::INFINITY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_point_of_the_ground_has_a_probe_near_by() {
        // A corridor of 60 by 4 metres with a hall of 20 by 20 at its end.
        let grid = |from: [i32; 2], to: [i32; 2]| {
            (from[0]..to[0]).flat_map(move |x| (from[1]..to[1]).map(move |y| Vec3::new(x as f32, y as f32, 0.0)))
        };
        let points: Vec<Vec3> = grid([0, 0], [60, 4]).chain(grid([60, -8], [80, 12])).collect();
        let ground = Ground { size: points.len() as f32, points };
        let places = ground.spread();
        assert!((10..=MOST).contains(&places.len()), "{} probes", places.len());
        for point in &ground.points {
            let place = places.iter().map(|place| place.position.distance(*point)).fold(f32::INFINITY, f32::min);
            assert!(place < places[0].reach * 0.5, "{point:?} is {place} m from the nearest probe");
        }
        let in_hall = places.iter().filter(|place| place.position.x > 60.0);
        assert!(in_hall.clone().count() > 2, "the hall has more than a corner of it");
        assert!(places.iter().all(|place| place.position.z == EYES));
    }
}
