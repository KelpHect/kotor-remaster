use ke_formats::ResRef;
use ke_frame::Camera;
use ke_graph::{Extent, FrameSize};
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
    /// How much smaller the pictures of textures are that are asked for than the size of the drawing wants, as a logarithm:
    /// several frames together, or a larger display, show more than one drawing.
    mip_bias: f32,
    /// Nothing is drawn behind this plane, whose normal points to what is seen.
    cut: Option<Vec4>,
}

/// Remembers the camera from one frame to the next.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Cameras {
    last: Option<Last>,
    /// Counts the frames, for the jitter.
    frame: u32,
}

/// Who looked at what in the last frame.
#[derive(Clone, Copy, Debug)]
struct Last {
    camera: Camera,
    display: Extent,
    area: ResRef,
}

/// Whether the last frame has shown the same place from nearly the same point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Past {
    Same,
    /// The camera has jumped, or the area or the size of the display has changed: nothing of the last frame is of use.
    Another,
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
        mip_bias: f32,
        depth_range: Vec2,
    }
}

impl Cameras {
    /// The view of a frame's picture, and whether the last frame is of use for it. When it isn't, nothing in the picture counts
    /// as moved by the camera.
    ///
    /// With `gathers` the picture is one of several that show more together, each moved by another part of a pixel.
    pub(crate) fn next(&mut self, shot: &Shot<'_>, size: FrameSize, gathers: bool) -> (FrameView, Past) {
        let FrameSize { drawing, display } = size;
        let (camera, area) = (shot.moment_camera(), shot.after.area.layout);
        let before = self.last.replace(Last { camera, display, area });
        let before = before.filter(|it| it.display == display && it.area == area && is_same_shot(&it.camera, &camera));
        // The drawing has whole pixels, so its shape may differ from that of the display by a part of one.
        let look = |camera| View { aspect: display.width as f32 / display.height as f32, ..view(camera, drawing) };
        self.frame = self.frame.wrapping_add(1);
        let next = FrameView {
            view: look(camera),
            clip_before: look(before.map_or(camera, |before| before.camera)).clip_from_world(),
            jitter: if gathers { jitter(self.frame, size) } else { Vec2::ZERO },
            // A step more than the display asks for, because the pixels of several frames lie closer together.
            mip_bias: (drawing.width as f32 / display.width as f32).log2() - if gathers { 1.0 } else { 0.0 },
            ..FrameView::new(camera, drawing)
        };
        (next, if before.is_some() { Past::Same } else { Past::Another })
    }
}

/// Where in its pixels a frame looks, from -0.5 to 0.5. The places of some frames together cover a pixel of the display evenly
/// (Halton's sequence with 2 and 3).
fn jitter(frame: u32, FrameSize { drawing, display }: FrameSize) -> Vec2 {
    /// For a drawing of the size of the display. A smaller one needs as many for every pixel of the display.
    const FRAMES: u32 = 8;
    let share = (display.width * display.height).div_ceil(drawing.width * drawing.height);
    let number = frame % (FRAMES * share) + 1;
    let along = |base: u32| {
        let (mut rest, mut step, mut sum) = (number, 1.0, 0.0);
        while rest > 0 {
            step /= base as f32;
            sum += step * (rest % base) as f32;
            rest /= base;
        }
        sum - 0.5
    };
    Vec2::new(along(2), along(3))
}

impl FrameView {
    /// A camera that hasn't moved.
    pub(crate) fn new(camera: Camera, size: Extent) -> Self {
        let view = view(camera, size);
        Self { view, size, clip_before: view.clip_from_world(), jitter: Vec2::ZERO, mip_bias: 0.0, cut: None }
    }

    pub(crate) fn size(&self) -> Extent {
        self.size
    }

