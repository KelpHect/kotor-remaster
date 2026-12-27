//! What the graphics options of the games change in a picture, on the software adapter with every check of Direct3D.

#[expect(dead_code, reason = "not every test uses everything")]
mod common;

use common::model::{Lamp, Sheet, model, model_with, placeable};
use common::{SIZE, Studio, camera, color, tga};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{Game, ResRef};
use ke_frame::{
    AreaSettings, Camera, EffectLook, EffectTarget, Follow, GraphicsSettings, Instance, ObjectId, Place, Snapshot,
    VisualEffect,
};
use ke_graph::Picture;
use ke_math::{Quat, Vec3};
use ke_render::Shot;

const MIDDLE: u32 = SIZE / 2;

fn name(name: &str) -> ResRef {
    ResRef::new(name).expect("short")
}

fn plain(color: [u8; 4]) -> Vec<u8> {
    tga(4, 4, |_, _| color)
}

fn in_room() -> Snapshot {
    Snapshot { area: AreaSettings { layout: name("area"), ..AreaSettings::default() }, ..Snapshot::default() }
}

/// What the program starts with, but for the options that a test names.
fn options() -> GraphicsSettings {
    GraphicsSettings { antialiasing: 0, anisotropy: 1, soft_shadows: false, ..GraphicsSettings::default() }
}

fn choose(studio: &mut Studio, options: &GraphicsSettings, game: Game) {
    studio.renderer.set_graphics(options, game).expect("the software adapter can do it");
}

/// One room at the origin with these sheets.
fn studio(test: &str, room: &[Sheet], files: &[(&str, Vec<u8>)]) -> Studio {
    let [mdl, mdx] = model(room);
    let layout = b"beginlayout\nroomcount 1\n room 0 0 0\ndonelayout\n".to_vec();
    let mut all = vec![("area.lyt", layout), ("room.mdl", mdl), ("room.mdx", mdx)];
    all.extend(files.iter().cloned());
    Studio::new(test, &all)
}

/// How many different shades of grey a row of the picture has.
fn shades(picture: &Picture, row: u32) -> usize {
    let mut all: Vec<u8> = (0..SIZE).map(|x| color(picture, x, row)[0]).collect();
    all.sort_unstable();
    all.dedup();
    all.len()
}

#[test]
fn antialiasing_smooths_edges_in_the_world_and_in_what_lies_over_it() {
    let bright = |texture, height| Sheet { glow: Vec3::ONE, ..Sheet::floor(texture, Vec3::Z * height) };
    let sheets = [bright("white", 0.0), bright("glass", 0.5)];
    let mut studio = studio("smooth", &sheets, &[("white.tga", plain([255; 4])), ("glass.tga", plain([0, 0, 0, 128]))]);
    // Seen from a corner the edges cross the rows of the picture.
    let view = camera(Vec3::new(1.0, 2.5, 3.0), Vec3::ZERO);
    let mut picture = |antialiasing| {
        choose(&mut studio, &GraphicsSettings { antialiasing, ..options() }, Game::K1);
        studio.picture(&in_room(), &in_room(), 1.0, view)
    };
    let pictures = [0, 2, 4, 8].map(&mut picture);
    let count = |picture: &Picture| (0..SIZE).map(|row| shades(picture, row)).max().unwrap_or(0);
    let counts = pictures.each_ref().map(count);
    assert!(counts[0] <= 3, "the background, the sheet, and the sheet through the glass: {counts:?}");
    assert!(counts[1] > counts[0] && counts[2] > counts[1], "{counts:?}");
    // Direct3D promises nothing about 6. As many as there are up to that is what the player gets.
    assert_eq!(picture(6).texels, pictures[2].texels);
    assert_eq!(picture(0).texels, pictures[0].texels, "and back");
    studio.assert_clean();
}

#[test]
fn anisotropy_keeps_far_ground_sharp() {
    let floor = Sheet::floor("stripes", Vec3::ZERO);
    let corners = floor.corners.map(|corner| Vec3::new(corner.x * 4.0, corner.y * 40.0, 0.0));
    // As many texels in a metre along the floor as across it.
    let uv = floor.uv.map(|[u, v]| [u, v * 10.0]);
    let floor = Sheet { glow: Vec3::ONE, corners, uv, ..floor };
    // Stripes that run away from the camera, four on each metre.
    let stripes = tga(128, 128, |x, _| if x / 2 % 2 == 0 { [255; 4] } else { [0, 0, 0, 255] });
    let mut studio = studio("stretched", &[floor], &[("stripes.tga", stripes)]);
    let view = camera(Vec3::new(0.0, -8.0, 0.4), Vec3::new(0.0, 0.0, 0.0));
    let mut contrast = |anisotropy| {
        choose(&mut studio, &GraphicsSettings { anisotropy, ..options() }, Game::K1);
        let picture = studio.picture(&in_room(), &in_room(), 1.0, view);
        let row: Vec<i32> = (MIDDLE - 20..MIDDLE + 20).map(|x| i32::from(color(&picture, x, MIDDLE + 14)[0])).collect();
        row.windows(2).map(|pair| (pair[0] - pair[1]).abs()).max().unwrap_or(0)
    };
    let seen = [1, 2, 16, 1].map(&mut contrast);
    assert!(seen[0] < seen[1] && seen[1] <= seen[2], "{seen:?}");
    assert_eq!(seen[0], seen[3], "and back");
    studio.assert_clean();
}

