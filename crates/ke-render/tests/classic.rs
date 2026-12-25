//! Pictures of made-up rooms and objects in the Classic look, on the software adapter with every check of Direct3D. A test
//! fails on any validation message.

#[expect(dead_code, reason = "not every test uses everything")]
mod common;

use common::model::{Sheet, model};
use common::{SIZE, Studio, camera, color, tga};
use ke_formats::ResRef;
use ke_frame::{AreaSettings, Attachment, Fog, Instance, ObjectId, Place, Snapshot};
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

#[test]
fn the_sky_lights_rooms_and_objects_from_its_side_and_from_all_sides() {
    let [thing_mdl, thing_mdx] = model(&[Sheet::floor("white", Vec3::ZERO)]);
    let things = [("thing.mdl", thing_mdl), ("thing.mdx", thing_mdx), ("white.tga", plain([255; 4]))];
    let mut studio = studio("sky", &[Sheet::floor("white", Vec3::ZERO)], &things);
    let mut snapshot = in_room();
    snapshot.area.ambient = Vec3::new(0.0, 0.0, 0.25);
    snapshot.area.sun = Vec3::new(0.5, 0.0, 0.0);
    snapshot.area.sun_ambient = Vec3::new(0.0, 0.5, 0.0);
    snapshot.instances.push(Instance {
        object: ObjectId::new(7),
        model: name("thing"),
        place: Place { position: Vec3::new(12.0, 20.0, 0.0), ..Place::default() },
        tint: Vec3::new(0.5, 1.0, 1.0),
        ..Instance::default()
    });
    let above = camera(Vec3::new(11.0, 20.0, 4.0), Vec3::new(11.0, 20.0, 0.0));
    let picture = studio.picture(&snapshot, &snapshot, 1.0, above);
    // The sun stands at (4000, 4500, 7000) and has lost 4 % of its light on the way, and a floor sees it from the side.
    assert_eq!(color(&picture, MIDDLE - 12, MIDDLE), [93, 123, 0], "the light for objects doesn't reach the room");
    assert_eq!(color(&picture, MIDDLE + 12, MIDDLE), [47, 123, 64], "the tint only counts under lamps");
    studio.assert_clean();
}

#[test]
fn rooms_that_cannot_be_seen_from_the_players_room_are_hidden() {
    let [mdl, mdx] = model(&[Sheet { glow: Vec3::ONE, ..Sheet::floor("white", Vec3::ZERO) }]);
    let layout = b"beginlayout\nroomcount 3\n left 0 0 0\n middle 2 0 0\n right 4 0 0\ndonelayout\n".to_vec();
    let mut files = vec![("area.lyt", layout), ("area.vis", b"left 1\n middle\nright 1\n middle\n".to_vec())];
    files.push(("white.tga", plain([255; 4])));
    for file in ["left.mdl", "middle.mdl", "right.mdl", "thing.mdl"] {
        files.push((file, mdl.clone()));
    }
    for file in ["left.mdx", "middle.mdx", "right.mdx", "thing.mdx"] {
        files.push((file, mdx.clone()));
    }
    let mut studio = Studio::new("hidden", &files);
    let above = camera(Vec3::new(2.0, 0.0, 4.0), Vec3::new(2.0, 0.0, 0.0));
    let mut shown = |room: &str, thing_at: f32| {
        let place = Place { position: Vec3::new(thing_at, 2.0, 0.0), ..Place::default() };
        let mut snapshot = Snapshot { room: name(room), ..in_room() };
        let thing = Instance { object: ObjectId::new(7), model: name("thing"), place, ..Instance::default() };
        snapshot.instances.push(thing);
        let picture = studio.picture(&snapshot, &snapshot, 1.0, above);
        [MIDDLE - 32, MIDDLE, MIDDLE + 32].map(|x| color(&picture, x, MIDDLE) != [0; 3])
    };
    assert_eq!(shown("left", 0.0), [true, true, false]);
    assert_eq!(shown("middle", 0.0), [true; 3]);
    assert_eq!(shown("right", 0.0), [false, true, true]);
    assert_eq!(shown("", 0.0), [true; 3], "nobody knows the room");
    studio.assert_clean();
}

