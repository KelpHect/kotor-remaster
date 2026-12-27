use ke_math::{Vec2, Vec3, Vec4};

use crate::rows::rows;

rows! {
    /// A square piece of the surface, which the mesh shader fills with 8 by 8 squares. `Patch` in surface.hlsli.
    pub(super) struct Patch {
        /// The corner with the smallest coordinates.
        pub(super) corner: Vec2,
        /// The side in metres.
        pub(super) size: f32,
    }
}

/// How many times its own size a patch is away at least. The larger, the finer the surface. The same in surface.ms.hlsl.
const REACH: f32 = 6.0;

/// The side of the smallest patches in metres. Their squares have an eighth of it.
const SMALLEST: f32 = 0.5;

/// How far away the farthest patches lie. Beyond that the camera sees nothing.
const FARTHEST: f32 = 10_000.0;

/// What the camera sees of a surface, divided into patches that get larger with the distance.
///
/// Patches of one size lie on a fixed grid in the world, so the surface doesn't swim when the camera moves. A patch is at
/// most twice as large as its neighbours; the mesh shader lets the finer one take the shape of the coarser one before they
/// meet, so there are no cracks.
///
/// `heights` are those of the lowest and the highest place of still water, and `waves` how far waves rise above it and sink
/// below it. `bounds` is where there is water: the smallest X and Y, and the largest. `planes` are the sides of what the
/// camera sees.
pub(super) fn patches(eye: Vec3, heights: [f32; 2], waves: f32, bounds: Vec4, planes: &[Vec4; 6]) -> Vec<Patch> {
    let mut largest = SMALLEST;
    let (low, high) = (Vec2::new(bounds.x, bounds.y), Vec2::new(bounds.z, bounds.w));
    let ground = eye.truncate();
    let low = low.max(ground - Vec2::splat(FARTHEST));
    let high = high.min(ground + Vec2::splat(FARTHEST));
    if low.x >= high.x || low.y >= high.y {
        return Vec::new();
    }
    let extent = (high - low).max_element();
    while largest < extent {
        largest *= 2.0;
    }
    let search = Search { eye, heights, waves, low, high, planes };
    let mut found = Vec::new();
    let first = (low / largest).to_array().map(f32::floor);
    let last = (high / largest).to_array().map(f32::floor);
    for y in 0..=(last[1] - first[1]) as i32 {
        for x in 0..=(last[0] - first[0]) as i32 {
            let corner = Vec2::new(first[0] + x as f32, first[1] + y as f32) * largest;
            search.divide(Patch { corner, size: largest }, &mut found);
        }
    }
    // The nearest first, so that they hide the others before those are drawn.
    found.sort_by(|a, b| search.away(a).total_cmp(&search.away(b)));
    found
}

struct Search<'a> {
    eye: Vec3,
    heights: [f32; 2],
    waves: f32,
    low: Vec2,
    high: Vec2,
    planes: &'a [Vec4; 6],
}

