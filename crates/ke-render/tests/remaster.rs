//! Pictures of made-up rooms in the Remaster look, on the software adapter with every check of Direct3D. A test fails on any
//! validation message.

#[expect(dead_code, reason = "not every test uses everything")]
mod common;

use common::model::{Sheet, model};
use common::{SIZE, Studio, camera, color, tga};
use ke_formats::ResRef;
use ke_frame::{AreaSettings, Fog, Instance, ObjectId, Place, Snapshot};
use ke_graph::Picture;
use ke_math::Vec3;
use ke_render::Look;

const MIDDLE: u32 = SIZE / 2;

fn name(name: &str) -> ResRef {
    ResRef::new(name).expect("short")
}

/// An area with one room, the model `room`.
fn in_room() -> Snapshot {
    Snapshot { area: AreaSettings { layout: name("area"), ..AreaSettings::default() }, ..Snapshot::default() }
}

/// A picture of one colour.
fn plain(color: [u8; 4]) -> Vec<u8> {
    tga(4, 4, |_, _| color)
}

/// The room in both looks, Classic first.
fn both_looks(studio: &mut Studio, snapshot: &Snapshot, camera: ke_frame::Camera) -> [Picture; 2] {
    [Look::Classic, Look::Remaster].map(|look| {
        studio.renderer.set_look(look).expect("the driver takes the shaders");
        studio.picture(snapshot, snapshot, 1.0, camera)
    })
}

fn studio(test: &str, room: &[Sheet], pictures: &[(&str, Vec<u8>)]) -> Studio {
    let [mdl, mdx] = model(room);
    let layout = b"beginlayout\nroomcount 1\n room 10 20 0\ndonelayout\n".to_vec();
    let mut files = vec![("area.lyt", layout), ("room.mdl", mdl), ("room.mdx", mdx)];
    files.extend(pictures.iter().cloned());
    Studio::new(test, &files)
}

fn assert_close(actual: [u8; 3], expected: [u8; 3], most: u8, what: &str) {
    let is_close = actual.iter().zip(expected).all(|(actual, expected)| actual.abs_diff(expected) <= most);
    assert!(is_close, "{what}: {actual:?} isn't within {most} of {expected:?}");
}

#[test]
fn a_rough_surface_under_a_lightmap_keeps_its_colours() {
    let floor = Sheet { lightmap: "light", ..Sheet::floor("stone", Vec3::ZERO) };
    let halves = tga(4, 4, |x, _| if x < 2 { [200, 100, 40, 255] } else { [40, 200, 100, 255] });
    let mut studio =
        studio("remaster_room", &[floor], &[("stone.tga", halves), ("light.tga", plain([128, 255, 151, 255]))]);
    let above = camera(Vec3::new(10.0, 20.0, 2.0), Vec3::new(10.0, 20.0, 0.0));
    let [classic, remaster] = both_looks(&mut studio, &in_room(), above);
    for (x, place) in [(MIDDLE - 20, "on the left"), (MIDDLE + 20, "on the right"), (MIDDLE - 34, "beside it")] {
        assert_close(color(&remaster, x, MIDDLE), color(&classic, x, MIDDLE), 4, place);
    }
    studio.assert_clean();
}

#[test]
fn black_stays_black_in_full_light() {
    let floor = Sheet { lightmap: "light", ..Sheet::floor("black", Vec3::ZERO) };
    let pictures = [("black.tga", plain([0, 0, 0, 255])), ("light.tga", plain([255; 4]))];
    let mut studio = studio("remaster_black", &[floor], &pictures);
    let along = camera(Vec3::new(10.0, 18.5, 0.4), Vec3::new(10.0, 20.0, 0.0));
    let [_, remaster] = both_looks(&mut studio, &in_room(), along);
    assert_eq!(color(&remaster, MIDDLE, MIDDLE), [0; 3]);
    studio.assert_clean();
}