    /// How far the picture is moved, in its pixels to the right and down.
    pub(crate) fn jitter(&self) -> Vec2 {
        self.jitter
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

    /// How many metres a pixel covers at a distance of one metre.
    pub(crate) fn pixel(&self) -> f32 {
        2.0 * (self.view.camera.field_of_view.to_radians() * 0.5).tan() / self.size.height as f32
    }

    /// The place in the picture, from 0 to 1, of something far away in this direction. It may lie outside. `None` when it is
    /// behind the eye.
    pub(crate) fn place_of(&self, way: Vec3) -> Option<Vec2> {
        let clip = self.matrix().mul_vec4(way.extend(0.0));
        (clip.w > 1e-3).then(|| Vec2::new(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5))
    }

    /// The sides of what it sees. The last is the far one.
    pub(crate) fn planes(&self) -> [Vec4; 6] {
        self.view.sides()
    }

    pub(crate) fn constants(&self) -> ViewConstants {
        let Self { view, size, clip_before, jitter, mip_bias, .. } = *self;
        // In shares of the picture, from its top left corner.
        let jitter = Vec2::new(jitter.x / size.width as f32, jitter.y / size.height as f32);
        let shift = Mat4::from_cols(Vec4::X, Vec4::Y, Vec4::Z, Vec4::new(jitter.x * 2.0, jitter.y * -2.0, 0.0, 1.0));
        let clip_from_world = shift * self.matrix();
        let from_eye = Mat4::from_cols(Vec4::X, Vec4::Y, Vec4::Z, view.camera.eye.extend(1.0));
        let [near, far] = view.camera.range;
        ViewConstants {
            culling: view.constants_with(clip_from_world),
            pixel: self.pixel(),
            clip_before,
            way_from_clip: (clip_from_world * from_eye).inverse(),
            jitter,
            size,
            mip_bias,
            depth_range: Vec2::new(near * far / (far - near), near / (far - near)),
        }
    }
}

fn view(camera: Camera, size: Extent) -> View {
    View { camera, aspect: size.width as f32 / size.height as f32, fog: None }
}

#[cfg(test)]
mod tests {
    use ke_frame::{AreaSettings, Snapshot};

    use super::*;

    const SMALL: Extent = Extent::new(64, 48);

    fn camera(x: f32) -> Camera {
        let eye = Vec3::new(x, 0.0, 0.0);
        Camera { eye, forward: Vec3::Y, up: Vec3::Z, field_of_view: 60.0, ..Camera::default() }
    }

    fn in_area(name: &str) -> Snapshot {
        let layout = ResRef::new(name).expect("short");
        Snapshot { area: AreaSettings { layout, ..AreaSettings::default() }, ..Snapshot::default() }
    }

    fn shot(snapshot: &Snapshot, x: f32) -> Shot<'_> {
        Shot { before: snapshot, after: snapshot, fraction: 0.0, camera: camera(x), seconds: 0.0 }
    }

    #[test]
    fn a_picture_of_something_else_has_no_past() {
        let [here, there] = ["here", "there"].map(in_area);
        let matrix = |x, size| view(camera(x), size).clip_from_world();
        let mut cameras = Cameras::default();
        let mut next = |snapshot, x, size: Extent| {
            let (view, past) = cameras.next(&shot(snapshot, x), size.into(), true);
            (view.clip_before, past)
        };
        assert_eq!(next(&here, 0.0, SMALL), (matrix(0.0, SMALL), Past::Another), "the first frame");
        assert_eq!(next(&here, 0.1, SMALL), (matrix(0.0, SMALL), Past::Same));
        assert_eq!(next(&here, 50.0, SMALL), (matrix(50.0, SMALL), Past::Another), "the camera has jumped");
        let large = Extent::new(128, 96);
        assert_eq!(next(&here, 50.0, large), (matrix(50.0, large), Past::Another), "another display");
        assert_eq!(next(&there, 50.0, large), (matrix(50.0, large), Past::Another), "another area");
        assert_eq!(next(&there, 50.0, large), (matrix(50.0, large), Past::Same));
    }

    #[test]
    fn another_size_of_the_drawing_keeps_the_past() {
        let here = in_area("here");
        let mut cameras = Cameras::default();
        let display = Extent::new(128, 96);
        let first = cameras.next(&shot(&here, 0.0), display.into(), true).0;
        let (second, past) = cameras.next(&shot(&here, 0.0), FrameSize { drawing: SMALL, display }, true);
        assert_eq!((past, second.clip_before), (Past::Same, first.clip_before));
        assert_eq!((first.mip_bias, second.mip_bias), (-1.0, -2.0));
    }

    #[test]
    fn the_places_of_some_frames_cover_a_pixel_evenly() {
        let display = Extent::new(128, 96);
        for (drawing, frames) in [(display, 8), (SMALL, 32)] {
            let places: Vec<Vec2> = (0..frames).map(|frame| jitter(frame, FrameSize { drawing, display })).collect();
            assert!(places.iter().all(|at| at.x.abs() <= 0.5 && at.y.abs() <= 0.5), "{places:?}");
            assert!(places.iter().enumerate().all(|(index, at)| !places[..index].contains(at)), "{places:?}");
            let middle = places.iter().fold(Vec2::ZERO, |sum, at| sum + *at) * (1.0 / frames as f32);
            assert!(middle.length() < 0.1, "{middle:?}");
            assert_eq!(jitter(frames, FrameSize { drawing, display }), places[0], "and then from the start");
        }
        let still = Cameras::default().next(&shot(&in_area("here"), 0.0), display.into(), false).0;
        assert_eq!((still.jitter, still.mip_bias), (Vec2::ZERO, 0.0));
    }
}
