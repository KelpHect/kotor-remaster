//! Pictures of made-up rooms in the Remaster look, on the software adapter with every check of Direct3D. A test fails on any
//! validation message.

#[expect(dead_code, reason = "not every test uses everything")]
mod common;

use std::path::Path;

use common::model::{Lamp, Sheet, Skin, cloth, model, model_with, placeable, skin};
use common::{SIZE, Studio, camera, color, found_again, motion, tga};
use ke_formats::{Game, ResRef};
use ke_frame::{AreaSettings, Fog, GraphicsSettings, Instance, ObjectId, Place, Snapshot};
use ke_gpu::Validation;
use ke_graph::Picture;
use ke_math::{Quat, Vec3};
use ke_render::{Antialiasing, DrawingSize, Look};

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

/// A square of 12 by 12 metres around the middle of the room.
fn wide(texture: &'static str, lightmap: &'static str) -> Sheet {
    let floor = Sheet::floor(texture, Vec3::ZERO);
    Sheet { lightmap, corners: floor.corners.map(|corner| corner * 6.0), ..floor }
}

/// A studio whose room is empty but for the floor and a lamp, if there is one. `things` are models for objects.
fn studio_with(
    test: &str,
    (floor, lamp): (Sheet, Option<Lamp>),
    things: &[(&str, [Vec<u8>; 2])],
    pictures: &[(&str, Vec<u8>)],
) -> Studio {
    let layout = b"beginlayout\nroomcount 1\n room 10 20 0\ndonelayout\n".to_vec();
    let mut files = vec![("area.lyt".to_owned(), layout)];
    let room = model_with(&[floor], &[], &Vec::from_iter(lamp));
    for (name, [mdl, mdx]) in [("room", room)].into_iter().chain(things.iter().cloned()) {
        files.extend([(format!("{name}.mdl"), mdl), (format!("{name}.mdx"), mdx)]);
    }
    let mut files: Vec<(&str, Vec<u8>)> = files.iter().map(|(name, file)| (name.as_str(), file.clone())).collect();
    files.extend(pictures.iter().cloned());
    let mut studio = Studio::new(test, &files);
    studio.renderer.set_look(Look::Remaster).expect("the driver takes the shaders");
    studio
}

/// The room with an object in it.
fn with_thing(model: &str, position: Vec3) -> Snapshot {
    let place = Place { position, ..Place::default() };
    let thing = Instance { object: ObjectId::new(7), model: name(model), place, ..Instance::default() };
    Snapshot { instances: vec![thing], ..in_room() }
}

/// White light that shines five metres far.
const LAMP: Lamp = Lamp { texture: "", position: Vec3::ZERO, color: Vec3::ONE, radius: 0.0, size: 0.0, along: 0.0 };

/// From so high above a place in the room that a metre is `64 / height` pixels.
fn above(x: f32, height: f32) -> ke_frame::Camera {
    camera(Vec3::new(x, 20.0, height), Vec3::new(x, 20.0, 0.0))
}

#[test]
fn things_get_the_light_of_the_room_around_them() {
    let halves = tga(4, 4, |x, _| if x < 2 { [60, 60, 60, 255] } else { [180, 120, 60, 255] });
    let thing = ("thing", model(&[Sheet::floor("white", Vec3::ZERO)]));
    let pictures = [("stone.tga", plain([90, 90, 90, 255])), ("white.tga", plain([255; 4])), ("light.tga", halves)];
    let mut studio = studio_with("remaster_grid", (wide("stone", "light"), None), &[thing], &pictures);
    for (x, light, half) in [(6.5, [60; 3], "dark"), (13.5, [180, 120, 60], "bright")] {
        let snapshot = with_thing("thing", Vec3::new(x, 20.0, 0.6));
        let picture = studio.picture(&snapshot, &snapshot, 1.0, above(x, 2.0));
        assert_close(color(&picture, MIDDLE, MIDDLE), light, 8, half);
    }
    studio.assert_clean();
}