#[test]
fn fog_covers_dark_and_bright_things_as_in_classic() {
    let half = |texture, x| Sheet { glow: Vec3::ONE, ..Sheet::floor(texture, Vec3::new(x, 0.0, 0.0)) };
    let pictures = [("dark.tga", plain([10, 10, 10, 255])), ("bright.tga", plain([250; 4]))];
    let mut studio = studio("remaster_fog", &[half("dark", -1.0), half("bright", 1.0)], &pictures);
    let above = camera(Vec3::new(10.0, 20.0, 2.0), Vec3::new(10.0, 20.0, 0.0));
    for (fog, x, what) in [
        (Vec3::splat(0.8), MIDDLE - 20, "bright fog before a dark thing"),
        (Vec3::splat(0.8), MIDDLE + 20, "bright fog before a bright thing"),
        (Vec3::splat(0.02), MIDDLE + 20, "dark fog before a bright thing"),
    ] {
        let mut snapshot = in_room();
        snapshot.area.fog = Some(Fog { color: fog, near: 0.0, far: 5.0 });
        let [classic, remaster] = both_looks(&mut studio, &snapshot, above);
        assert_close(color(&remaster, x, MIDDLE), color(&classic, x, MIDDLE), 14, what);
    }
    studio.assert_clean();
}

/// A number of 16 bits, as Direct3D stores it.
fn half(bytes: &[u8]) -> f32 {
    let bits = u32::from(u16::from_le_bytes([bytes[0], bytes[1]]));
    let (exponent, fraction) = (bits >> 10 & 31, (bits & 1023) as f32 / 1024.0);
    let size =
        if exponent == 0 { fraction * 2_f32.powi(-14) } else { (1.0 + fraction) * 2_f32.powi(exponent as i32 - 15) };
    if bits >> 15 == 0 { size } else { -size }
}

/// How far a pixel has moved since the last frame, in pixels to the right and down.
fn motion(picture: &Picture, x: u32, y: u32) -> [f32; 2] {
    let texel = picture.texel(x, y);
    [half(texel), half(&texel[2..])].map(|share| share * SIZE as f32)
}

#[test]
fn motion_says_how_far_things_and_the_camera_have_moved() {
    let [mdl, mdx] = model(&[Sheet::floor("white", Vec3::ZERO)]);
    let files = [("thing.mdl", mdl), ("thing.mdx", mdx), ("white.tga", plain([255; 4]))];
    let mut studio = Studio::new("remaster_motion", &files);
    studio.renderer.set_look(Look::Remaster).expect("the driver takes the shaders");
    let at = |x| Snapshot {
        instances: vec![Instance {
            object: ObjectId::new(7),
            model: name("thing"),
            place: Place { position: Vec3::new(x, 0.0, 0.0), ..Place::default() },
            ..Instance::default()
        }],
        ..Snapshot::default()
    };
    // From four metres above with 90 degrees, a metre is an eighth of the picture.
    let above = |x| camera(Vec3::new(x, 0.0, 4.0), Vec3::new(x, 0.0, 0.0));
    studio.picture(&at(0.0), &at(0.0), 1.0, above(0.0));
    let close = |[x, y]: [f32; 2], right: f32| (x - right).abs() < 0.1 && y.abs() < 0.1;
    let still = studio.buffer("motion", &at(0.0), above(0.0));
    assert!(close(motion(&still, MIDDLE, MIDDLE), 0.0), "{:?}", motion(&still, MIDDLE, MIDDLE));
    let thing = studio.buffer("motion", &at(0.25), above(0.0));
    assert!(close(motion(&thing, MIDDLE, MIDDLE), 4.0), "{:?}", motion(&thing, MIDDLE, MIDDLE));
    let follow = studio.buffer("motion", &at(0.25), above(0.5));
    assert!(close(motion(&follow, MIDDLE, MIDDLE), -8.0), "{:?}", motion(&follow, MIDDLE, MIDDLE));
    let jump = studio.buffer("motion", &at(0.25), above(0.5 + 2.5));
    assert!(close(motion(&jump, 24, MIDDLE), 0.0), "a camera that jumps moves nothing");
    studio.assert_clean();
}
