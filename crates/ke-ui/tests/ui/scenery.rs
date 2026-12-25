//! A made-up world behind the screens.

use std::collections::BTreeMap;

use ke_frame::{Camera, ObjectId};
use ke_math::{Vec2, Vec3};
use ke_ui::Sight;

/// Things at their places, and a camera. Without a camera there is no world at all.
#[derive(Clone, Debug, Default)]
pub struct Scenery {
    pub camera: Option<Camera>,
    /// Where things stand. All of them are 1.7 metres tall.
    pub places: BTreeMap<ObjectId, Vec3>,
    /// What lies under the pointer.
    pub pointed: Option<ObjectId>,
}

const HEIGHT: f32 = 1.7;

impl Scenery {
    /// A camera at (0, 0, 1.7) that looks to the north, where a height of one metre is half the display at a distance of
    /// one metre and a half.
    pub fn new(places: impl IntoIterator<Item = (ObjectId, Vec3)>) -> Self {
        let eye = Vec3::new(0.0, 0.0, HEIGHT);
        let field_of_view = 2.0 * (1.0_f32 / 1.5).atan().to_degrees();
        let camera = Camera { eye, field_of_view, ..Camera::default() };
        Self { camera: Some(camera), places: places.into_iter().collect(), pointed: None }
    }
}

impl Sight for Scenery {
    fn camera(&self) -> Option<Camera> {
        self.camera
    }

    fn place(&self, object: ObjectId) -> Option<Vec3> {
        self.places.get(&object).copied()
    }

    fn middle(&self, object: ObjectId) -> Option<Vec3> {
        Some(self.place(object)? + Vec3::Z * HEIGHT / 2.0)
    }

    fn node(&self, object: ObjectId, name: &str) -> Option<Vec3> {
        match name {
            "head_g" => Some(self.place(object)? + Vec3::Z * HEIGHT),
            "rootdummy" => self.middle(object),
            _ => None,
        }
    }

    fn object_at(&self, _: Vec2) -> Option<ObjectId> {
        self.pointed
    }
}