#[test]
fn things_keep_the_light_of_the_game_in_dark_and_in_blue_rooms() {
    let things = [("thing", model(&[Sheet::floor("white", Vec3::ZERO)]))];
    for (light, test) in [([20, 20, 20, 255], "remaster_dark"), ([80, 80, 220, 255], "remaster_blue")] {
        let pictures =
            [("stone.tga", plain([90, 90, 90, 255])), ("white.tga", plain([255; 4])), ("light.tga", plain(light))];
        let mut studio = studio_with(test, (wide("stone", "light"), None), &things, &pictures);
        let mut snapshot = with_thing("thing", Vec3::new(10.0, 20.0, 0.6));
        snapshot.area.ambient = Vec3::new(0.5, 0.4, 0.3);
        let pictures = both_looks(&mut studio, &snapshot, above(10.0, 2.0));
        let [classic, remaster] = pictures.map(|picture| color(&picture, MIDDLE, MIDDLE));
        let grew = [0, 1, 2].map(|part| f32::from(remaster[part]) / f32::from(classic[part]));
        assert!(grew.iter().all(|grew| (0.98..1.15).contains(grew)), "{classic:?} became {remaster:?} under {light:?}");
        // The blue room shows in the white thing a little, as in anything that isn't chalk.
        assert!((grew[0] - grew[2]).abs() < 0.1, "{classic:?} got another colour, {remaster:?}, under {light:?}");
        studio.assert_clean();
    }
}

#[test]
fn a_lamp_that_comes_into_a_room_shines_as_far_as_it_reaches() {
    let pictures = [("stone.tga", plain([150, 150, 150, 255])), ("light.tga", plain([90, 90, 90, 255]))];
    let lamp = ("lamp", model_with(&[], &[], &[LAMP]));
    let mut studio = studio_with("remaster_lamp", (wide("stone", "light"), None), &[lamp], &pictures);
    let view = above(10.0, 7.0);
    let without = studio.picture(&in_room(), &in_room(), 1.0, view);
    let snapshot = with_thing("lamp", Vec3::new(10.0, 20.0, 1.0));
    let with = studio.picture(&snapshot, &snapshot, 1.0, view);
    let [before, near] = [&without, &with].map(|picture| color(picture, MIDDLE, MIDDLE)[0]);
    assert!(near > before + 60, "{before} became {near} under the lamp");
    // 5.5 metres to the side.
    assert_close(color(&with, MIDDLE + 50, MIDDLE), color(&without, MIDDLE + 50, MIDDLE), 1, "beyond its reach");
    studio.assert_clean();
}

#[test]
fn a_lamp_of_the_room_shines_on_things_and_not_again_on_the_floor() {
    let pictures = [
        ("stone.tga", plain([150, 150, 150, 255])),
        ("white.tga", plain([255; 4])),
        ("light.tga", plain([60, 60, 60, 255])),
    ];
    let lamp = Lamp { position: Vec3::Z, ..LAMP };
    let [dark, lit] = [None, Some(lamp)].map(|lamp| {
        let thing = ("thing", model(&[Sheet::floor("white", Vec3::ZERO)]));
        let room = (wide("stone", "light"), lamp);
        let test = if lamp.is_some() { "remaster_lit_room" } else { "remaster_dark_room" };
        let mut studio = studio_with(test, room, &[thing], &pictures);
        let snapshot = with_thing("thing", Vec3::new(10.0, 20.0, 0.2));
        let picture = studio.picture(&snapshot, &snapshot, 1.0, above(10.0, 3.0));
        studio.assert_clean();
        // The thing is in the middle, and beside it is the floor.
        [color(&picture, MIDDLE, MIDDLE), color(&picture, MIDDLE + 32, MIDDLE)]
    });
    assert_close(lit[1], dark[1], 1, "the lightmap has the light of the lamp already");
    assert!(lit[0][0] > dark[0][0] + 60, "{:?} became {:?} under the lamp", dark[0], lit[0]);
}

