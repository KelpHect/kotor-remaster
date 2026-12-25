//! Pictures of made-up water in the Remaster look, on the software adapter. A test fails on any validation message.

#[expect(dead_code, reason = "not every test uses everything")]
mod common;

use common::model::{Sheet, model};
use common::{SIZE, Studio, camera, color, tga};
use ke_formats::ResRef;
use ke_frame::{AreaSettings, Camera, Snapshot};
use ke_gpu::Validation;
use ke_graph::Picture;
use ke_math::Vec3;
use ke_render::Look;

const MIDDLE: u32 = SIZE / 2;

/// The area with this layout. Its only room stands at the origin.
fn area(layout: &str) -> Snapshot {
    let area = AreaSettings { layout: ResRef::new(layout).expect("short"), ..AreaSettings::default() };
    Snapshot { area, ..Snapshot::default() }
}

/// A studio with areas of one room each.
fn studio(validation: Validation, test: &str, rooms: &[(&str, Vec<Sheet>)]) -> Studio {
    let plain = |color: [u8; 4]| tga(4, 4, |_, _| color);
    let names: Vec<[String; 3]> = rooms
        .iter()
        .map(|(name, _)| [format!("{name}.lyt"), format!("{name}_r.mdl"), format!("{name}_r.mdx")])
        .collect();
    let mut files = vec![
        ("sand.tga", plain([120, 110, 90, 255])),
        ("red.tga", plain([255, 0, 0, 255])),
        // Its name makes a level sheet with it water.
        ("water.tga", plain([20, 40, 60, 255])),
    ];
    for ((name, sheets), [layout, mdl, mdx]) in rooms.iter().zip(&names) {
        let text = format!("beginlayout\nroomcount 1\n {name}_r 0 0 0\ndonelayout\n");
        let [model, vertices] = model(sheets);
        files.extend([(layout.as_str(), text.into_bytes()), (mdl.as_str(), model), (mdx.as_str(), vertices)]);
    }
    let mut studio = Studio::with(validation, test, &files);
    studio.renderer.set_look(Look::Remaster).expect("the driver takes the shaders");
    studio
}

/// A sheet that shines by itself, so that the light of the room doesn't matter.
fn shining(texture: &'static str, corners: [Vec3; 4]) -> Sheet {
    Sheet { corners, glow: Vec3::ONE, ..Sheet::floor(texture, Vec3::ZERO) }
}

/// A level square around the origin.
fn level(texture: &'static str, half: f32, height: f32) -> Sheet {
    let corners = [(-half, -half), (half, -half), (half, half), (-half, half)];
    shining(texture, corners.map(|(x, y)| Vec3::new(x, y, height)))
}

/// A red wall that faces the camera and stands in the middle, on ground that lies a metre below the water.
fn pillar() -> Sheet {
    let corners = [(-0.5, -1.0), (0.5, -1.0), (0.5, 2.0), (-0.5, 2.0)];
    shining("red", corners.map(|(x, z)| Vec3::new(x, 0.0, z)))
}

/// The place on the plane at this height that a pixel shows, with a camera that opens 90 degrees.
fn place_on(plane: f32, camera: &Camera, x: f32, y: f32) -> Vec3 {
    let right = camera.forward.cross(camera.up).normalize();
    let up = right.cross(camera.forward);
    let half = SIZE as f32 * 0.5;
    let way = camera.forward + right * ((x + 0.5) / half - 1.0) + up * (1.0 - (y + 0.5) / half);
    camera.eye + way * ((plane - camera.eye.z) / way.z)
}

/// The place in the picture that shows a point.
fn pixel_of(place: Vec3, camera: &Camera) -> [f32; 2] {
    let right = camera.forward.cross(camera.up).normalize();
    let up = right.cross(camera.forward);
    let way = place - camera.eye;
    let scale = SIZE as f32 * 0.5 / way.dot(camera.forward);
    [SIZE as f32 * 0.5 + way.dot(right) * scale, SIZE as f32 * 0.5 - way.dot(up) * scale]
}

/// How far a pixel has moved since the last frame, in pixels to the right and down.
fn motion(picture: &Picture, x: u32, y: u32) -> [f32; 2] {
    // A number of 16 bits, as Direct3D stores it.
    let half = |bytes: &[u8]| {
        let bits = u32::from(u16::from_le_bytes([bytes[0], bytes[1]]));
        let (exponent, fraction) = (bits >> 10 & 31, (bits & 1023) as f32 / 1024.0);
        let size = if exponent == 0 {
            fraction * 2_f32.powi(-14)
        } else {
            (1.0 + fraction) * 2_f32.powi(exponent as i32 - 15)
        };
        if bits >> 15 == 0 { size } else { -size }
    };
    let texel = picture.texel(x, y);
    [half(texel), half(&texel[2..])].map(|share| share * SIZE as f32)
}

fn apart(a: [u8; 3], b: [u8; 3]) -> u32 {
    a.iter().zip(b).map(|(a, b)| u32::from(a.abs_diff(b))).sum()
}

