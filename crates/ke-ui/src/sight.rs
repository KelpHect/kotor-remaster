use std::fmt::Debug;

use ke_frame::{Camera, ObjectId};
use ke_math::{Vec2, Vec3};

/// What the display shows of the world in this frame, so that the interface can lay something over it.
///
/// The program answers from the picture that it is about to draw: things are where the blend of the last two steps has them,
/// and their models have the pose of this moment. Places are those of the game, in metres.
pub trait Sight: Debug {
    /// The camera.
    fn camera(&self) -> Option<Camera>;

    /// Where an object stands.
    fn place(&self, object: ObjectId) -> Option<Vec3>;

    /// The middle of the box around the model of an object.
    fn middle(&self, object: ObjectId) -> Option<Vec3>;

    /// Where a node of the model of an object is. One that the body doesn't have may be in the head on it.
    fn node(&self, object: ObjectId, name: &str) -> Option<Vec3>;

    /// The object whose model is the first one behind a pixel of the display. The leader doesn't count.
    fn object_at(&self, pixel: Vec2) -> Option<ObjectId>;
}

/// Nothing to see, as in front of the main menu.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoSight;

impl Sight for NoSight {
    fn camera(&self) -> Option<Camera> {
        None
    }

    fn place(&self, _: ObjectId) -> Option<Vec3> {
        None
    }

    fn middle(&self, _: ObjectId) -> Option<Vec3> {
        None
    }

    fn node(&self, _: ObjectId, _: &str) -> Option<Vec3> {
        None
    }

    fn object_at(&self, _: Vec2) -> Option<ObjectId> {
        None
    }
}

/// Where a point of the world is on the display.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    /// In units from the upper left corner of the display. It may lie outside of the display.
    pub place: Vec2,
    /// Whether the camera looks the other way. The place is then mirrored at the middle of the display (K1 0x0045d040): what
    /// lies behind to the right is on the left.
    pub is_behind: bool,
}

/// Where a point is on a display of so many units.
pub(crate) fn project(camera: &Camera, display: [i32; 2], point: Vec3) -> Seen {
    let half = Vec2::new(display[0] as f32, display[1] as f32) / 2.0;
    let focal = half.y / (camera.field_of_view / 2.0).to_radians().tan();
    let right = camera.forward.cross(camera.up).normalize_or_zero();
    let up = right.cross(camera.forward);
    let way = point - camera.eye;
    let depth = way.dot(camera.forward);
    // A point beside the camera is as far out as it gets.
    let scale = focal / if depth.abs() < 1e-4 { 1e-4 } else { depth };
    Seen { place: half + Vec2::new(way.dot(right), -way.dot(up)) * scale, is_behind: depth <= 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_point_lies_where_the_camera_sees_it() {
        let camera = Camera { eye: Vec3::new(0.0, 0.0, 1.0), field_of_view: 90.0, ..Camera::default() };
        let see = |x, y, z| project(&camera, [800, 600], Vec3::new(x, y, z));
        let at = |x, y, is_behind| Seen { place: Vec2::new(x, y), is_behind };
        assert_eq!(see(0.0, 5.0, 1.0), at(400.0, 300.0, false));
        // Half the height of the picture is one metre at a distance of one.
        assert_eq!(see(1.0, 2.0, 2.0), at(550.0, 150.0, false));
        assert_eq!(see(1.0, -2.0, 2.0), at(250.0, 450.0, true), "mirrored behind the camera");
    }
}