#[test]
fn things_throw_shadows_as_dark_as_in_classic() {
    let white = |texture| (texture, plain([240, 240, 240, 255]));
    let pictures = [white("stone.tga"), white("lxx_lamp.tga"), ("light.tga", plain([200; 4]))];
    for (texture, test) in [("stone", "remaster_shade"), ("lxx_lamp", "remaster_shade_on_lamp")] {
        // A sheet of one metre that nobody sees, halfway between the lamp and the ground, throws a shadow of two.
        let sheet = Sheet { only_shadow: true, ..Sheet::floor("stone", Vec3::ZERO) };
        let thing = placeable(&[Sheet { corners: sheet.corners.map(|corner| corner * 0.5), ..sheet }]);
        let lamp = Lamp { position: Vec3::Z * 4.0, ..LAMP };
        let mut studio = studio_with(test, (wide(texture, "light"), Some(lamp)), &[("thing", thing)], &pictures);
        let snapshot =
            Snapshot { focus: Vec3::new(10.0, 20.0, 0.0), ..with_thing("thing", Vec3::new(10.0, 20.0, 2.0)) };
        both_looks(&mut studio, &snapshot, above(10.0, 6.0));
        // Shadows come bit by bit.
        studio.seconds = 1.0;
        let [classic, remaster] = both_looks(&mut studio, &snapshot, above(10.0, 6.0));
        let shown = |picture: &Picture, x: u32| color(picture, MIDDLE + x, MIDDLE);
        assert!(
            shown(&classic, 0)[0] < 110 && shown(&classic, 20)[0] > 180,
            "{:?}",
            [0, 7, 20].map(|x| shown(&classic, x))
        );
        if texture == "stone" {
            for (x, place) in [(0, "in the middle"), (7, "farther out"), (20, "beside it")] {
                assert_close(shown(&remaster, x), shown(&classic, x), 6, place);
            }
        } else {
            assert_close(shown(&remaster, 0), shown(&remaster, 20), 6, "a lamp in the ground goes on shining");
        }
        let options = GraphicsSettings { shadows: false, ..GraphicsSettings::default() };
        studio.renderer.set_graphics(&options, Game::K1).expect("the software adapter can do it");
        let without = studio.picture(&snapshot, &snapshot, 1.0, above(10.0, 6.0));
        assert_close(shown(&without, 0), shown(&without, 20), 6, "the player can turn them off");
        studio.assert_clean();
    }
}

#[test]
fn what_lets_something_through_looks_as_in_classic() {
    let over = |texture, x| {
        let corners = Sheet::floor(texture, Vec3::ZERO).corners.map(|corner| corner * 0.3);
        Sheet { lightmap: "light", corners, ..Sheet::floor(texture, Vec3::new(x, 0.0, 0.2)) }
    };
    let lit = |texture, x| Sheet { lightmap: "", glow: Vec3::ONE, ..over(texture, x) };
    let floor = Sheet { lightmap: "light", ..Sheet::floor("stone", Vec3::ZERO) };
    let columns = tga(4, 4, |x, _| [30, 90, 30, if x < 2 { 0 } else { 255 }]);
    let pictures = [
        ("stone.tga", tga(4, 4, |_, y| if y < 2 { [40, 60, 90, 255] } else { [140, 130, 110, 255] })),
        ("veil.tga", plain([180, 40, 40, 128])),
        ("fence.tga", columns),
        ("glow.tga", plain([60, 60, 40, 255])),
        ("glow.txi", b"blending additive".to_vec()),
        ("light.tga", plain([220; 4])),
    ];
    let sheets = [floor, over("veil", -0.6), over("fence", 0.0), lit("glow", 0.6)];
    let mut studio = studio("remaster_through", &sheets, &pictures);
    let [classic, remaster] = both_looks(&mut studio, &in_room(), above(10.0, 1.2));
    // From this height, 0.6 m on a height of 0.2 m are 38 pixels.
    for (x, what) in [
        (MIDDLE - 38, "a veil"),
        (MIDDLE - 9, "a hole in a fence"),
        (MIDDLE + 9, "a fence"),
        (MIDDLE + 38, "something that glows"),
    ] {
        for (y, floor) in [(MIDDLE - 8, "one half"), (MIDDLE + 8, "the other half")] {
            let what = format!("{what} over {floor} of the floor");
            assert_close(color(&remaster, x, y), color(&classic, x, y), 6, &what);
        }
    }
    studio.assert_clean();
}

