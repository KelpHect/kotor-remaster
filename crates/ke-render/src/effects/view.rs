use ke_math::Vec3;

/// Where a picture is taken from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Where the camera is.
    pub eye: Vec3,
    /// What is on the right in the picture.
    pub right: Vec3,
    /// What is up in the picture.
    pub up: Vec3,
    /// The way from the scene to the camera.
    pub back: Vec3,
}

impl View {
    /// The view of a camera that looks along `forward`. Directions need no certain length.
    pub fn new(eye: Vec3, forward: Vec3, up: Vec3) -> Self {
        let forward = forward.normalize();
        let right = forward.cross(up).normalize();
        Self { eye, right, up: right.cross(forward), back: -forward }
    }
}