/// A thing two metres over the ground, under a lamp.
fn shadow_studio(test: &str) -> (Studio, Snapshot, Camera) {
    let floor = Sheet::floor("white", Vec3::ZERO);
    let floor = Sheet { glow: Vec3::ONE, corners: floor.corners.map(|corner| corner * 4.0), ..floor };
    let position = Vec3::new(0.0, 0.0, 4.0);
    let lamp = Lamp { texture: "white", position, color: Vec3::ONE, radius: 0.0, size: 0.0, along: 0.0 };
    let [room, room_mdx] = model_with(&[floor], &[], &[lamp]);
    let thing = Sheet { only_shadow: true, ..Sheet::floor("white", Vec3::ZERO) };
    let [thing, thing_mdx] = placeable(&[thing]);
    let studio = Studio::new(
        test,
        &[
            ("area.lyt", b"beginlayout\nroomcount 1\n room 0 0 0\ndonelayout\n".to_vec()),
            ("room.mdl", room),
            ("room.mdx", room_mdx),
            ("thing.mdl", thing),
            ("thing.mdx", thing_mdx),
            ("white.tga", plain([255; 4])),
        ],
    );
    let place = Place { position: Vec3::Z * 2.0, ..Place::default() };
    let instance = Instance { object: ObjectId::new(7), model: name("thing"), place, ..Instance::default() };
    (studio, Snapshot { instances: vec![instance], ..in_room() }, camera(Vec3::Z * 6.0, Vec3::ZERO))
}

#[test]
fn shadows_can_be_hard_or_soft_or_not_there_at_all() {
    let (mut studio, snapshot, above) = shadow_studio("shadow_options");
    // Shadows come bit by bit.
    studio.picture(&snapshot, &snapshot, 1.0, above);
    studio.seconds = 1.0;
    let mut row = |shadows, soft_shadows, antialiasing| {
        choose(&mut studio, &GraphicsSettings { shadows, soft_shadows, antialiasing, ..options() }, Game::K1);
        let picture = studio.picture(&snapshot, &snapshot, 1.0, above);
        (MIDDLE..SIZE).map(|x| i32::from(color(&picture, x, MIDDLE)[0])).collect::<Vec<i32>>()
    };
    // The ground ends farther out.
    let largest_step = |row: &[i32]| row[..40].windows(2).map(|pair| (pair[0] - pair[1]).abs()).max().unwrap_or(0);
    let [hard, soft] = [false, true].map(|soft| row(true, soft, 0));
    assert!((hard[0] - 128).abs() <= 4 && (soft[0] - 128).abs() <= 8, "half dark in the middle: {hard:?} {soft:?}");
    assert!(largest_step(&hard) > 2 * largest_step(&soft), "{hard:?} {soft:?}");
    assert!(row(false, true, 0)[..40].iter().all(|shade| *shade == 255), "without shadows there are no soft ones");
    let smooth = [false, true].map(|soft| row(true, soft, 4));
    assert!((smooth[0][0] - hard[0]).abs() <= 1 && (smooth[1][0] - soft[0]).abs() <= 1, "{smooth:?}");
    studio.assert_clean();
}

#[test]
fn gamma_changes_everything_that_is_shown() {
    let floor = Sheet { glow: Vec3::ONE, ..Sheet::floor("grey", Vec3::ZERO) };
    let mut studio = studio("gamma", &[floor], &[("grey.tga", plain([128, 64, 255, 255]))]);
    let above = camera(Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO);
    let snapshot = in_room();
    studio.picture(&snapshot, &snapshot, 1.0, above);
    let mut shown = |gamma, game| {
        choose(&mut studio, &GraphicsSettings { gamma, ..options() }, game);
        let shot = Shot { before: &snapshot, after: &snapshot, fraction: 1.0, camera: above, seconds: 0.0 };
        let picture = studio.draw(|renderer, frame, output| {
            let canvas = renderer.canvas(frame, output);
            renderer.draw(frame, &shot, canvas)?;
            renderer.show(frame, canvas, output);
            Ok(())
        });
        color(&picture, MIDDLE, MIDDLE)
    };
    assert_eq!(shown(57, Game::K1), [128, 64, 255], "the middle of the slider changes nothing");
    let close = |shown: [u8; 3], expected: [u8; 3]| shown.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 1);
    // (128 / 255) ^ 2 * 255 = 64.3, (64 / 255) ^ 2 * 255 = 16.1.
    assert!(close(shown(0, Game::K1), [64, 16, 255]), "dark");
    // To the power of 0.23.
    assert!(close(shown(100, Game::K1), [217, 185, 255]), "bright");
    // To the power of 0.7256: K2 is brighter by itself.
    assert!(close(shown(57, Game::K2), [154, 93, 255]), "K2");
    studio.assert_clean();
}

