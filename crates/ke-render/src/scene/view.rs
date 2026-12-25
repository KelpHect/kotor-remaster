use ke_frame::{Camera, Fog};
use ke_math::{Mat4, Vec3, Vec4};

/// A camera with the shape of its picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    pub(crate) camera: Camera,
    /// The width of the picture divided by its height.
    pub(crate) aspect: f32,
    pub(crate) fog: Option<Fog>,
}

ke_gpu::shader_data! {
    /// `View` in `view.hlsli`.
    pub(crate) struct ViewConstants {
        clip_from_world: Mat4,
        planes: [Vec4; 6],
        eye: Vec3,
        fog_near: f32,
        forward: Vec3,
        fog_density: f32,
        fog_color: Vec3,
        right: Vec3,
        up: Vec3,
    }
}

impl View {
    pub(crate) fn clip_from_world(&self) -> Mat4 {
        let Camera { eye, forward, up, field_of_view, range: [near, far] } = self.camera;
        Mat4::perspective_reversed(field_of_view.to_radians(), self.aspect, near, far)
            * Mat4::look_to_rh(eye, forward.normalize(), up)
    }

    /// The six sides of what it sees, each with a normal of length 1 that points inside.
    pub(crate) fn sides(&self) -> [Vec4; 6] {
        planes(&self.clip_from_world())
    }

    pub(crate) fn constants(&self) -> ViewConstants {
        self.constants_with(self.clip_from_world())
    }

    /// The constants for a matrix that differs a little from the camera's own.
    pub(crate) fn constants_with(&self, matrix: Mat4) -> ViewConstants {
        let forward = self.camera.forward.normalize();
        let right = forward.cross(self.camera.up).normalize();
        let fog = self.fog.unwrap_or(Fog { color: Vec3::ZERO, near: 0.0, far: f32::INFINITY });
        ViewConstants {
            clip_from_world: matrix,
            planes: planes(&matrix),
            eye: self.camera.eye,
            fog_near: fog.near,
            forward,
            fog_density: 1.0 / (fog.far - fog.near),
            fog_color: fog.color,
            right,
            up: right.cross(forward),
        }
    }
}

/// The six sides of the space that a projection shows, each with a normal of length 1 that points inside.
fn planes(clip_from_world: &Mat4) -> [Vec4; 6] {
    // A point is inside when -w <= x <= w, -w <= y <= w and 0 <= z <= w. Each of these is a plane in the world.
    let [x, y, z, w] = clip_from_world.transpose().to_cols();
    [w + x, w - x, w + y, w - y, w - z, z].map(|plane| plane * (1.0 / plane.truncate().length()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn planes_hold_what_the_camera_sees() {
        let forward = Vec3::new(1.0, 2.0, -0.5).normalize();
        let eye = Vec3::new(10.0, -4.0, 2.0);
        let camera = Camera { eye, forward, up: Vec3::Z, field_of_view: 60.0, range: [0.5, 40.0] };
        let view = View { camera, aspect: 1.5, fog: None };
        let matrix = view.clip_from_world();
        let planes = planes(&matrix);
        let distance = |at: Vec3| planes.iter().map(|plane| plane.dot(at.extend(1.0))).fold(f32::INFINITY, f32::min);
        for i in 0..1000 {
            let step = |factor: f32| (i as f32 * factor).fract() * 80.0 - 40.0;
            let at = camera.eye + Vec3::new(step(0.137), step(0.291), step(0.419));
            let clip = matrix.mul_vec4(at.extend(1.0));
            let is_seen = clip.x.abs() <= clip.w && clip.y.abs() <= clip.w && (0.0..=clip.w).contains(&clip.z);
            assert!(is_seen == (distance(at) >= 0.0) || distance(at).abs() < 1e-3, "{at:?} is at {}", distance(at));
        }
        let ahead = camera.eye + forward * 10.0;
        assert!((distance(ahead) - 10.0 * 30_f32.to_radians().sin()).abs() < 1e-3, "above and below are nearest");
        assert!((distance(camera.eye + forward * 0.6) - 0.1).abs() < 1e-3, "in front of the near plane");
    }
}
