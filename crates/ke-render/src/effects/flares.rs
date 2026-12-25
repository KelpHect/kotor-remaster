use ke_formats::ResRef;
use ke_formats::model::{Flare, Light};
use ke_math::{Vec2, Vec3};

use super::quad::color;
use super::{Corner, Mixing, QuadList, QuadStyle, STEP, View};

/// The lens flares of a light, such as the sun: pictures on the line from the light through the middle of the screen
/// (K1 0x00457ec0, K2 0x0046ac20).
#[derive(Clone, Debug)]
pub struct Flares {
    pictures: Vec<Flare>,
    /// How far away they can be seen.
    radius: f32,
    /// How much of them there was after the step before and the last one, from 0 to 1.
    strength: [f32; 2],
}

/// How much of the flares comes or goes in a second.
const CHANGE: f32 = 3.0;

/// How far in front of the camera they are drawn.
const AHEAD: f32 = 2.0;

/// What half the side of a picture is, as a part of the size in the file.
const HALF: f32 = 0.1;

impl Flares {
    /// The flares of a light, or nothing when it has none.
    pub fn new(light: &Light) -> Option<Self> {
        let pictures = light.flares.clone();
        (!pictures.is_empty()).then_some(Self { pictures, radius: light.flare_radius, strength: [0.0; 2] })
    }

    /// The textures of the pictures.
    pub fn textures(&self) -> impl Iterator<Item = ResRef> {
        self.pictures.iter().filter_map(|picture| picture.texture)
    }

    /// Lets a step go by. `is_hidden` says whether something stands between the camera and the light.
    ///
    /// The flares come and go bit by bit. While the camera is too far away they stay as they are.
    pub fn step(&mut self, light: Vec3, eye: Vec3, is_hidden: impl FnOnce() -> bool) {
        let last = self.strength[1];
        let now = match light.distance(eye) <= self.radius {
            false => last,
            true if is_hidden() => (last - CHANGE * STEP).max(0.0),
            true => (last + CHANGE * STEP).min(1.0),
        };
        self.strength = [last, now];
    }

    /// Adds the pictures to a list. `share` is how far the moment is on the way from the step before to the last one. The
    /// `color` is that of the light, without what multiplies its strength.
    pub fn draw(&self, light: Vec3, light_color: Vec3, share: f32, view: &View, list: &mut QuadList) {
        let way = light - view.eye;
        let distance = way.length();
        let ahead = -way.dot(view.back);
        let strength = self.strength[0] * (1.0 - share) + self.strength[1] * share;
        // The original also draws them when the light is behind the camera, but black.
        if strength <= 0.0 || distance > self.radius || ahead <= 0.0 {
            return;
        }
        let near = (self.radius - distance) / self.radius;
        let brightness = strength * (ahead / distance).powi(2) * near;
        // Where the light is on the plane that they are drawn on.
        let across = (view.right * way.dot(view.right) + view.up * way.dot(view.up)) * (AHEAD / ahead);
        for picture in &self.pictures {
            let color = (picture.color_shift + light_color) * brightness;
            let color = color_of(color.clamp(Vec3::ZERO, Vec3::ONE));
            let middle = view.eye - view.back * AHEAD + across * picture.position;
            let (x, y) = (view.right * (picture.size * near * HALF), view.up * (picture.size * near * HALF));
            let corner = |position, u, v| Corner { position, color, uv: Vec2::new(u, v) };
            let texture = picture.texture.unwrap_or_default();
            list.add(QuadStyle { texture, mixing: Mixing::Flare, has_fog: false }, |quads| {
                quads.push([
                    corner(middle - x - y, 0.0, 0.0),
                    corner(middle + x - y, 1.0, 0.0),
                    corner(middle + x + y, 1.0, 1.0),
                    corner(middle - x + y, 0.0, 1.0),
                ]);
            });
        }
    }
}

fn color_of(value: Vec3) -> [u8; 4] {
    color(value, 1.0, f32::round_ties_even)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sun() -> Flares {
        let picture =
            |position, size, color_shift| Flare { texture: ResRef::new("flare"), size, position, color_shift };
        let light = Light {
            priority: 0,
            ambient_only: false,
            dynamic: 0,
            affect_dynamic: false,
            shadow: false,
            fading: false,
            flare_radius: 200.0,
            flares: vec![picture(1.0, 10.0, Vec3::ZERO), picture(-0.5, 4.0, Vec3::new(0.0, -0.5, 9.0))],
        };
        Flares::new(&light).expect("it has two")
    }

    fn quads(flares: &Flares, light: Vec3, share: f32) -> Vec<super::super::Quad> {
        let mut list = QuadList::default();
        flares.draw(light, Vec3::new(1.0, 0.8, 0.0), share, &View::new(Vec3::ZERO, Vec3::Y, Vec3::Z), &mut list);
        assert!(list.runs().iter().all(|run| run.style.mixing == Mixing::Flare && !run.style.has_fog));
        list.quads().to_vec()
    }

    #[test]
    fn they_come_and_go_in_a_third_of_a_second() {
        let (mut sun, light) = (sun(), Vec3::new(0.0, 100.0, 0.0));
        let mut steps = |count, is_hidden| {
            (0..count).for_each(|_| sun.step(light, Vec3::ZERO, || is_hidden));
            (sun.strength[1] * 100.0).round() as i32
        };
        assert_eq!([steps(1, false), steps(9, false), steps(30, false)], [5, 50, 100]);
        assert_eq!([steps(4, true), steps(40, true)], [80, 0]);
        let mut far = sun.clone();
        far.step(light, Vec3::new(0.0, -101.0, 0.0), || unreachable!("nobody asks what hides a light that is too far"));
        assert_eq!(far.strength[1], sun.strength[1]);
    }

    #[test]
    fn pictures_lie_on_the_line_through_the_middle() {
        let mut sun = sun();
        let light = Vec3::new(60.0, 80.0, 0.0);
        assert!(quads(&sun, light, 1.0).is_empty(), "they need a step to begin");
        (0..60).for_each(|_| sun.step(light, Vec3::ZERO, || false));
        let quads = quads(&sun, light, 1.0);
        let middles: Vec<Vec3> = quads.iter().map(|quad| (quad[0].position + quad[2].position) * 0.5).collect();
        // Two metres ahead the light is at 1.5 m to the right, and the other picture half as far on the left.
        assert!(middles[0].distance(Vec3::new(1.5, 2.0, 0.0)) < 1e-5, "{middles:?}");
        assert!(middles[1].distance(Vec3::new(-0.75, 2.0, 0.0)) < 1e-5, "{middles:?}");
        // Half way to where they can't be seen any more, they are half as large.
        let sides = quads.iter().map(|quad| quad[1].position.x - quad[0].position.x).collect::<Vec<f32>>();
        assert!((sides[0] - 1.0).abs() < 1e-5 && (sides[1] - 0.4).abs() < 1e-5, "{sides:?}");
        // 0.8 of the way goes ahead. Its square times the half are 0.32.
        assert_eq!(quads[0][0].color, [82, 65, 0, 255]);
        assert_eq!(quads[1][0].color, [82, 24, 255, 255], "with the shift of the picture, and never over 1");
    }

    #[test]
    fn a_light_behind_the_camera_has_none() {
        let mut sun = sun();
        let light = Vec3::new(1.0, -80.0, 0.0);
        (0..60).for_each(|_| sun.step(light, Vec3::ZERO, || false));
        assert!(quads(&sun, light, 1.0).is_empty());
        assert_eq!(quads(&sun, -light, 0.5).len(), 2);
    }
}
