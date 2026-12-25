//! Pictures of made-up rooms and objects in the Classic look, on the software adapter with every check of Direct3D. A test
//! fails on any validation message.

#[expect(dead_code, reason = "not every test uses everything")]
mod common;

use common::model::{Sheet, model};
use common::{SIZE, Studio, camera, color, tga};
use ke_formats::ResRef;
use ke_frame::{AreaSettings, Fog, Instance, ObjectId, Place, Snapshot};
use ke_math::Vec3;

const MIDDLE: u32 = SIZE / 2;

fn name(name: &str) -> ResRef {
    ResRef::new(name).expect("short")
}

/// An area with one room, the model `room`.
fn in_room() -> Snapshot {
    Snapshot { area: AreaSettings { layout: name("area"), ..AreaSettings::default() }, ..Snapshot::default() }
}

fn layout() -> Vec<u8> {
    b"beginlayout\nroomcount 1\n room 10 20 0\ndonelayout\n".to_vec()
}

/// A picture of one colour.
fn plain(color: [u8; 4]) -> Vec<u8> {
    tga(4, 4, |_, _| color)
}

fn studio(test: &str, room: &[Sheet], pictures: &[(&str, Vec<u8>)]) -> Studio {
    let [mdl, mdx] = model(room);
    let mut files = vec![("area.lyt", layout()), ("room.mdl", mdl), ("room.mdx", mdx)];
    files.extend(pictures.iter().cloned());
    Studio::new(test, &files)
}

#[test]
fn a_room_shows_its_texture_under_its_lightmap() {
    let floor = Sheet { lightmap: "light", ..Sheet::floor("stone", Vec3::ZERO) };
    let halves = tga(4, 4, |x, _| if x < 2 { [200, 100, 40, 255] } else { [40, 200, 100, 255] });
    let mut studio = studio("a_room", &[floor], &[("stone.tga", halves), ("light.tga", plain([128, 255, 51, 255]))]);
    let above = camera(Vec3::new(10.0, 20.0, 2.0), Vec3::new(10.0, 20.0, 0.0));
    let picture = studio.picture(&in_room(), &in_room(), 1.0, above);
    // Seen from two metres above with 90 degrees, the floor covers the middle half.
    assert_eq!(color(&picture, MIDDLE - 20, MIDDLE), [100, 100, 8], "texture times lightmap, on the left");
    assert_eq!(color(&picture, MIDDLE + 20, MIDDLE), [20, 200, 20], "on the right");
    assert_eq!(color(&picture, MIDDLE - 34, MIDDLE), [0; 3], "nothing beside it");
    let below = camera(Vec3::new(10.0, 20.0, -2.0), Vec3::new(10.0, 20.0, 0.0));
    let picture = studio.picture(&in_room(), &in_room(), 1.0, below);
    assert_eq!(color(&picture, MIDDLE - 20, MIDDLE), [0; 3], "nothing from behind");
    studio.assert_clean();
}

#[test]
fn alpha_mixes_with_what_was_drawn_before() {
    let high = |texture, height| Sheet { glow: Vec3::ONE, ..Sheet::floor(texture, Vec3::new(0.0, 0.0, height)) };
    let half = Sheet { alpha: 0.5, ..high("red", 0.1) };
    let sheets = [high("blue", 0.0), half, high("glass", 0.2), high("holes", 0.3)];
    let holes = tga(4, 4, |x, _| if x < 2 { [0, 0, 0, 80] } else { [90, 90, 90, 100] });
    let pictures = [
        ("blue.tga", plain([0, 0, 200, 255])),
        ("red.tga", plain([200, 0, 0, 255])),
        ("glass.tga", plain([0, 100, 0, 51])),
        ("glass.txi", b"blending additive".to_vec()),
        ("holes.tga", holes),
        ("holes.txi", b"blending punchthrough".to_vec()),
    ];
    let mut studio = studio("alpha", &sheets, &pictures);
    let above = camera(Vec3::new(10.0, 20.0, 2.0), Vec3::new(10.0, 20.0, 0.0));
    let picture = studio.picture(&in_room(), &in_room(), 1.0, above);
    assert_eq!(
        color(&picture, MIDDLE - 16, MIDDLE),
        [100, 20, 100],
        "half of the red, and a fifth of the green on top"
    );
    assert_eq!(color(&picture, MIDDLE + 16, MIDDLE), [90; 3], "no mixing where alpha is over the limit");
    studio.assert_clean();
}

#[test]
fn fog_hides_what_is_far_along_the_line_of_sight() {
    let floor = Sheet { glow: Vec3::ONE, ..Sheet::floor("white", Vec3::ZERO) };
    let mut studio = studio("fog", &[floor], &[("white.tga", plain([255; 4]))]);
    let above = camera(Vec3::new(10.0, 20.0, 2.0), Vec3::new(10.0, 20.0, 0.0));
    let mut snapshot = in_room();
    snapshot.area.fog = Some(Fog { color: Vec3::new(0.2, 0.0, 0.0), near: 1.0, far: 5.0 });
    let picture = studio.picture(&snapshot, &snapshot, 1.0, above);
    let expected = [204, 191, 191];
    assert_eq!(color(&picture, MIDDLE, MIDDLE), expected, "a quarter of the way");
    assert_eq!(color(&picture, MIDDLE - 30, MIDDLE - 30), expected, "the same at the edge of the picture");
    assert_eq!(color(&picture, 2, 2), [51, 0, 0], "the background has the colour of the fog");
    studio.assert_clean();
}

#[test]
fn objects_move_between_two_steps() {
    let [mdl, mdx] = model(&[Sheet { glow: Vec3::ONE, ..Sheet::floor("white", Vec3::ZERO) }]);
    let files = [("thing.mdl", mdl), ("thing.mdx", mdx), ("white.tga", plain([255; 4]))];
    let mut studio = Studio::new("objects", &files);
    let at = |x| Snapshot {
        instances: vec![Instance {
            object: ObjectId::new(7),
            model: name("thing"),
            place: Place { position: Vec3::new(x, 0.0, 0.0), ..Place::default() },
            ..Instance::default()
        }],
        ..Snapshot::default()
    };
    let above = camera(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
    // A metre is an eighth of the picture's width.
    let left_edge = |picture: &ke_graph::Picture| (0..SIZE).find(|x| color(picture, *x, MIDDLE) != [0; 3]);
    let picture = studio.picture(&at(0.0), &at(1.0), 0.0, above);
    assert_eq!(left_edge(&picture), Some(MIDDLE - 16));
    let picture = studio.picture(&at(0.0), &at(1.0), 0.5, above);
    assert_eq!(left_edge(&picture), Some(MIDDLE - 8));
    let picture = studio.picture(&at(1.0), &at(1.0), 1.0, above);
    assert_eq!(left_edge(&picture), Some(MIDDLE));
    let picture = studio.picture(&at(1.0), &Snapshot::default(), 1.0, above);
    assert_eq!(left_edge(&picture), None, "it is gone");
    studio.assert_clean();
}
