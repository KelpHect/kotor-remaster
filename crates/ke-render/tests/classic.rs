//! Pictures of made-up rooms and objects in the Classic look, on the software adapter with every check of Direct3D. A test
//! fails on any validation message.

#[expect(dead_code, reason = "not every test uses everything")]
mod common;

use common::model::{Lamp, Sheet, Skin, cloth, model, model_with, placeable, skin};
use common::{SIZE, Studio, camera, color, tga};
use ke_formats::ResRef;
use ke_frame::{AreaSettings, Attachment, DrawList, Fog, Instance, ObjectId, Place, Snapshot, VideoEffect};
use ke_graph::Contents;
use ke_math::{Segment, Vec3};
use ke_render::Shot;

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
fn a_line_meets_things_and_the_camera_only_stops_at_some() {
    let sheets = [Sheet::floor("white", Vec3::ZERO)];
    let ([door, door_mdx], [seat, seat_mdx]) = (model(&sheets), placeable(&sheets));
    let files = [
        ("door.mdl", door),
        ("door.mdx", door_mdx),
        ("seat.mdl", seat),
        ("seat.mdx", seat_mdx),
        ("white.tga", plain([255; 4])),
    ];
    let mut studio = Studio::new("lines", &files);
    let thing = |number: u32, model: &str, height: f32| Instance {
        object: ObjectId::new(number),
        model: name(model),
        place: Place { position: Vec3::Z * height, ..Place::default() },
        ..Instance::default()
    };
    let snapshot = Snapshot { instances: vec![thing(1, "door", 1.0), thing(2, "seat", 2.0)], ..Snapshot::default() };
    let above = camera(Vec3::Z * 5.0, Vec3::ZERO);
    let down = Segment { from: Vec3::Z * 4.0, to: Vec3::Z * -4.0 };
    studio.picture(&snapshot, &snapshot, 1.0, above);
    assert_eq!(studio.renderer.object_at(down, ObjectId::INVALID), None, "their triangles are asked for now");
    studio.picture(&snapshot, &snapshot, 1.0, above);
    assert_eq!(studio.renderer.object_at(down, ObjectId::INVALID), Some(ObjectId::new(2)));
    assert_eq!(studio.renderer.object_at(down, ObjectId::new(2)), Some(ObjectId::new(1)));
    assert_eq!(studio.renderer.end(down), Some(Vec3::Z), "through the seat to the door");
    assert_eq!(studio.renderer.end(Segment { from: down.to, to: down.from }), None, "from behind");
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
    let mut large = at(0.0);
    (large.instances[0].scale, large.instances[0].glow) = (3.0, Vec3::splat(-0.5));
    let picture = studio.picture(&at(0.0), &large, 0.5, above);
    assert_eq!(left_edge(&picture), Some(MIDDLE - 32), "it is twice as large on its way to three times");
    assert_eq!(color(&picture, MIDDLE, MIDDLE), [191; 3], "and gives off a quarter less light");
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

/// A cube map with six plain sides, in the order +X, -X, +Y, -Y, +Z, -Z, as a TPC file.
fn cube(sides: [[u8; 4]; 6]) -> Vec<u8> {
    let mut file = vec![0; 128];
    // Four pixels wide and six times as high, red, green, blue and alpha, with one level.
    file[8..14].copy_from_slice(&[4, 0, 24, 0, 4, 1]);
    file.extend(sides.iter().flat_map(|color| color.repeat(16)));
    file.extend(b"cube 1");
    file
}

const SIDES: [[u8; 4]; 6] =
    [[200, 0, 0, 255], [0, 200, 0, 255], [0, 0, 200, 255], [200, 200, 0, 255], [0, 200, 200, 255], [200, 0, 200, 255]];

#[test]
fn surfaces_reflect_their_surroundings_where_alpha_is_low() {
    let bright = |texture, position| Sheet { glow: Vec3::splat(0.5), ..Sheet::floor(texture, position) };
    let baked = Sheet { lightmap: "light", ..bright("shiny", Vec3::new(2.0, 0.0, 0.0)) };
    let pictures = [
        ("shiny.tga", tga(4, 4, |x, _| if x < 2 { [100, 100, 100, 0] } else { [100, 100, 100, 153] })),
        ("shiny.txi", b"envmaptexture default".to_vec()),
        ("light.tga", plain([51, 51, 51, 255])),
        ("sky.tpc", cube(SIDES)),
    ];
    let mut studio = studio("shiny", &[bright("shiny", Vec3::ZERO), baked], &pictures);
    let mut snapshot = in_room();
    snapshot.area.surroundings = name("sky");
    let above = camera(Vec3::new(11.0, 20.0, 4.0), Vec3::new(11.0, 20.0, 0.0));
    let picture = studio.picture(&snapshot, &snapshot, 1.0, above);
    // Seen from above a floor reflects the top. A metre is 16 pixels wide.
    let at = |metres: f32| color(&picture, (64.0 + metres * 16.0) as u32, MIDDLE);
    assert_eq!(at(-1.5), [0, 100, 100], "the reflection alone, under the light");
    assert_eq!(
        at(-0.5),
        [30, 70, 70],
        "the texture lies over it: 0.6 of it, 0.4 of the reflection, under half the light"
    );
    assert_eq!(at(0.5), [20, 220, 220], "a lightmap only darkens the texture");
    assert_eq!(at(1.5), [20, 100, 100]);
    studio.assert_clean();
}

#[test]
fn glass_adds_its_reflection_to_what_is_behind_it() {
    let bright = |texture, height| Sheet { glow: Vec3::ONE, ..Sheet::floor(texture, Vec3::new(0.0, 0.0, height)) };
    let pictures = [
        ("floor.tga", plain([100, 0, 0, 255])),
        ("glass.tga", plain([0; 4])),
        ("glass.txi", b"blending additive\r\nenvmaptexture sky".to_vec()),
        ("sky.tpc", cube(SIDES)),
    ];
    let mut studio = studio("glass", &[bright("floor", 0.0), bright("glass", 1.0)], &pictures);
    let above = camera(Vec3::new(10.0, 20.0, 4.0), Vec3::new(10.0, 20.0, 0.0));
    let picture = studio.picture(&in_room(), &in_room(), 1.0, above);
    assert_eq!(color(&picture, MIDDLE, MIDDLE), [100, 200, 200], "the floor, and the top of the cube over it");
    studio.assert_clean();
}

#[test]
fn the_sides_of_a_reflected_cube_are_where_they_belong() {
    // A mirror that leans by 45 degrees reflects what comes from the side straight up.
    let turn = |way: Vec3| {
        let across = way.cross(Vec3::Z);
        let corner = |x: f32, y: f32| across * x + (way - Vec3::Z) * y * std::f32::consts::FRAC_1_SQRT_2;
        [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)]
    };
    let ways = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y];
    let mirror = |(number, way): (usize, Vec3)| Sheet {
        corners: turn(way),
        glow: Vec3::ONE,
        ..Sheet::floor("mirror", Vec3::new(number as f32 * 2.5 - 3.75, 0.0, 0.0))
    };
    let mirrors: Vec<Sheet> = ways.into_iter().enumerate().map(mirror).collect();
    let pictures =
        [("mirror.tga", plain([0; 4])), ("mirror.txi", b"envmaptexture sky".to_vec()), ("sky.tpc", cube(SIDES))];
    let mut studio = studio("cube", &mirrors, &pictures);
    let seen = std::array::from_fn(|number| {
        let at = Vec3::new(10.0 + number as f32 * 2.5 - 3.75, 20.0, 0.0);
        let picture = studio.picture(&in_room(), &in_room(), 1.0, camera(at + Vec3::Z * 3.0, at));
        color(&picture, MIDDLE, MIDDLE)
    });
    let expected: [[u8; 3]; 4] = std::array::from_fn(|side| [SIDES[side][0], SIDES[side][1], SIDES[side][2]]);
    assert_eq!(seen, expected);
    studio.assert_clean();
}