impl Search<'_> {
    fn divide(&self, patch: Patch, found: &mut Vec<Patch>) {
        let end = patch.corner + Vec2::splat(patch.size);
        let is_outside = patch.corner.x >= self.high.x
            || patch.corner.y >= self.high.y
            || end.x <= self.low.x
            || end.y <= self.low.y;
        if is_outside || !self.is_seen(&patch) {
            return;
        }
        if patch.size <= SMALLEST || self.away(&patch) >= patch.size * REACH {
            found.push(patch);
            return;
        }
        let half = patch.size * 0.5;
        for step in [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE] {
            self.divide(Patch { corner: patch.corner + step * half, size: half }, found);
        }
    }

    /// How far the nearest point of a patch is from the eye.
    fn away(&self, patch: &Patch) -> f32 {
        let nearest = self.eye.truncate().clamp(patch.corner, patch.corner + Vec2::splat(patch.size));
        nearest.extend(self.eye.z.clamp(self.heights[0], self.heights[1])).distance(self.eye)
    }

    fn is_seen(&self, patch: &Patch) -> bool {
        // Waves also move the surface sideways.
        let [lowest, highest] = self.heights;
        let half = Vec3::new(patch.size, patch.size, highest - lowest) * 0.5;
        let middle = (patch.corner + Vec2::splat(patch.size * 0.5)).extend((lowest + highest) * 0.5);
        let reach = half + Vec3::splat(self.waves);
        self.planes.iter().all(|plane| {
            let normal = plane.truncate();
            plane.dot(middle.extend(1.0)) >= -normal.abs().dot(reach)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Planes that hide nothing.
    const ALL: [Vec4; 6] = [Vec4::new(0.0, 0.0, 0.0, 1.0); 6];

    fn at(patches: &[Patch], place: Vec2) -> Vec<Patch> {
        let holds = |patch: &&Patch| {
            let inside = place - patch.corner;
            inside.min_element() >= 0.0 && inside.max_element() < patch.size
        };
        patches.iter().filter(holds).copied().collect()
    }

    #[test]
    fn patches_cover_the_water_once_and_grow_with_the_distance() {
        let eye = Vec3::new(13.0, -7.0, 3.0);
        let bounds = Vec4::new(-400.0, -300.0, 700.0, 350.0);
        let patches = patches(eye, [1.0; 2], 0.5, bounds, &ALL);
        assert!(patches.len() < 6000, "{}", patches.len());
        for step in 0..4000 {
            let share = |factor: f32| (step as f32 * factor).fract();
            let place = Vec2::new(-399.0 + 1098.0 * share(0.618_034), -299.0 + 648.0 * share(0.754_877));
            let found = at(&patches, place);
            assert_eq!(found.len(), 1, "at {place:?}");
            let (size, away) = (found[0].size, place.extend(1.0).distance(eye));
            assert!(away >= size * REACH - 1e-2 || size == SMALLEST, "{size} m at {away} m");
            assert!(away <= (2.0 * REACH + 3.0) * size, "{size} m at {away} m");
            for step in [Vec2::X, Vec2::Y] {
                let beside = at(&patches, place + step * size);
                assert!(beside.iter().all(|other| (0.5..=2.0).contains(&(other.size / size))), "at {place:?}");
            }
        }
        assert!(patches.is_sorted_by_key(|patch| {
            let nearest = eye.truncate().clamp(patch.corner, patch.corner + Vec2::splat(patch.size));
            (nearest.extend(1.0).distance(eye) * 1000.0) as i64
        }));
    }

    #[test]
    fn a_sea_ends_where_the_camera_sees_nothing_more() {
        let sea = Vec4::new(-1e9, -1e9, 1e9, 1e9);
        let patches = patches(Vec3::new(0.0, 0.0, 20.0), [0.0; 2], 1.0, sea, &ALL);
        assert!(patches.len() < 8000, "{}", patches.len());
        assert_eq!(at(&patches, Vec2::new(9_900.0, 9_900.0)).len(), 1);
    }

    #[test]
    fn nothing_is_drawn_behind_the_camera() {
        // Only what lies at larger X than 100.
        let mut planes = ALL;
        planes[0] = Vec4::new(1.0, 0.0, 0.0, -100.0);
        let bounds = Vec4::new(-200.0, -200.0, 200.0, 200.0);
        let patches = patches(Vec3::new(90.0, 0.0, 2.0), [0.0; 2], 0.5, bounds, &planes);
        assert!(!patches.is_empty() && patches.iter().all(|patch| patch.corner.x + patch.size >= 99.0));
        planes[0].w = -1000.0;
        assert_eq!(super::patches(Vec3::new(90.0, 0.0, 2.0), [0.0; 2], 0.5, bounds, &planes), []);
    }

    #[test]
    fn a_river_that_comes_down_a_hill_is_drawn_up_there_too() {
        // Only what stands higher than 6 m.
        let mut planes = ALL;
        planes[0] = Vec4::new(0.0, 0.0, 1.0, -6.0);
        let bounds = Vec4::new(0.0, 0.0, 40.0, 40.0);
        let eye = Vec3::new(20.0, 20.0, 9.0);
        let river = patches(eye, [-8.0, 7.0], 0.5, bounds, &planes);
        assert_eq!(at(&river, Vec2::new(20.0, 20.0))[0].size, SMALLEST, "it can be as near as its highest place");
        assert_eq!(patches(eye, [-8.0; 2], 0.5, bounds, &planes), []);
    }
}
