//! Pictures of the Remaster's sky, on the software adapter with every check of Direct3D. A test fails on any validation
//! message.

#[expect(dead_code, reason = "not every test uses everything")]
mod common;

use common::model::{Sheet, model};
use common::{SIZE, Studio, camera, color, tga};
use ke_formats::ResRef;
use ke_frame::{AreaSettings, Camera, Snapshot};
use ke_math::{Vec2, Vec3};
use ke_render::Look;
use ke_render::sky::{Air, AreaSky, Planet, Star, SunPlace};

const MIDDLE: u32 = SIZE / 2;

/// An area under a sun that stands in the direction of X at this height.
fn under_a_sun(test: &str, height: f32) -> (Studio, Snapshot) {
    let [mdl, mdx] = model(&[Sheet::floor("stone", Vec3::ZERO)]);
    let layout = b"beginlayout\nroomcount 1\n room 0 0 0\ndonelayout\n".to_vec();
    let stone = tga(4, 4, |_, _| [120, 120, 120, 255]);
    let files = [("area.lyt", layout), ("room.mdl", mdl), ("room.mdx", mdx), ("stone.tga", stone)];
    let mut studio = Studio::new(test, &files);
    let sun = SunPlace { direction: 0.0, height };
    let area = AreaSky { planet: "here".to_owned(), sun: Some(sun), ..AreaSky::default() };
    // So wide that its middle is a few pixels of these small pictures.
    let star = Star { width: 4.0, ..Star::default() };
    let planet = Planet { suns: vec![star], air: Some(Air::default()), latitude: 10.0, ..Planet::default() };
    studio.add_content(&[("sky/area.json", area.to_text()), ("sky/planets/here.json", planet.to_text())]);
    studio.renderer.set_look(Look::Remaster).expect("the driver takes the shaders");
    let area = AreaSettings { layout: ResRef::new("area").expect("short"), ..AreaSettings::default() };
    (studio, Snapshot { area, ..Snapshot::default() })
}

/// From above the ground into a direction and a height, in degrees.
fn looking(direction: f32, height: f32) -> Camera {
    let (up, along) = height.to_radians().sin_cos();
    let eye = Vec3::new(0.0, 0.0, 2.0);
    camera(eye, eye + (Vec2::from_angle(direction.to_radians()) * along).extend(up))
}

#[test]
fn a_sun_is_white_in_a_blue_sky_and_its_glow_has_no_edge() {
    let (mut studio, snapshot) = under_a_sun("sky_noon", 50.0);
    let sun = studio.picture(&snapshot, &snapshot, 1.0, looking(0.0, 50.0));
    let middle = color(&sun, MIDDLE, MIDDLE);
    assert!(middle.iter().all(|part| *part > 245), "{middle:?}");
    // Outwards from the disc it only gets darker, bit by bit.
    let row: Vec<u8> = (MIDDLE + 10..SIZE).map(|x| color(&sun, x, MIDDLE)[0]).collect();
    assert!(row.windows(2).all(|pair| pair[1] <= pair[0].saturating_add(2)), "{row:?}");
    assert!(row.windows(2).all(|pair| pair[0].abs_diff(pair[1]) < 25), "{row:?}");
    let away = studio.picture(&snapshot, &snapshot, 1.0, looking(180.0, 50.0));
    let [red, _, blue] = color(&away, MIDDLE, MIDDLE);
    assert!(blue > red + 40 && blue < 220, "{red} {blue}");
    studio.assert_clean();
}

#[test]
fn the_sky_is_warm_beside_a_low_sun_and_blue_above_it() {
    let (mut studio, snapshot) = under_a_sun("sky_dusk", 3.0);
    let picture = studio.picture(&snapshot, &snapshot, 1.0, looking(0.0, 20.0));
    let low = studio.picture(&snapshot, &snapshot, 1.0, looking(0.0, 3.0));
    let [red, _, blue] = color(&low, MIDDLE + 24, MIDDLE + 2);
    assert!(red > blue, "the sky beside it is warm: {red} {blue}");
    let above = color(&picture, MIDDLE, 4);
    assert!(above[2] > above[0], "the sky high above it is blue: {above:?}");
    studio.assert_clean();
}