#[test]
fn water_fills_its_basin_mirrors_moves_and_dims() {
    let ground = || level("sand", 14.0, -1.0);
    let water = || level("water", 5.0, 0.0);
    let rooms = [
        ("full", vec![ground(), pillar(), water()]),
        ("dry", vec![ground(), pillar()]),
        ("open", vec![ground(), water()]),
    ];
    let mut studio = studio(Validation::Calls, "water_basin", &rooms);
    let view = camera(Vec3::new(0.0, -4.0, 2.0), Vec3::new(0.0, 0.0, 0.5));
    let [full, dry, open] = ["full", "dry", "open"].map(|name| studio.picture(&area(name), &area(name), 1.0, view));

    let differs = |x, y| apart(color(&full, x, y), color(&dry, x, y));
    assert!(differs(MIDDLE, MIDDLE) < 12, "it is behind the pillar");
    let place = place_on(0.0, &view, 100.0, 100.0);
    assert!(place.x.abs().max(place.y.abs()) < 5.0, "{place:?}");
    assert!(differs(100, 100) > 20, "there is water");
    // The way to this place passes a metre beside the edge of the water.
    let [x, y] = pixel_of(Vec3::new(9.0, 6.0, -1.0), &view).map(|along| along as u32);
    let [there, without] = [&full, &dry].map(|picture| color(picture, x, y));
    assert!(apart(there, without) < 12, "there is none beside the basin: {there:?}, {without:?}");

    // Below the foot of the pillar one sees its mirror image.
    let [with, without] = [&full, &open].map(|picture| color(picture, MIDDLE, 82).map(i32::from));
    let more = [0, 1, 2].map(|part: usize| with[part] - without[part]);
    assert!(more[0] > 8 && more[0] > more[2] + 5, "{with:?}, without a pillar {without:?}");

    // The surface moves in the picture as a plane at its height.
    let aside = camera(Vec3::new(0.4, -4.0, 2.0), Vec3::new(0.4, 0.0, 0.5));
    studio.picture(&area("full"), &area("full"), 1.0, view);
    let moved = studio.buffer("motion", &area("full"), aside);
    let before = pixel_of(place_on(0.0, &aside, 30.0, 100.0), &view);
    let [right, down] = motion(&moved, 30, 100);
    let expected = [30.5 - before[0], 100.5 - before[1]];
    let is_close = (right - expected[0]).abs() < 0.5 && (down - expected[1]).abs() < 0.5;
    assert!(is_close, "{right}, {down} instead of {expected:?}");

    // Below the surface everything loses its red first.
    let under = camera(Vec3::new(0.0, -4.0, -0.4), Vec3::new(0.0, 0.0, -0.4));
    let [wet, dry] = ["full", "dry"].map(|name| {
        let picture = studio.picture(&area(name), &area(name), 1.0, under);
        u32::from(color(&picture, MIDDLE, MIDDLE + 6)[0])
    });
    assert!(wet > 0 && wet * 10 < dry * 9, "{wet} of {dry}");
    studio.assert_clean();
}

#[test]
fn a_sea_washes_a_beach_and_reaches_the_horizon() {
    // The ground falls from 2 m above the sea to 2 m below it.
    let corners = [(-30.0, 40.0, -2.0), (-30.0, -40.0, 2.0), (30.0, -40.0, 2.0), (30.0, 40.0, -2.0)];
    let beach = shining("sand", corners.map(|(x, y, z)| Vec3::new(x, y, z)));
    let rooms = [("full", vec![beach, level("water", 200.0, 0.0)]), ("dry", vec![beach])];
    let mut studio = studio(Validation::Calls, "water_beach", &rooms);
    let view = camera(Vec3::new(0.0, -12.0, 3.0), Vec3::new(0.0, 0.0, 1.0));
    let [full, dry] = ["full", "dry"].map(|name| studio.picture(&area(name), &area(name), 1.0, view));

    let at = |place: Vec3| {
        let [x, y] = pixel_of(place, &view).map(|along| along as u32);
        [color(&full, x, y), color(&dry, x, y)]
    };
    let [land, without] = at(Vec3::new(1.0, -7.0, 0.35));
    assert!(apart(land, without) < 12, "the beach is dry 0.35 m above the sea: {land:?}, {without:?}");
    let [sea, without] = at(Vec3::new(1.0, 14.0, 0.0));
    assert!(apart(sea, without) > 20, "{sea:?}, {without:?}");
    // The sheet of the original ends 200 m away. Depth is 0 where nothing is.
    let view = camera(Vec3::new(0.0, -12.0, 12.0), Vec3::new(0.0, 60.0, 0.0));
    let [x, y] = pixel_of(Vec3::new(0.0, 350.0, 0.0), &view).map(|along| along as u32);
    let [sea, nothing] = ["full", "dry"].map(|name| {
        studio.picture(&area(name), &area(name), 1.0, view);
        let depth = studio.buffer("depth", &area(name), view);
        f32::from_le_bytes(depth.texel(x, y).try_into().expect("a number"))
    });
    assert!(sea > 0.0 && nothing == 0.0, "the sea goes on: {sea}, {nothing}");
    studio.assert_clean();
}

#[test]
fn every_shader_of_the_water_reads_and_writes_what_it_may() {
    // Water that stands and runs is a waterfall.
    let corners = [(-1.0, 0.0), (1.0, 0.0), (1.0, 1.5), (-1.0, 1.5)].map(|(x, z)| Vec3::new(x, 0.5, z));
    let fall = Sheet { scroll: [0.0, 0.1], ..shining("water", corners) };
    let room = vec![level("sand", 5.5, -1.0), level("water", 5.0, 0.0), fall];
    let mut studio = studio(Validation::CallsAndShaders, "water_checks", &[("full", room)]);
    for height in [2.0, -0.4] {
        let view = camera(Vec3::new(0.0, -4.0, height), Vec3::new(0.0, 0.0, 0.0));
        studio.picture(&area("full"), &area("full"), 1.0, view);
    }
    studio.assert_clean();
}