#[test]
fn objects_reflect_what_the_game_says_on_all_of_their_surface() {
    let [mdl, mdx] = model(&[Sheet { glow: Vec3::ONE, ..Sheet::floor("armor", Vec3::ZERO) }]);
    let files = [
        ("thing.mdl", mdl),
        ("thing.mdx", mdx),
        ("armor.tga", plain([100, 100, 100, 51])),
        ("ball.tga", tga(8, 8, |x, y| [x * 30, y * 30, 0, 255])),
        ("sky.tpc", cube(SIDES)),
    ];
    let mut studio = Studio::new("armor", &files);
    let mut middle = |environment: Option<&str>, opacity| {
        let thing = Instance {
            object: ObjectId::new(7),
            model: name("thing"),
            environment: environment.map(name),
            opacity,
            ..Instance::default()
        };
        let snapshot = Snapshot { instances: vec![thing], ..Snapshot::default() };
        let above = camera(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
        color(&studio.picture(&snapshot, &snapshot, 1.0, above), MIDDLE, MIDDLE)
    };
    assert_eq!(middle(None, 1.0), [20; 3], "its alpha lets the background through");
    assert_eq!(middle(Some("sky"), 1.0), [20, 180, 180], "its alpha shows the reflection");
    assert_eq!(middle(Some("sky"), 0.5), [10, 100, 100], "a fading one hides less");
    let [red, green, blue] = middle(Some("ball"), 1.0);
    assert!((100..=112).contains(&red) && (100..=112).contains(&green) && blue == 20, "{red} {green} {blue}");
    studio.assert_clean();
}

#[test]
fn animations_show_one_picture_after_the_other() {
    let floor = Sheet { glow: Vec3::ONE, ..Sheet::floor("film", Vec3::ZERO) };
    let film = tga(4, 2, |x, _| if x < 2 { [250, 0, 0, 255] } else { [0, 0, 250, 255] });
    let settings = b"proceduretype cycle\nnumx 2\nnumy 1\nfps 15\ndefaultwidth 2\ndefaultheight 2".to_vec();
    let mut studio = studio("film", &[floor], &[("film.tga", film), ("film.txi", settings)]);
    let above = camera(Vec3::new(10.0, 20.0, 2.0), Vec3::new(10.0, 20.0, 0.0));
    let shown = [0, 3, 4, 7, 8].map(|step| {
        let snapshot = Snapshot { step, ..in_room() };
        color(&studio.picture(&snapshot, &snapshot, 1.0, above), MIDDLE, MIDDLE)
    });
    let [red, blue] = [[250, 0, 0], [0, 0, 250]];
    assert_eq!(shown, [red, red, blue, blue, red], "four steps for each");
    studio.assert_clean();
}

#[test]
fn rooms_draw_what_lets_light_through_after_what_does_not() {
    let sheet =
        |texture, height| model(&[Sheet { glow: Vec3::ONE, ..Sheet::floor(texture, Vec3::new(0.0, 0.0, height)) }]);
    let ([glass_mdl, glass_mdx], [wall_mdl, wall_mdx]) = (sheet("glass", 0.5), sheet("wall", 0.0));
    let files = [
        // The texture of the glass is made first, because its room is the first one.
        ("area.lyt", b"beginlayout\nroomcount 2\n front 0 0 0\n back 0 0 0\ndonelayout\n".to_vec()),
        ("front.mdl", glass_mdl),
        ("front.mdx", glass_mdx),
        ("back.mdl", wall_mdl),
        ("back.mdx", wall_mdx),
        ("glass.tga", plain([200, 0, 0, 128])),
        ("wall.tga", plain([0, 0, 200, 255])),
    ];
    let mut studio = Studio::new("order", &files);
    let above = camera(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
    let picture = studio.picture(&in_room(), &in_room(), 1.0, above);
    assert_eq!(color(&picture, MIDDLE, MIDDLE), [100, 0, 100], "the wall is seen through the glass");
    studio.assert_clean();
}

#[test]
fn skins_follow_their_bones() {
    // The left bone is where it was, the right one a metre higher. The corners go round from the one at the lower left.
    let bones = Skin { bones: [Vec3::ZERO, Vec3::Z], weights: [[1.0, 0.0], [0.0, 1.0], [0.5, 0.5], [1.0, 0.0]] };
    let [mdl, mdx] = skin(&Sheet { glow: Vec3::ONE, ..Sheet::floor("white", Vec3::ZERO) }, &bones);
    let mut studio = Studio::new("skin", &[("thing.mdl", mdl), ("thing.mdx", mdx), ("white.tga", plain([255; 4]))]);
    let snapshot = Snapshot {
        instances: vec![Instance { object: ObjectId::new(7), model: name("thing"), ..Instance::default() }],
        ..Snapshot::default()
    };
    let picture = studio.picture(&snapshot, &snapshot, 1.0, camera(Vec3::new(0.0, 0.0, 3.0), Vec3::ZERO));
    // Seen from 3 m above, a metre is 64 / 3 pixels wide on the floor, 64 / 2 a metre higher, and 64 / 2.5 between them.
    let is_white = |x: i32, y: i32| color(&picture, (64 + x) as u32, (64 - y) as u32) != [0; 3];
    assert!(is_white(-20, -20) && !is_white(-23, -20), "the corners on the left stay");
    assert!(is_white(-20, 20) && !is_white(-20, 23));
    assert!(is_white(30, -29) && !is_white(34, -20), "one on the right goes up with its bone");
    assert!(is_white(24, 23) && !is_white(27, 25), "the other halfway");
    studio.assert_clean();
}

#[test]
fn skins_come_back_after_pictures_without_them() {
    let bones = Skin { bones: [Vec3::ZERO; 2], weights: [[1.0, 0.0]; 4] };
    let [mdl, mdx] = skin(&Sheet { glow: Vec3::ONE, ..Sheet::floor("white", Vec3::ZERO) }, &bones);
    let mut studio =
        Studio::new("skins_again", &[("thing.mdl", mdl), ("thing.mdx", mdx), ("white.tga", plain([255; 4]))]);
    let above = camera(Vec3::new(0.0, 0.0, 3.0), Vec3::ZERO);
    let instance = |number| Instance { object: ObjectId::new(number), model: name("thing"), ..Instance::default() };
    let crowd = |count| Snapshot { instances: (0..count).map(instance).collect(), ..Snapshot::default() };
    studio.picture(&crowd(1), &crowd(1), 1.0, above);
    // Each crowd needs more room than the one before. A single picture fills it, and then the screens cover the world.
    for (pauses, count) in [(1, 3), (2, 9), (3, 33)] {
        let crowd = crowd(count);
        let shot = Shot { before: &crowd, after: &crowd, fraction: 1.0, camera: above, seconds: 0.0 };
        let world = |studio: &mut Studio| studio.draw(|renderer, frame, output| renderer.draw(frame, &shot, output));
        world(&mut studio);
        for _ in 0..pauses {
            studio.draw(|renderer, frame, output| {
                renderer.draw_interface(frame, &DrawList::default(), &[], output, Contents::Clear([0.0; 4]))
            });
        }
        assert_eq!(color(&world(&mut studio), MIDDLE, MIDDLE), [255; 3], "{pauses}");
    }
    studio.assert_clean();
}

#[test]
fn things_under_a_lamp_throw_shadows_on_the_ground() {
    let wide = |corner: Vec3| corner * 4.0;
    let floor = Sheet::floor("white", Vec3::ZERO);
    let floor = Sheet { glow: Vec3::ONE, corners: floor.corners.map(wide), ..floor };
    // Four metres above the ground. A sheet of one metre halfway down throws a shadow of two.
    let lamp = Lamp {
        texture: "white",
        position: Vec3::new(0.0, 0.0, 4.0),
        color: Vec3::ONE,
        radius: 0.0,
        size: 0.0,
        along: 0.0,
    };
    let [room, room_mdx] = model_with(&[floor], &[], &[lamp]);
    let thing = Sheet { only_shadow: true, ..Sheet::floor("white", Vec3::ZERO) };
    let [thing, thing_mdx] = placeable(&[Sheet { corners: thing.corners.map(|corner| corner * 0.5), ..thing }]);
    let mut studio = Studio::new(
        "shadows",
        &[
            ("area.lyt", layout()),
            ("room.mdl", room),
            ("room.mdx", room_mdx),
            ("thing.mdl", thing),
            ("thing.mdx", thing_mdx),
            ("white.tga", plain([255; 4])),
        ],
    );
    let at = Vec3::new(10.0, 20.0, 2.0);
    let instance = Instance {
        object: ObjectId::new(7),
        model: name("thing"),
        place: Place { position: at, ..Place::default() },
        ..Instance::default()
    };
    let snapshot = Snapshot { instances: vec![instance], focus: Vec3::new(10.0, 20.0, 0.0), ..in_room() };
    let above = camera(Vec3::new(10.0, 20.0, 6.0), Vec3::new(10.0, 20.0, 0.0));
    let picture = studio.picture(&snapshot, &snapshot, 1.0, above);
    assert_eq!(color(&picture, MIDDLE, MIDDLE), [255; 3], "shadows come bit by bit");
    studio.seconds = 1.0;
    let picture = studio.picture(&snapshot, &snapshot, 1.0, above);
    studio.assert_clean();
    // A metre on the ground is 64 / 6 pixels wide.
    let shade = |x: i32, y: i32| i32::from(color(&picture, (MIDDLE as i32 + x) as u32, (MIDDLE as i32 + y) as u32)[0]);
    assert!((shade(0, 0) - 128).abs() <= 4, "half dark in the middle of the circle: {}", shade(0, 0));
    assert!((150..200).contains(&shade(9, 0)), "less so towards the edge: {}", shade(9, 0));
    for (x, y) in [(-9, -9), (-9, 8), (8, -9), (8, 8)] {
        assert!(shade(x, y) < 250, "the shadow has the form of the sheet");
    }
    for (x, y) in [(-13, 0), (12, 0), (0, -13), (0, 12)] {
        assert_eq!(shade(x, y), 255, "nothing is dark beside it");
    }
}

#[test]
fn cloth_stays_behind_and_comes_after() {
    // The corners on the left are fixed, the others may go 0.42 m away from where they belong.
    let sheet = Sheet { glow: Vec3::ONE, ..Sheet::floor("white", Vec3::ZERO) };
    let [mdl, mdx] = cloth(&sheet, [0.0, 40.0, 40.0, 0.0]);
    let mut studio = Studio::new("cloth", &[("thing.mdl", mdl), ("thing.mdx", mdx), ("white.tga", plain([255; 4]))]);
    let snapshot = |step, x| {
        let place = Place { position: Vec3::new(x, 0.0, 0.0), ..Place::default() };
        let instance = Instance { object: ObjectId::new(7), model: name("thing"), place, ..Instance::default() };
        Snapshot { step, instances: vec![instance], ..Snapshot::default() }
    };
    // Two metres in one step, seen from 3 m above the place where it arrives: a metre is 64 / 3 pixels wide.
    let above = camera(Vec3::new(2.0, 0.0, 3.0), Vec3::new(2.0, 0.0, 0.0));
    studio.picture(&snapshot(1, 0.0), &snapshot(2, 0.0), 1.0, above);
    let is_white = |picture: &ke_graph::Picture, x: i32| color(picture, (MIDDLE as i32 + x) as u32, MIDDLE) != [0; 3];
    let picture = studio.picture(&snapshot(2, 0.0), &snapshot(3, 2.0), 1.0, above);
    assert!(is_white(&picture, -20) && !is_white(&picture, -23), "the fixed side goes with its node");
    assert!(is_white(&picture, 11) && !is_white(&picture, 14), "the loose one stays behind as far as it may");
    let halfway = studio.picture(&snapshot(2, 0.0), &snapshot(3, 2.0), 0.5, above);
    assert!(!is_white(&halfway, 0) && is_white(&halfway, -5), "between two steps it is between them");
    // The springs pull it back.
    let mut picture = picture;
    for step in 0..15 {
        picture = studio.picture(&snapshot(3 + 4 * step, 2.0), &snapshot(4 + 4 * step, 2.0), 1.0, above);
    }
    assert!(is_white(&picture, 20) && !is_white(&picture, 23), "then it hangs as before");
    studio.assert_clean();
}

#[test]
fn a_security_camera_changes_the_colours_and_shows_lines() {
    let floor = Sheet { glow: Vec3::ONE, ..Sheet::floor("orange", Vec3::ZERO) };
    let mut studio = studio("video", &[floor], &[("orange.tga", plain([200, 100, 0, 255]))]);
    let above = camera(Vec3::new(10.0, 20.0, 1.0), Vec3::new(10.0, 20.0, 0.0));
    let colours = Some((Vec3::new(1.0, 1.4, 2.0), 0.15));
    let mut look = |video| {
        let snapshot = Snapshot { video: Some(video), ..in_room() };
        studio.picture(&snapshot, &snapshot, 1.0, above)
    };
    let picture = look(VideoEffect { colours, ..VideoEffect::default() });
    // A brightness of 200 * 0.3086 + 100 * 0.6094 = 122.7. 0.85 of it, and 0.15 of the colour itself, times 1, 1.4 and 2.
    // Only the green in the blue would count more than once: 100 instead of 103.6.
    assert_eq!(color(&picture, MIDDLE, MIDDLE), [134, 167, 205]);
    let picture = look(VideoEffect { has_scan_lines: true, ..VideoEffect::default() });
    let row = |y| color(&picture, MIDDLE, y).map(i32::from);
    let brighter: Vec<i32> = (0..SIZE).map(|y| row(y)[0] - 200).collect();
    assert!(
        brighter.iter().all(|more| (0..=5).contains(more)) && brighter.iter().any(|more| *more > 1),
        "{brighter:?}"
    );
    assert!((0..SIZE).all(|y| row(y) == [row(y)[0], row(y)[0] - 100, row(y)[0] - 200]), "the lines are grey");
    assert_eq!(color(&picture, 3, 9), color(&picture, 100, 9), "and go right across");
    studio.assert_clean();
}

#[test]
fn with_blur_something_of_every_picture_is_left_in_the_next() {
    let floor = Sheet { glow: Vec3::ONE, ..Sheet::floor("white", Vec3::ZERO) };
    let mut studio = studio("blur", &[floor], &[("white.tga", plain([255; 4]))]);
    let above = camera(Vec3::new(10.0, 20.0, 1.0), Vec3::new(10.0, 20.0, 0.0));
    let away = camera(Vec3::new(10.0, 20.0, 1.0), Vec3::new(10.0, 20.0, 2.0));
    studio.picture(&in_room(), &in_room(), 1.0, above);
    let snapshot = Snapshot { blur: Some(0.9), ..in_room() };
    let picture = studio.picture(&snapshot, &snapshot, 1.0, above);
    assert_eq!(color(&picture, MIDDLE, MIDDLE), [255; 3], "nothing is mixed into the first");
    let mut brightness = |steps: f32| {
        studio.seconds += steps / 60.0;
        color(&studio.picture(&snapshot, &snapshot, 1.0, away), MIDDLE, MIDDLE)[0]
    };
    // 0.9 * 255 = 229.5
    assert!((229..=230).contains(&brightness(1.0)), "a tenth goes in a sixtieth of a second");
    assert!((185..=186).contains(&brightness(2.0)), "and as much in the same time with fewer pictures");
    studio.assert_clean();
}