#[test]
fn shiny_floors_are_as_bright_as_in_classic_in_light_and_in_the_dark() {
    let pictures = |light: u8| {
        [
            ("tiles.tga", tga(4, 4, |x, _| [150, 110, 50, if x < 2 { 255 } else { 90 }])),
            ("tiles.txi", b"envmaptexture mirror".to_vec()),
            ("mirror.tga", plain([70, 70, 70, 255])),
            ("light.tga", plain([light, light, light, 255])),
        ]
    };
    for (light, test) in [(150, "remaster_shiny"), (8, "remaster_shiny_dark")] {
        let floor = Sheet { lightmap: "light", ..Sheet::floor("tiles", Vec3::ZERO) };
        let mut studio = studio(test, &[floor], &pictures(light));
        let [classic, remaster] = both_looks(&mut studio, &in_room(), above(10.0, 2.0));
        for (x, part) in [(MIDDLE - 16, "the matte part"), (MIDDLE + 16, "the shiny part")] {
            let what = format!("{part} under light of {light}");
            assert_close(color(&remaster, x, MIDDLE), color(&classic, x, MIDDLE), 6, &what);
        }
        studio.assert_clean();
    }
}

#[test]
fn bare_metal_is_never_darker_than_in_classic() {
    let floor = Sheet { lightmap: "light", ..Sheet::floor("lxx_grate", Vec3::ZERO) };
    let pictures = [("lxx_grate.tga", plain([120, 110, 90, 255])), ("light.tga", plain([220; 4]))];
    let mut studio = studio("remaster_metal", &[floor], &pictures);
    // Nothing but the night is above it.
    let [classic, remaster] = both_looks(&mut studio, &in_room(), above(10.0, 2.0));
    assert_close(color(&remaster, MIDDLE, MIDDLE), color(&classic, MIDDLE, MIDDLE), 6, "a grate");
    studio.assert_clean();
}

#[test]
fn lamps_give_more_light_than_white_walls() {
    let half = |texture, x| Sheet { lightmap: "light", ..Sheet::floor(texture, Vec3::new(x, 0.0, 0.0)) };
    let pictures = [
        ("lxx_lamp.tga", plain([240; 4])),
        ("lxx_brick.tga", plain([240; 4])),
        ("light.tga", plain([140, 140, 140, 255])),
    ];
    let mut studio = studio("remaster_glow", &[half("lxx_lamp", -1.0), half("lxx_brick", 1.0)], &pictures);
    let [_, remaster] = both_looks(&mut studio, &in_room(), above(10.0, 2.0));
    let [lamp, wall] = [MIDDLE - 24, MIDDLE + 24].map(|x| color(&remaster, x, MIDDLE)[1]);
    assert!(lamp > wall + 70, "the lamp shows {lamp} and the wall {wall}");
    studio.assert_clean();
}