#[test]
fn what_is_in_a_hidden_room_is_hidden_with_it() {
    let sheet = |position| model(&[Sheet { glow: Vec3::ONE, ..Sheet::floor("white", position) }]);
    let ([room_mdl, room_mdx], [mdl, mdx]) = (sheet(Vec3::ZERO), sheet(Vec3::new(0.0, 0.0, 1.0)));
    let layout = b"beginlayout\nroomcount 2\n near 0 0 0\n far 90 0 0\ndonelayout\n".to_vec();
    let files = [
        ("area.lyt", layout),
        ("area.vis", b"far 1\n other\nnear 1\n near\n".to_vec()),
        ("near.mdl", room_mdl.clone()),
        ("near.mdx", room_mdx.clone()),
        ("far.mdl", room_mdl),
        ("far.mdx", room_mdx),
        ("thing.mdl", mdl),
        ("thing.mdx", mdx),
        ("white.tga", plain([255; 4])),
    ];
    let mut studio = Studio::new("hidden_thing", &files);
    let mut is_shown = |x: f32| {
        let place = Place { position: Vec3::new(x, 0.0, 0.0), ..Place::default() };
        let mut snapshot = Snapshot { room: name("near"), ..in_room() };
        let thing = Instance { object: ObjectId::new(7), model: name("thing"), place, ..Instance::default() };
        snapshot.instances.push(thing);
        let above = camera(Vec3::new(x, 0.0, 4.0), Vec3::new(x, 0.0, 0.0));
        color(&studio.picture(&snapshot, &snapshot, 1.0, above), MIDDLE, MIDDLE) != [0; 3]
    };
    assert!(is_shown(0.0));
    assert!(!is_shown(90.0), "the other room can't be seen from here");
    assert!(is_shown(45.0), "it is in no room");
    studio.assert_clean();
}

#[test]
fn things_hang_on_the_nodes_of_others() {
    let sheet = |texture, position| model(&[Sheet { glow: Vec3::ONE, ..Sheet::floor(texture, position) }]);
    let [tray_mdl, tray_mdx] = sheet("gray", Vec3::new(1.0, 0.0, 0.0));
    let [cup_mdl, cup_mdx] = sheet("white", Vec3::new(0.0, 1.0, 0.5));
    let files = [
        ("tray.mdl", tray_mdl),
        ("tray.mdx", tray_mdx),
        ("cup.mdl", cup_mdl),
        ("cup.mdx", cup_mdx),
        ("gray.tga", plain([100, 100, 100, 255])),
        ("white.tga", plain([255; 4])),
        ("blue.tga", plain([0, 0, 255, 255])),
    ];
    let mut studio = Studio::new("hanging", &files);
    let quarter = ke_math::Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let mut colors = |node, texture: Option<&str>| {
        let cup = Attachment { model: name("cup"), node, texture: texture.map(name), ..Attachment::default() };
        let snapshot = Snapshot {
            instances: vec![Instance {
                object: ObjectId::new(7),
                model: name("tray"),
                place: Place { position: Vec3::ZERO, turn: quarter },
                attachments: vec![cup],
                ..Instance::default()
            }],
            ..Snapshot::default()
        };
        let above = camera(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
        let picture = studio.picture(&snapshot, &snapshot, 1.0, above);
        // The tray lies north of the middle, and the cup a metre west of that.
        [MIDDLE + 8, MIDDLE - 8].map(|x| color(&picture, x, MIDDLE - 16)[0..3].to_vec())
    };
    assert_eq!(colors("node1", None), [[100; 3], [255; 3]]);
    assert_eq!(colors("node1", Some("blue")), [vec![100; 3], vec![0, 0, 255]]);
    assert_eq!(colors("elsewhere", None), [[100; 3], [100; 3]], "without the node it isn't there");
    studio.assert_clean();
}
