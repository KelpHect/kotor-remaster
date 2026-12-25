use std::collections::{HashMap, VecDeque};

use ke_frame::{ObjectId, Precipitation};
use ke_math::Vec2;

use super::content::Kind;
use super::frame::CardBody;
use crate::Shot;
use crate::rows::rows;

/// Remembers where somebody has stepped into the water, for the rings that run out from there.
#[derive(Debug, Default)]
pub(super) struct Touches {
    /// The latest come last.
    touches: VecDeque<Touch>,
    /// Where everybody was when he made his last ring, and how many he has made.
    last: HashMap<ObjectId, (Vec2, u32)>,
}

rows! {
    /// What `rings_at` in surface.ps.hlsl reads.
    pub(super) struct Touch {
        place: Vec2,
        /// When it was, in the seconds of the waves.
        since: f32,
        /// From 0 to 1.
        strength: f32,
    }
}

impl Touches {
    /// More rings than that nobody can tell apart.
    const MOST: usize = 32;
    /// How long a ring can be seen, in seconds.
    const LASTS: f32 = 4.0;
    /// How far somebody goes from one ring to the next, in metres: about a step.
    const STEP: f32 = 0.45;

    /// Takes in who has moved through the water since the last frame.
    pub(super) fn update(&mut self, shot: &Shot<'_>, bodies: &[CardBody]) {
        self.touches.retain(|touch| (0.0..Self::LASTS).contains(&(shot.seconds - touch.since)));
        let before: HashMap<ObjectId, _> =
            shot.before.instances.iter().map(|instance| (instance.object, instance.place.position)).collect();
        for instance in &shot.after.instances {
            let Some(from) = before.get(&instance.object) else { continue };
            let to = instance.place.position;
            let speed = (to - *from).length() * 60.0;
            let place = from.lerp(to, shot.fraction);
            if !(0.2..30.0).contains(&speed) || !bodies.iter().any(|body| body.reaches(place)) {
                continue;
            }
            let (last, count) = self.last.entry(instance.object).or_insert((Vec2::splat(f32::MAX), 0));
            if last.distance(place.truncate()) < Self::STEP {
                continue;
            }
            (*last, *count) = (place.truncate(), *count + 1);
            // Left foot, right foot.
            let side = (to - *from).truncate().normalize_or_zero().perp() * if *count % 2 == 0 { 0.13 } else { -0.13 };
            let strength = (speed / 5.0).clamp(0.25, 1.0) * instance.scale.clamp(0.5, 2.0);
            self.touches.push_back(Touch { place: place.truncate() + side, since: shot.seconds, strength });
        }
        while self.touches.len() > Self::MOST {
            self.touches.pop_front();
        }
    }

    pub(super) fn leave(&mut self) {
        *self = Self::default();
    }

    pub(super) fn all(&mut self) -> &[Touch] {
        self.touches.make_contiguous()
    }
}

/// How thick rain falls onto the water, from 0 to 1.
pub(super) fn rain(shot: &Shot<'_>) -> f32 {
    let weather = shot.after.area.weather.filter(|weather| weather.kind == Precipitation::Rain);
    weather.map_or(0.0, |weather| weather.strength)
}

impl CardBody {
    /// Whether a point is under its surface.
    pub(super) fn holds(&self, point: ke_math::Vec3) -> bool {
        let on_map = self.nearest_to(point).distance(point.truncate().extend(self.body.level)) < 0.01;
        let below = self.level_at(point.truncate()) - point.z;
        on_map && self.body.kind != Kind::Puddle && (0.0..self.body.depth.max(3.0)).contains(&below)
    }

    /// Whether somebody with his feet there stands in the water.
    fn reaches(&self, feet: ke_math::Vec3) -> bool {
        let on_map = self.nearest_to(feet).distance(feet.truncate().extend(self.body.level)) < 0.01;
        let below = self.level_at(feet.truncate()) - feet.z;
        on_map && self.body.kind != Kind::Puddle && (0.01..1.4).contains(&below)
    }
}

#[cfg(test)]
mod tests {
    use ke_frame::{Camera, Instance, Place, Snapshot};
    use ke_math::Vec3;

    use super::*;

    fn moment(x: f32, z: f32) -> Snapshot {
        let place = Place { position: Vec3::new(x, 0.0, z), ..Place::default() };
        let walker = Instance { object: ObjectId::new(5), place, ..Instance::default() };
        Snapshot { instances: vec![walker], ..Snapshot::default() }
    }

    /// Walks two metres along X in a second.
    fn walk(z: f32) -> Touches {
        let bench = crate::water::testing::Bench::new();
        let store = crate::water::store::Store::new(&bench.device).expect("the driver takes the shader");
        let pond = crate::water::testing::pond(&store, 1.0);
        let mut touches = Touches::default();
        for step in 0..60 {
            let at = |step: i32| moment(step as f32 / 30.0, z);
            let (before, after) = (at(step), at(step + 1));
            let camera = Camera::default();
            let shot = Shot { before: &before, after: &after, fraction: 1.0, camera, seconds: step as f32 / 60.0 };
            touches.update(&shot, std::slice::from_ref(&pond));
        }
        touches
    }

    #[test]
    fn who_wades_makes_a_ring_with_every_step() {
        let mut wading = walk(0.7);
        let rings = wading.all();
        assert!((4..=5).contains(&rings.len()), "{rings:?}");
        assert!(rings.is_sorted_by_key(|ring| (ring.since * 60.0) as i32));
        assert!(rings[0].place.y * rings[1].place.y < 0.0, "left foot, right foot: {rings:?}");
        assert!(walk(1.2).all().is_empty(), "on the bank");
        assert!(walk(-3.0).all().is_empty(), "in a room below");
    }
}