#[test]
fn settings_change_the_next_picture() {
    let floor = Sheet { lightmap: "light", ..Sheet::floor("stone", Vec3::ZERO) };
    let pictures = [("stone.tga", plain([160, 120, 80, 255])), ("light.tga", plain([200; 4]))];
    let mut studio = studio("remaster_settings", &[floor], &pictures);
    let [_, before] = both_looks(&mut studio, &in_room(), above(10.0, 2.0));
    studio.renderer.remaster_settings_mut().exposure = -1.0;
    let darker = studio.picture(&in_room(), &in_room(), 1.0, above(10.0, 2.0));
    // Half the light is a stored colour that is 2 to the power of 1 / 2.2 smaller.
    let half = color(&before, MIDDLE, MIDDLE).map(|part| (f32::from(part) * 0.7297).round() as u8);
    assert_close(color(&darker, MIDDLE, MIDDLE), half, 2, "one stop darker");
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
        (Vec3::splat(0.1), MIDDLE - 20, "dark fog before a dark thing"),
        (Vec3::splat(0.02), MIDDLE + 20, "dark fog before a bright thing"),
    ] {
        let mut snapshot = in_room();
        snapshot.area.fog = Some(Fog { color: fog, near: 0.0, far: 5.0 });
        let [classic, remaster] = both_looks(&mut studio, &snapshot, above);
        assert_close(color(&remaster, x, MIDDLE), color(&classic, x, MIDDLE), 4, what);
    }
    studio.assert_clean();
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

/// A picture whose every place has a colour of its own, unlike any in one with another `blue`.
fn places(blue: u8) -> Vec<u8> {
    tga(128, 128, |x, y| [x + 60, y + 60, blue, 255])
}

#[test]
fn every_pixel_is_found_again_in_the_last_frame() {
    let floor =
        Sheet { corners: Sheet::floor("", Vec3::ZERO).corners.map(|at| at * 6.0), ..Sheet::floor("floor", Vec3::ZERO) };
    let [mdl, mdx] = model(&[floor]);
    let [box_mdl, box_mdx] = model(&[Sheet::floor("box", Vec3::ZERO)]);
    let bones = Skin { bones: [Vec3::ZERO, Vec3::Z * 0.5], weights: [[1.0, 0.0], [0.0, 1.0], [0.5, 0.5], [1.0, 0.0]] };
    let [skin_mdl, skin_mdx] = skin(&Sheet::floor("skin", Vec3::ZERO), &bones);
    let [cloth_mdl, cloth_mdx] = cloth(&Sheet::floor("cloth", Vec3::ZERO), [0.0, 40.0, 40.0, 0.0]);
    let files = [
        ("area.lyt", b"beginlayout\nroomcount 1\n room 0 0 0\ndonelayout\n".to_vec()),
        ("room.mdl", mdl),
        ("room.mdx", mdx),
        ("box.mdl", box_mdl),
        ("box.mdx", box_mdx),
        ("skin.mdl", skin_mdl),
        ("skin.mdx", skin_mdx),
        ("cloth.mdl", cloth_mdl),
        ("cloth.mdx", cloth_mdx),
        ("floor.tga", places(20)),
        ("box.tga", places(80)),
        ("skin.tga", places(140)),
        ("cloth.tga", places(200)),
    ];
    let mut studio = Studio::with(Validation::Calls, "found_again", &files);
    studio.renderer.set_look(Look::Remaster).expect("the driver takes the shaders");
    studio.renderer.remaster_settings_mut().antialiasing = Antialiasing::Off;
    // Everything moves on in its own way.
    let moment = |step: u64| {
        let time = step as f32;
        let thing = |number, model, position, turn: f32| Instance {
            object: ObjectId::new(number),
            model: name(model),
            place: Place { position, turn: Quat::from_rotation_z(turn) },
            ..Instance::default()
        };
        let instances = vec![
            thing(7, "box", Vec3::new(-2.0 + time * 0.3, 1.5, 0.5), time * 0.1),
            thing(8, "skin", Vec3::new(1.5, -1.0 + time * 0.2, 0.3), time * -0.15),
            thing(9, "cloth", Vec3::new(-1.5 - time * 0.2, -1.5, 0.6 + time * 0.1), 0.0),
        ];
        Snapshot { step, instances, ..in_room() }
    };
    let eye = |step: u64| {
        let time = step as f32;
        camera(Vec3::new(0.4 * time, -3.0, 4.0), Vec3::new(0.35 * time, 0.1 * time, 0.0))
    };
    studio.picture(&moment(1), &moment(1), 1.0, eye(1));
    for step in 2..5 {
        let before = studio.buffer("albedo", &moment(step - 1), eye(step - 1));
        let moved = studio.buffer("motion", &moment(step), eye(step));
        let now = studio.buffer("albedo", &moment(step), eye(step));
        let [all, lost] = found_again(&before, &now, &moved);
        // What comes out from behind a thing wasn't there, and neither were some pixels at the edges.
        assert!(all > 11_000 && lost < all / 15, "step {step}: {lost} of {all} pixels are lost");
        let still = studio.buffer("motion", &moment(step), eye(step));
        let [_, lost_without] = found_again(&before, &now, &still);
        assert!(lost_without > all / 3, "without motion the test has to fail: {lost_without} of {all}");
    }
    studio.assert_clean();
}