#[test]
fn grass_grows_only_when_the_player_wants_it() {
    let floor = Sheet { ground: Some(1), lightmap: "light", ..Sheet::floor("black", Vec3::ZERO) };
    let mut grass = Struct::new(u32::MAX);
    grass.set("Grass_TexName", Value::ResRef(b"blade".to_vec()));
    grass.set("Grass_Density", Value::F32(20.0));
    grass.set("Grass_QuadSize", Value::F32(0.5));
    for quarter in ["Grass_Prob_LL", "Grass_Prob_LR", "Grass_Prob_UL", "Grass_Prob_UR"] {
        grass.set(quarter, Value::F32(0.25));
    }
    let files = [
        ("area.are", Gff::new(*b"ARE ", grass).write()),
        ("surfacemat.2da", b"2DA V2.0\n\nlabel Grass\n0 dirt 0\n1 grass 1\n".to_vec()),
        ("black.tga", plain([0, 0, 0, 255])),
        ("blade.tga", plain([0, 255, 0, 255])),
        ("light.tga", plain([255; 4])),
    ];
    let mut studio = studio("grass_option", &[floor], &files);
    let beside = camera(Vec3::new(0.0, -2.5, 1.0), Vec3::ZERO);
    let mut green = |grass, antialiasing| {
        choose(&mut studio, &GraphicsSettings { grass, antialiasing, ..options() }, Game::K1);
        // First the room is loaded, then its ground, then the light on it.
        let pictures = [(); 3].map(|()| studio.picture(&in_room(), &in_room(), 1.0, beside));
        let picture = &pictures[2];
        (0..SIZE * SIZE).filter(|at| color(picture, at % SIZE, at / SIZE)[1] > 0).count()
    };
    assert!(green(true, 0) > 50);
    assert_eq!(green(false, 0), 0);
    assert!(green(true, 4) > 50);
    studio.assert_clean();
}

#[test]
fn without_frame_buffer_effects_nothing_blurs_and_who_hides_is_transparent() {
    let [body, body_mdx] = model_with(&[Sheet { glow: Vec3::ONE, ..Sheet::floor("red", Vec3::ZERO) }], &[], &[]);
    let rows = b"2DA V2.0\n\nProgFX_Duration\n8000 1800\n8002 1426\n2031 1601\n".to_vec();
    let mut studio = Studio::new(
        "frame_buffer",
        &[
            ("body.mdl", body),
            ("body.mdx", body_mdx),
            ("red.tga", plain([255, 0, 0, 255])),
            ("fx_tex_stealth.tga", plain([0, 0, 255, 255])),
            ("visualeffects.2da", rows),
        ],
    );
    let somebody = ObjectId::new(5);
    let world = |step: u64, row: u16, x: f32| {
        let place = Place { position: Vec3::X * x, turn: Quat::IDENTITY };
        let there = Instance { object: somebody, model: name("body"), place, ..Instance::default() };
        let effect = VisualEffect {
            id: u32::from(row),
            look: EffectLook::Row(row),
            on: EffectTarget::Object(somebody),
            source: None,
            source_node: 0,
            since: 1,
            lasts: true,
        };
        let follow = Some(Follow { object: somebody, height: 0.0 });
        let blur = (row == 2031).then_some(0.75);
        Snapshot { step, instances: vec![there], effects: vec![effect], follow, blur, ..Snapshot::default() }
    };
    let above = camera(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
    let mut step = 1;
    let mut middle = |studio: &mut Studio, row, x| {
        step += 1;
        studio.seconds += 1.0 / 60.0;
        let world = world(step, row, x);
        color(&studio.picture(&world, &world, 1.0, above), MIDDLE, MIDDLE)
    };
    choose(&mut studio, &options(), Game::K2);
    assert_eq!(middle(&mut studio, 8000, 0.0), [0; 3], "the empty background, bent");
    middle(&mut studio, 2031, 0.0);
    let [red, _, _] = middle(&mut studio, 2031, 9.0);
    assert!((185..=197).contains(&red), "three quarters of the leader are left where he was: {red}");
    let without = [
        GraphicsSettings { frame_buffer_effects: false, ..options() },
        GraphicsSettings { force_speed_blur: false, ..options() },
    ];
    for options in &without {
        choose(&mut studio, options, Game::K2);
        middle(&mut studio, 2031, 0.0);
        assert_eq!(middle(&mut studio, 2031, 9.0), [0; 3], "{options:?}");
    }
    choose(&mut studio, &without[1], Game::K1);
    middle(&mut studio, 2031, 0.0);
    assert!(middle(&mut studio, 2031, 9.0)[0] > 180, "K1 doesn't have that option");
    choose(&mut studio, &without[0], Game::K1);
    assert_ne!(middle(&mut studio, 8000, 0.0), [0; 3], "now he is seen in his shield");
    studio.assert_clean();
}
