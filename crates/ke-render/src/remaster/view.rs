use ke_frame::Camera;
use ke_graph::Extent;
use ke_math::{Mat4, Vec2, Vec3, Vec4};

use crate::Shot;
use crate::scene::{self, View};
use crate::shot::is_same_shot;

/// Who looks at a picture, and from where it was in the last frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FrameView {
    view: View,
    size: Extent,
    /// The last frame's.
    clip_before: Mat4,
    /// How far the picture is moved, in pixels, so that the pixels of several frames together show more than one can.
    jitter: Vec2,
    /// Nothing is drawn behind this plane, whose normal points to what is seen.
    cut: Option<Vec4>,
}

/// Remembers the camera from one frame to the next.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Cameras {
    last: Option<(Camera, Extent)>,
}

ke_gpu::shader_data! {
    /// `View` in `view.hlsli`.
    pub(crate) struct ViewConstants {
        /// Comes first, because the shader that leaves out what can't be seen reads it.
        culling: scene::ViewConstants,
        pixel: f32,
        clip_before: Mat4,
        way_from_clip: Mat4,
        jitter: Vec2,
        size: Extent,
        depth_range: Vec2,
    }
}

impl Cameras {
    /// The view of a frame's picture. When the camera has jumped, nothing in the picture counts as moved by it.
    pub(crate) fn next(&mut self, shot: &Shot<'_>, size: Extent) -> FrameView {
        let camera = shot.moment_camera();
        let view = FrameView::new(camera, size);
        let before = self.last.replace((camera, size));
        let before = before.filter(|(before, old_size)| *old_size == size && is_same_shot(before, &camera));
        FrameView { clip_before: before.map_or(view.clip_before, |(before, _)| matrix(before, size)), ..view }
    }
}

impl FrameView {
    /// A camera that hasn't moved.
    pub(crate) fn new(camera: Camera, size: Extent) -> Self {
        let view = view(camera, size);
        Self { view, size, clip_before: view.clip_from_world(), jitter: Vec2::ZERO, cut: None }
    }

    pub(crate) fn size(&self) -> Extent {
        self.size
    }

    /// What one would see in a mirror that lies level at this height, in half the size: the picture is taken from below the
    /// mirror, so left and right are swapped in it. What is below the mirror is left out.
    pub(crate) fn mirrored_at(&self, level: f32) -> Self {
        let flip = |way: Vec3| Vec3::new(way.x, way.y, -way.z);
        let camera = self.view.camera;
        let eye = Vec3::new(camera.eye.x, camera.eye.y, 2.0 * level - camera.eye.z);
        let camera = Camera { eye, forward: flip(camera.forward), up: flip(camera.up), ..camera };
        Self { cut: Some(Vec4::new(0.0, 0.0, 1.0, -level)), ..Self::new(camera, self.size.divided_by(2)) }
    }

    /// From the world to clip space. The near side of what is seen lies in the plane that cuts, if there is one (Lengyel
    /// 2005).
    fn matrix(&self) -> Mat4 {
        let matrix = self.view.clip_from_world();
        let Some(cut) = self.cut else { return matrix };
        let back = matrix.inverse();
        let plane = back.transpose().mul_vec4(cut);
        // Depth is 1 on the plane, and 0 in the far corner that is farthest from it.
        let corner = back.mul_vec4(Vec4::new(plane.x.signum(), plane.y.signum(), 0.0, 1.0));
        let [x, y, _, w] = matrix.transpose().to_cols();
        Mat4::from_cols(x, y, w - cut * (w.dot(corner) / cut.dot(corner)), w).transpose()
    }

    pub(crate) fn camera(&self) -> Camera {
        self.view.camera
    }

    pub(crate) fn eye(&self) -> Vec3 {
        self.view.camera.eye
    }

    /// The sides of what it sees. The last is the far one.
    pub(crate) fn planes(&self) -> [Vec4; 6] {
        self.view.sides()
    }

    pub(crate) fn constants(&self) -> ViewConstants {
        let Self { view, size, clip_before, jitter, .. } = *self;
        // In shares of the picture, from its top left corner.
        let jitter = Vec2::new(jitter.x / size.width as f32, jitter.y / size.height as f32);
        let shift = Mat4::from_cols(Vec4::X, Vec4::Y, Vec4::Z, Vec4::new(jitter.x * 2.0, jitter.y * -2.0, 0.0, 1.0));
        let clip_from_world = shift * self.matrix();
        let from_eye = Mat4::from_cols(Vec4::X, Vec4::Y, Vec4::Z, view.camera.eye.extend(1.0));
        let [near, far] = view.camera.range;
        ViewConstants {
            culling: view.constants_with(clip_from_world),
            pixel: 2.0 * (view.camera.field_of_view.to_radians() * 0.5).tan() / size.height as f32,
            clip_before,
            way_from_clip: (clip_from_world * from_eye).inverse(),
            jitter,
            size,
            depth_range: Vec2::new(near * far / (far - near), near / (far - near)),
        }
    }
}

fn view(camera: Camera, size: Extent) -> View {
    View { camera, aspect: size.width as f32 / size.height as f32, fog: None }
}

fn matrix(camera: Camera, size: Extent) -> Mat4 {
    view(camera, size).clip_from_world()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_camera_that_jumps_has_no_last_frame() {
        let snapshot = ke_frame::Snapshot::default();
        let camera =
            Camera { eye: Vec3::ZERO, forward: Vec3::Y, up: Vec3::Z, field_of_view: 60.0, ..Camera::default() };
        let shot = |camera| Shot { before: &snapshot, after: &snapshot, fraction: 0.0, camera, seconds: 0.0 };
        let (mut cameras, size) = (Cameras::default(), Extent::new(64, 48));
        let first = cameras.next(&shot(camera), size);
        assert_eq!(first.clip_before, matrix(camera, size), "it stands still in the first frame");
        let near = Camera { eye: Vec3::new(0.1, 0.0, 0.0), ..camera };
        assert_eq!(cameras.next(&shot(near), size).clip_before, matrix(camera, size));
        let far = Camera { eye: Vec3::new(50.0, 0.0, 0.0), ..camera };
        assert_eq!(cameras.next(&shot(far), size).clip_before, matrix(far, size));
        let larger = Extent::new(128, 96);
        assert_eq!(cameras.next(&shot(far), larger).clip_before, matrix(far, larger));
    }
}