/// Draws the edge of a square that lies askew, and checks that it is smooth in the end and that everything else has kept its
/// colour.
fn assert_smooth(test: &str, antialiasing: Antialiasing, drawing: DrawingSize) {
    let askew = |corner: Vec3| Vec3::new(corner.x - 0.2 * corner.y, corner.y + 0.2 * corner.x, 0.0) * 2.0;
    let floor = Sheet::floor("stone", Vec3::ZERO);
    let floor = Sheet { lightmap: "light", corners: floor.corners.map(askew), ..floor };
    let pictures = [("stone.tga", plain([180, 150, 90, 255])), ("light.tga", plain([255; 4]))];
    let mut studio = studio(test, &[floor], &pictures);
    studio.renderer.set_look(Look::Remaster).expect("the driver takes the shaders");
    if antialiasing == Antialiasing::Fsr {
        studio.renderer.set_fsr(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.cache/fsr"));
    }
    let snapshot = in_room();
    let mut settle = |antialiasing, drawing, frames| {
        studio.renderer.remaster_settings_mut().antialiasing = antialiasing;
        studio.renderer.set_drawing_size(drawing);
        for step in 1..frames {
            studio.seconds = step as f32 / 60.0;
            studio.picture(&snapshot, &snapshot, 1.0, above(10.0, 4.0));
        }
        studio.picture(&snapshot, &snapshot, 1.0, above(10.0, 4.0))
    };
    let steps = settle(Antialiasing::Off, DrawingSize::Native, 1);
    let smooth = settle(antialiasing, drawing, 16);
    assert_eq!((smooth.size.width, smooth.size.height), (SIZE, SIZE));
    let [mut between, mut far_off] = [0, 0];
    for y in 4..SIZE - 4 {
        for x in 4..SIZE - 4 {
            let around =
                [(0, 0), (6, 0), (0, 6), (6, 6)].map(|(right, down)| color(&steps, x + right - 3, y + down - 3));
            let shown = color(&smooth, x, y);
            if around.iter().all(|other| *other == around[0]) {
                far_off += u32::from(shown.iter().zip(around[0]).any(|(shown, there)| shown.abs_diff(there) > 6));
            } else {
                between += u32::from((40..140).contains(&shown[0]));
            }
        }
    }
    assert!(between > 60, "only {between} pixels at the edge are between the two colours");
    assert_eq!(far_off, 0, "pixels away from the edge have another colour");
    studio.assert_clean();
}

#[test]
fn edges_become_smooth() {
    assert_smooth("remaster_smooth", Antialiasing::Temporal, DrawingSize::Native);
}

#[test]
fn a_small_drawing_becomes_a_smooth_picture_of_the_display() {
    assert_smooth("remaster_small", Antialiasing::Temporal, DrawingSize::Performance);
}

#[test]
#[ignore = "needs cargo xtask fsr"]
fn fsr_makes_a_smooth_picture_of_the_display() {
    assert_smooth("remaster_fsr", Antialiasing::Fsr, DrawingSize::Performance);
}
