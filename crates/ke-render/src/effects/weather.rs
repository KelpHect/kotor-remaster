//! Rain and snow around the camera, and lightning (K2 0x007a7c60, 0x007a6760).

use ke_anim::{Moment, Pose, Skeleton};
use ke_assets::{Assets, Hold, Priority, Rig, State, Texture};
use ke_formats::ResRef;
use ke_formats::model::ModelClass;
use ke_frame::{Camera, Precipitation, Snapshot};
use ke_math::{Affine3, Quat, Vec3};

use super::sights::motion;
use super::{Source, SourceInput, SourceShow, Surroundings};
use crate::scene::{Extra, Seat};

/// What falls from the sky. Six models with emitters hang around the camera, and their drops or flakes stay near it.
///
/// It always falls equally thick. The original tells its models how thick it wants it, but they have no clip for that.
#[derive(Debug)]
pub(super) struct Downfall {
    kind: Precipitation,
    rig: Hold<Rig>,
    /// The six models, once their file is loaded.
    cloud: Option<Cloud>,
}

#[derive(Debug)]
struct Cloud {
    skeleton: Skeleton,
    sources: Vec<Source>,
    /// Where each stands after the last step.
    places: [Affine3; COUNT],
    /// Keeps the pictures of the drops loaded.
    _textures: Vec<Hold<Texture>>,
}

const COUNT: usize = 6;

impl Downfall {
    pub(super) fn new(kind: Precipitation, assets: &Assets) -> Self {
        let name = match kind {
            Precipitation::Rain => "fx_rain",
            Precipitation::Snow => "fx_snow",
        };
        Self { kind, rig: assets.hold(assets.handle(name), Priority::Now), cloud: None }
    }

    pub(super) fn kind(&self) -> Precipitation {
        self.kind
    }

    /// Lets a step go by. The leader stands at the height `ground`.
    pub(super) fn step(&mut self, step: u64, camera: &Camera, ground: f32, around: &Surroundings<'_>, assets: &Assets) {
        if self.cloud.is_none() {
            let State::Ready(rig) = self.rig.get() else { return };
            self.cloud = Some(Cloud::new(Skeleton::new(rig.model().clone(), &[]), assets));
        }
        let Some(cloud) = &mut self.cloud else { return };
        cloud.places = places(camera, ground);
        let pose = Pose::new(&cloud.skeleton, &[], None, Moment { step, fraction: 0.0 });
        let mut nodes = vec![Affine3::IDENTITY; cloud.skeleton.model().nodes.len()];
        for (source, place) in cloud.sources.iter_mut().zip(cloud.places) {
            pose.places(&mut nodes);
            nodes.iter_mut().for_each(|node| *node = place * *node);
            let input = SourceInput {
                pose: &pose,
                nodes: &nodes,
                place,
                scale: 1.0,
                detonates: false,
                is_effect: cloud.skeleton.model().class == ModelClass::Effect,
                target: None,
            };
            source.step(&input, around, &mut Vec::new());
            source.keep_around(camera.eye, REACH);
        }
    }

    /// What there is to draw of it.
    pub(super) fn sources(&self) -> impl Iterator<Item = SourceShow<'_>> {
        self.cloud.iter().flat_map(|cloud| {
            let sources = cloud.sources.iter().zip(&cloud.places);
            sources.map(|(source, place)| SourceShow { source, position: place.translation, scale: 1.0, opacity: 1.0 })
        })
    }
}

/// How far from the camera something falls, along the axes of the area (K2 0x004ece70).
const REACH: f32 = 5.0;

impl Cloud {
    fn new(skeleton: Skeleton, assets: &Assets) -> Self {
        let sources: Vec<Source> = (0..COUNT as u32).filter_map(|seed| Source::new(&skeleton, seed)).collect();
        let textures = sources.iter().flat_map(Source::emitters).filter_map(|emitter| emitter.node().texture);
        let hold = |name: ResRef| assets.hold(assets.handle(name.as_str()), Priority::Now);
        Self { _textures: textures.map(hold).collect(), skeleton, sources, places: [Affine3::IDENTITY; COUNT] }
    }
}

/// Where the six stand: in a ring around the camera, one straight ahead, and as high as the leader and not the camera says.
fn places(camera: &Camera, ground: f32) -> [Affine3; COUNT] {
    const RADIUS: f32 = 4.5;
    let ahead = camera.forward.truncate().try_normalize().unwrap_or_default();
    let turn = Quat::from_rotation_z((-ahead.x).atan2(ahead.y));
    let middle = camera.eye.truncate().extend(ground + 8.0);
    std::array::from_fn(|number| {
        let (sine, cosine) = (number as f32 * std::f32::consts::FRAC_PI_3).sin_cos();
        // Those straight ahead and behind hang lower.
        let height = if number % 3 == 0 { 0.0 } else { 5.0 };
        let way = Vec3::new(-sine * RADIUS, cosine * RADIUS, height);
        Affine3::from_rotation_translation(turn, middle + turn * way)
    })
}

/// The light of a flash.
pub(super) fn lightning(snapshot: &Snapshot) -> Option<Extra> {
    let flash = snapshot.area.weather?.flash?;
    let clip = ResRef::new(&format!("flash{:02}", flash.number))?;
    Some(Extra {
        // No effect of the game has this number.
        id: (u32::MAX, 0),
        model: ResRef::new("fx_lightning01")?,
        seat: Seat::At(Affine3::from_translation(flash.position)),
        motions: vec![motion(clip, flash.since, false, 0.0)],
        aim: None,
    })
}

#[cfg(test)]
mod tests {
    use ke_frame::{Flash, Weather};

    use super::*;

    #[test]
    fn six_models_hang_around_the_camera() {
        // The camera looks down to the east, and the leader stands at a height of 3 m.
        let forward = Vec3::new(1.0, 0.0, -1.0).normalize();
        let camera = Camera { eye: Vec3::new(10.0, 20.0, 5.0), forward, ..Camera::default() };
        let places = places(&camera, 3.0);
        let expected = [
            [14.5, 20.0, 11.0],
            [12.25, 23.897, 16.0],
            [7.75, 23.897, 16.0],
            [5.5, 20.0, 11.0],
            [7.75, 16.103, 16.0],
            [12.25, 16.103, 16.0],
        ];
        for (place, expected) in places.iter().zip(expected) {
            assert!(place.translation.distance(Vec3::from_array(expected)) < 1e-3, "{:?}", place.translation);
            assert!(place.transform_vector3(Vec3::Y).distance(Vec3::X) < 1e-6, "they are turned like the camera");
        }
    }

    #[test]
    fn a_flash_is_a_light_that_flickers() {
        let position = Vec3::new(1.0, 2.0, 10.0);
        let mut snapshot = Snapshot { step: 130, ..Snapshot::default() };
        assert_eq!(lightning(&snapshot), None);
        let flash = Some(Flash { position, number: 3, since: 100 });
        snapshot.area.weather = Some(Weather { kind: Precipitation::Rain, strength: 1.0, flash });
        let light = lightning(&snapshot).expect("there is one");
        assert_eq!(light.seat, Seat::At(Affine3::from_translation(position)));
        assert_eq!((light.motions[0].clip.as_str(), light.motions[0].since), ("flash03", 100));
    }
}
