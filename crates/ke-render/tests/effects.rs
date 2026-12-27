//! Pictures of made-up emitters in the Classic look, on the software adapter with every check of Direct3D.

#[expect(dead_code, reason = "not every test uses everything")]
mod common;

use common::model::{Lamp, Sheet, Source, model_with};
use common::{SIZE, Studio, camera, color, found_again, motion, tga};
use ke_formats::ResRef;
use ke_formats::gff::{Gff, Struct, Value};
use ke_frame::{
    AreaSettings, EffectLook, EffectTarget, Flight, FlightEnd, FlightStart, Fog, Instance, Leg, ObjectId, Place,
    Precipitation, Snapshot, VisualEffect, Weather,
};
use ke_gpu::Validation;
use ke_math::{Vec2, Vec3};
use ke_render::{Antialiasing, Look};

const MIDDLE: u32 = SIZE / 2;

/// A white particle of one metre that stays where it is.
const STILL: &[(u32, &[f32])] = &[(88, &[1.0]), (120, &[-1.0]), (144, &[1.0]), (84, &[1.0]), (392, &[1.0, 1.0, 1.0])];

/// The same with half its opacity.
const HALF: &[(u32, &[f32])] = &[(88, &[1.0]), (120, &[-1.0]), (144, &[1.0]), (84, &[0.5]), (392, &[1.0, 1.0, 1.0])];

fn still(texture: &'static str, blend: &'static str, position: Vec3) -> Source {
    Source { texture, update: "Single", shape: "Normal", blend, chunk: "", position, numbers: STILL }
}

fn studio(test: &str, sheets: &[Sheet], sources: &[Source], pictures: &[(&str, Vec<u8>)]) -> Studio {
    studio_of(Validation::CallsAndShaders, test, model_with(sheets, sources, &[]), pictures)
}

/// A world with one room, after everything is loaded and before the first step. With the checks inside of shaders, pictures
/// of the Remaster take a minute.
fn studio_of(validation: Validation, test: &str, [mdl, mdx]: [Vec<u8>; 2], pictures: &[(&str, Vec<u8>)]) -> Studio {
    let layout = b"beginlayout\nroomcount 1\n room 0 0 0\ndonelayout\n".to_vec();
    let mut files = vec![("area.lyt", layout), ("room.mdl", mdl), ("room.mdx", mdx)];
    files.extend(pictures.iter().cloned());
    let mut studio = Studio::with(validation, test, &files);
    // Everything is there before the first step.
    studio.picture(&after(0), &after(0), 1.0, camera(Vec3::Z, Vec3::ZERO));
    studio
}

/// The world after a step.
fn after(step: u64) -> Snapshot {
    let layout = ResRef::new("area").expect("short");
    Snapshot { step, area: AreaSettings { layout, ..AreaSettings::default() }, ..Snapshot::default() }
}

fn plain(color: [u8; 4]) -> Vec<u8> {
    tga(4, 4, |_, _| color)
}

#[test]
fn particles_cover_add_or_have_holes() {
    let floor = Sheet { glow: Vec3::ONE, ..Sheet::floor("blue", Vec3::ZERO) };
    let at = |x, y| Vec3::new(x, y, 0.5);
    let sources = [
        Source { numbers: HALF, ..still("red", "Normal", at(-0.6, 0.6)) },
        Source { numbers: HALF, ..still("red", "Lighten", at(0.6, 0.6)) },
        still("holes", "PunchThrough", at(-0.6, -0.6)),
        still("", "Normal", at(0.6, -0.6)),
    ];
    let holes = tga(4, 4, |x, _| if x < 2 { [0, 200, 0, 80] } else { [0, 200, 0, 100] });
    let pictures = [
        ("blue.tga", plain([0, 0, 100, 255])),
        ("red.tga", plain([200, 0, 0, 255])),
        ("holes.tga", holes),
        ("holes.txi", b"blending punchthrough".to_vec()),
    ];
    let mut studio = studio("mixing", &[floor], &sources, &pictures);
    // Two metres above the floor, so that a metre there is a quarter of the picture.
    let above = camera(Vec3::new(0.0, 0.0, 2.0), Vec3::ZERO);
    let picture = studio.picture(&after(1), &after(1), 1.0, above);
    // The particles are at one and a half metres, where a metre is a third of the picture.
    let third = SIZE / 3;
    let near = |x: f32, y: f32| {
        let pixel = |way: f32| (MIDDLE as f32 + way * third as f32) as u32;
        color(&picture, pixel(x), pixel(-y))
    };
    assert_eq!(near(-0.6, 0.6), [100, 0, 50], "half of the red covers half of the blue");
    assert_eq!(near(0.6, 0.6), [100, 0, 100], "half of the red on top of the blue");
    assert_eq!(near(-0.7, -0.6), [0, 0, 100], "a hole, because alpha is under the limit");
    assert_eq!(near(-0.3, -0.6), [0, 200, 0], "all of the green, whatever its alpha is over the limit");
    assert_eq!(near(0.6, -0.6), [255; 3], "white without a texture");
    assert_eq!(near(0.0, 0.0), [0, 0, 100], "the floor in the middle");
    studio.assert_clean();
}

#[test]
fn walls_and_fog_hide_particles_and_fog_leaves_light() {
    let wall = Sheet { glow: Vec3::ONE, ..Sheet::floor("black", Vec3::new(-1.0, 0.0, 1.0)) };
    let sources =
        [still("white", "Normal", Vec3::new(0.0, 0.6, 0.0)), still("white", "Lighten", Vec3::new(0.0, -0.6, 0.0))];
    let pictures = [("black.tga", plain([0, 0, 0, 255])), ("white.tga", plain([200, 200, 200, 255]))];
    let mut studio = studio("hiding", &[wall], &sources, &pictures);
    let above = camera(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
    let mut snapshot = after(1);
    snapshot.area.fog = Some(Fog { color: Vec3::ZERO, near: 2.0, far: 6.0 });
    let picture = studio.picture(&snapshot, &snapshot, 1.0, above);
    // An eighth of the picture is a metre at the particles.
    let [upper, lower] = [MIDDLE - 10, MIDDLE + 10];
    assert_eq!(color(&picture, MIDDLE + 4, upper), [100; 3], "half way into the fog");
    assert_eq!(color(&picture, MIDDLE + 4, lower), [200; 3], "light goes through fog");
    assert_eq!(color(&picture, MIDDLE - 4, upper), [0; 3], "behind the wall");
    assert_eq!(color(&picture, MIDDLE - 4, lower), [0; 3], "behind the wall");
    studio.assert_clean();
}

#[test]
fn a_fountain_goes_on_with_the_steps_of_the_game() {
    // One particle in every step, that rises by a tenth of a metre in each and lives longer than the test.
    const WHITE: &[f32] = &[1.0, 1.0, 1.0];
    const RISING: &[(u32, &[f32])] = &[
        (88, &[60.0]),
        (120, &[9.0]),
        (144, &[0.1]),
        (148, &[0.1]),
        (84, &[1.0]),
        (80, &[1.0]),
        (392, WHITE),
        (380, WHITE),
        (168, &[6.0]),
    ];
    let fountain = Source { update: "Fountain", numbers: RISING, ..still("", "Normal", Vec3::ZERO) };
    let mut studio = studio("fountain", &[], &[fountain], &[]);
    let beside = camera(Vec3::new(0.0, -4.0, 0.0), Vec3::ZERO);
    // A metre is an eighth of the picture's height.
    let highest = |picture: &ke_graph::Picture| (0..SIZE).find(|y| color(picture, MIDDLE, *y) != [0; 3]);
    let heights: Vec<Option<u32>> = [(1, 1.0), (6, 1.0), (11, 0.0), (11, 1.0), (11, 1.0), (100, 1.0)]
        .into_iter()
        .map(|(step, fraction)| highest(&studio.picture(&after(step - 1), &after(step), fraction, beside)))
        .collect();
    // The highest particle is 0.1 m high for each step after the first, and has 5 cm above its middle. After the long
    // break it goes on as if a tenth of a second had passed.
    let expected =
        [0.0, 0.5, 0.9, 1.0, 1.0, 1.6].map(|height: f32| Some(MIDDLE - ((height + 0.05) * 16.0).round() as u32));
    assert_eq!(heights, expected);
    studio.assert_clean();
}

#[test]
fn visual_effects_bring_models_and_shields() {
    let name = |name| ResRef::new(name).expect("short");
    let [room, room_mdx] = model_with(&[], &[], &[]);
    let [body, body_mdx] = model_with(&[Sheet::floor("black", Vec3::ZERO)], &[], &[]);
    let [star, star_mdx] = model_with(&[], &[still("", "Normal", Vec3::ZERO)], &[]);
    let mut studio = Studio::new(
        "visual_effects",
        &[
            ("area.lyt", b"beginlayout\nroomcount 1\n room 0 0 0\ndonelayout\n".to_vec()),
            ("room.mdl", room),
            ("room.mdx", room_mdx),
            ("body.mdl", body),
            ("body.mdx", body_mdx),
            ("star.mdl", star),
            ("star.mdx", star_mdx),
            ("black.tga", plain([0, 0, 0, 255])),
            ("visualeffects.2da", b"2DA V2.0\n\nImp_HeadCon_Node ProgFX_Duration\n1 star 1413\n".to_vec()),
            ("fx_tex_14.tga", plain([200, 0, 0, 255])),
            ("fx_tex_14.txi", b"blending additive".to_vec()),
        ],
    );
    let somebody = ObjectId::new(5);
    let effect = |id, look, on, lasts| VisualEffect { id, look, on, source: None, source_node: 0, since: 1, lasts };
    let at = |x: f32| Place { position: Vec3::new(x, 0.0, 0.0), ..Place::default() };
    let world = |step: u64| {
        let there = Instance { object: somebody, model: name("body"), place: at(1.5), ..Instance::default() };
        let shield = effect(1, EffectLook::Row(1), EffectTarget::Object(somebody), true);
        let flash = effect(2, EffectLook::Model(name("star")), EffectTarget::Place(at(-1.5)), false);
        let effects = if step < 100 { vec![shield, flash] } else { Vec::new() };
        Snapshot { instances: vec![there], effects, ..after(step) }
    };
    let above = camera(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
    // A metre is an eighth of the picture.
    let mut colors = |step| {
        let picture = studio.picture(&world(step), &world(step), 1.0, above);
        [-1.5, 1.5, 0.7].map(|x: f32| color(&picture, (MIDDLE as f32 + x * SIZE as f32 / 8.0) as u32, MIDDLE))
    };
    assert_eq!(colors(0), [[0; 3]; 3], "they begin with the next step");
    let begun = colors(1);
    assert_eq!(
        begun,
        [[255; 3], [255; 3], [200, 0, 0]],
        "a star at a place, one on the body, and the shield around it"
    );
    assert_eq!(colors(100), [[255; 3], [0; 3], [0; 3]], "what lasts ends when it isn't listed any more");
    assert_eq!(colors(240), [[255; 3], [0; 3], [0; 3]], "a second, and three for the last particles");
    assert_eq!(colors(241), [[0; 3]; 3]);
    studio.assert_clean();
}

#[test]
fn an_emitter_throws_models() {
    // One in every step, which rises by a tenth of a metre in each and lives for three.
    const RISING: &[(u32, &[f32])] = &[(88, &[60.0]), (120, &[0.05]), (168, &[6.0]), (84, &[1.0])];
    let fountain = Source { update: "Fountain", chunk: "rock", numbers: RISING, ..still("", "Normal", Vec3::ZERO) };
    let rock = Sheet { glow: Vec3::ONE, ..Sheet::floor("white", Vec3::ZERO) };
    let [rock, rock_mdx] = model_with(&[rock], &[], &[]);
    let files = [("rock.mdl", rock), ("rock.mdx", rock_mdx), ("white.tga", plain([255; 4]))];
    let mut studio = studio("thrown", &[], &[fountain], &files);
    // The rocks are squares of two metres that lie level, and the camera sees them from far above.
    let above = camera(Vec3::new(0.0, 0.0, 8.0), Vec3::ZERO);
    let mut width = |before: u64, step: u64| {
        let picture = studio.picture(&after(before), &after(step), 0.0, above);
        (0..SIZE).filter(|x| color(&picture, *x, MIDDLE) != [0; 3]).count()
    };
    assert_eq!(width(0, 1), 0, "what the first step throws is seen from the next frame on");
    let widths: Vec<usize> = (1..5).map(|step| width(step, step + 1)).collect();
    // Two metres at a distance of eight are an eighth of the picture.
    assert!(widths.iter().all(|width| (16..=18).contains(width)), "{widths:?}");
    studio.assert_clean();
}

#[test]
fn snow_falls_around_the_camera() {
    let [room, room_mdx] = model_with(&[], &[], &[]);
    let [snow, snow_mdx] = model_with(&[], &[still("", "Normal", Vec3::ZERO)], &[]);
    let mut studio = Studio::new(
        "snow",
        &[
            ("area.lyt", b"beginlayout\nroomcount 1\n room 0 0 0\ndonelayout\n".to_vec()),
            ("room.mdl", room),
            ("room.mdx", room_mdx),
            ("fx_snow.mdl", snow),
            ("fx_snow.mdx", snow_mdx),
        ],
    );
    let world = |step: u64, snows: bool| {
        let weather = Weather { kind: Precipitation::Snow, strength: 0.5, flash: None };
        let mut world = Snapshot { focus: Vec3::new(0.0, 0.0, -8.0), ..after(step) };
        world.area.weather = snows.then_some(weather);
        world
    };
    // A model hangs 4.5 metres before the camera, 8 metres above whom it follows.
    let ahead = camera(Vec3::ZERO, Vec3::Y);
    let mut middle = |step, snows| {
        let picture = studio.picture(&world(step, snows), &world(step, snows), 1.0, ahead);
        color(&picture, MIDDLE, MIDDLE)
    };
    assert_eq!(middle(1, false), [0; 3]);
    // The first step with snow has to wait for the model.
    middle(2, true);
    assert_eq!(middle(3, true), [255; 3]);
    assert_eq!(middle(4, false), [0; 3], "it is gone at once");
    studio.assert_clean();
}

/// A red body before a floor that is white on the right and black on the left.
fn studio_with_a_body(validation: Validation, test: &str) -> Studio {
    let shining = |texture, position| Sheet { glow: Vec3::ONE, ..Sheet::floor(texture, position) };
    let [room, room_mdx] = model_with(&[shining("white", Vec3::X)], &[], &[]);
    let [body, body_mdx] = model_with(&[shining("red", Vec3::Z)], &[], &[]);
    Studio::with(
        validation,
        test,
        &[
            ("area.lyt", b"beginlayout\nroomcount 1\n room 0 0 0\ndonelayout\n".to_vec()),
            ("room.mdl", room),
            ("room.mdx", room_mdx),
            ("body.mdl", body),
            ("body.mdx", body_mdx),
            ("white.tga", plain([255; 4])),
            ("red.tga", plain([255, 0, 0, 255])),
            ("visualeffects.2da", b"2DA V2.0\n\nProgFX_Duration\n8000 1800\n".to_vec()),
        ],
    )
}

/// The world in which somebody with that body hides, or doesn't.
fn with_a_body(step: u64, hides: bool) -> Snapshot {
    let somebody = ObjectId::new(5);
    let there = Instance { object: somebody, model: ResRef::new("body").expect("short"), ..Instance::default() };
    let veil = VisualEffect {
        id: 1,
        look: EffectLook::Row(8000),
        on: EffectTarget::Object(somebody),
        source: None,
        source_node: 0,
        since: 1,
        lasts: true,
    };
    let effects = if hides { vec![veil] } else { Vec::new() };
    Snapshot { instances: vec![there], effects, ..after(step) }
}

#[test]
fn the_picture_bends_behind_who_hides() {
    let mut studio = studio_with_a_body(Validation::CallsAndShaders, "bent");
    let above = camera(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
    let mut around_edge = |step, hides, seconds| {
        studio.seconds = seconds;
        let picture = studio.picture(&with_a_body(step, hides), &with_a_body(step, hides), 1.0, above);
        [-2, -1, 0, 1].map(|x| color(&picture, MIDDLE.wrapping_add_signed(x), MIDDLE))
    };
    assert_eq!(around_edge(1, false, 0.0), [[255, 0, 0]; 4]);
    // The rings are 60 / 2π to the width of the picture and move everything by up to 0.006 of it. They go inwards.
    let way = |seconds: f32| {
        let from_middle = std::f32::consts::FRAC_1_SQRT_2 / SIZE as f32;
        0.006 * (25.0 * seconds + 60.0 * from_middle).cos() * SIZE as f32
    };
    for seconds in [0.0, 0.1] {
        let [far, left, right, white] = around_edge(2, true, seconds);
        let (moved, grey) = (way(seconds), |share: f32| [(share * 255.0).round() as i32; 3]);
        let expected = [grey(moved.max(0.0)), grey(1.0 + moved.min(0.0))];
        for (found, expected) in [left, right].into_iter().zip(expected) {
            assert!((i32::from(found[0]) - expected[0]).abs() <= 2 && found[0] == found[1], "{found:?} {expected:?}");
        }
        assert_eq!([far, white], [[0; 3], [255; 3]], "nothing of the body");
    }
    assert_eq!(around_edge(3, false, 0.0), [[255, 0, 0]; 4], "it is over at once");
    studio.assert_clean();
}

#[test]
fn a_bolt_flies_from_somebody_to_a_place() {
    let name = |name| ResRef::new(name).expect("short");
    let [room, room_mdx] = model_with(&[], &[], &[]);
    let square = Sheet { glow: Vec3::ONE, ..Sheet::floor("white", Vec3::ZERO) };
    let [bolt, bolt_mdx] = model_with(&[square], &[], &[]);
    let mut studio = Studio::new(
        "bolts",
        &[
            ("area.lyt", b"beginlayout\nroomcount 1\n room 0 0 0\ndonelayout\n".to_vec()),
            ("room.mdl", room.clone()),
            ("room.mdx", room_mdx.clone()),
            ("body.mdl", room),
            ("body.mdx", room_mdx),
            ("bolt.mdl", bolt),
            ("bolt.mdx", bolt_mdx),
            ("white.tga", plain([255; 4])),
        ],
    );
    let shooter = ObjectId::new(5);
    let place = Place { position: Vec3::new(-1.5, 0.0, 0.0), ..Place::default() };
    let there = Instance { object: shooter, model: name("body"), place, ..Instance::default() };
    let to = FlightEnd::Place(Vec3::new(1.5, 0.0, 0.0));
    let flight = Flight {
        id: 1,
        model: name("bolt"),
        clip: ResRef::default(),
        from: shooter,
        start: FlightStart::Node(ResRef::default()),
        flash: None,
        legs: vec![Leg { to, millis: 1000, push: None, stops_before: 0.0 }],
        since: 0,
    };
    let world = |step: u64| {
        let flights = if step < 60 { vec![flight.clone()] } else { Vec::new() };
        Snapshot { instances: vec![there.clone()], flights, ..after(step) }
    };
    let above = camera(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
    // A metre is an eighth of the picture, and the bolt two metres wide. Red says it.
    let mut seen = |before: u64, after: u64, fraction: f32| {
        let picture = studio.picture(&world(before), &world(after), fraction, above);
        [-1.5, 0.0, 1.5].map(|x: f32| color(&picture, (MIDDLE as f32 + x * SIZE as f32 / 8.0) as u32, MIDDLE)[0] > 0)
    };
    assert_eq!(seen(0, 1, 0.0), [true, false, false]);
    assert_eq!(seen(29, 30, 1.0), [false, true, false], "half of the way");
    assert_eq!(seen(59, 60, 0.5), [false, false, true], "it has arrived in the last step, but is still to be seen");
    assert_eq!(seen(60, 60, 0.0), [false; 3]);
    studio.assert_clean();
}

#[test]
fn who_hides_cannot_be_seen_in_the_remaster_either() {
    let mut studio = studio_with_a_body(Validation::Calls, "bent_in_the_remaster");
    studio.renderer.set_look(Look::Remaster).expect("the driver takes the shaders");
    let above = camera(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
    let [seen, hidden] = [(1, false), (2, true)].map(|(step, hides)| {
        let picture = studio.picture(&with_a_body(step, hides), &with_a_body(step, hides), 1.0, above);
        color(&picture, MIDDLE - 1, MIDDLE)
    });
    assert!(seen[0] > 200 && seen[1] < 50, "{seen:?}");
    let [red, green, blue] = hidden;
    assert!(red == green && green == blue && (50..240).contains(&red), "a part of the white beside it: {hidden:?}");
    studio.assert_clean();
}

#[test]
fn waves_push_the_pixels_of_a_texture_about() {
    let floor = Sheet { glow: Vec3::ONE, ..Sheet::floor("beam", Vec3::ZERO) };
    let halves = tga(16, 16, |x, _| if x < 8 { [200, 0, 0, 255] } else { [0, 0, 200, 255] });
    let settings = b"mipmap 0\nfilter 0\nproceduretype arturo\narturowidth 8\narturoheight 8\ndistort 1\n\
        distortionamplitude 3\nspeed 40";
    let pictures = [("beam.tga", halves), ("beam.txi", settings.to_vec())];
    let mut studio = studio("waves", &[floor], &[], &pictures);
    let above = camera(Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO);
    let mut colors = |step: u64| -> Vec<[u8; 3]> {
        let picture = studio.picture(&after(step), &after(step), 1.0, above);
        (0..SIZE * SIZE).map(|at| color(&picture, at % SIZE, at / SIZE)).collect()
    };
    let still = colors(0);
    assert_eq!(still, colors(5), "the first picture of the waves comes with the sixth step");
    let first = colors(6);
    assert_eq!(first, colors(6), "nothing moves without a step");
    let (first, later): (Vec<_>, Vec<_>) = (first, colors(11));
    for (moved, before) in [(&first, &still), (&later, &first)] {
        let changed = moved.iter().zip(before).filter(|(moved, before)| moved != before).count() as u32;
        assert!(changed > SIZE * SIZE / 20, "{changed} pixels changed");
        assert!(moved.iter().all(|color| [[200, 0, 0], [0, 0, 200]].contains(color)), "only its own colours");
    }
    studio.assert_clean();
}

#[test]
fn a_flare_shines_through_the_picture_until_something_hides_its_light() {
    let lamp = Lamp {
        texture: "flare",
        position: Vec3::new(0.0, 0.0, -8.0),
        color: Vec3::new(1.0, 0.5, 0.0),
        radius: 20.0,
        size: 10.0,
        along: 1.0,
    };
    // A wall that lets the light through on the left half of the picture. Only its walkmesh hides anything, so a picture of
    // the sky in front of the light does no harm.
    let wall = Sheet { glow: Vec3::ONE, ..Sheet::floor("gray", Vec3::new(1.1, 0.0, 1.0)) };
    let walkmesh = Sheet { ground: Some(7), ..wall };
    let sky = Sheet::floor("black", Vec3::new(0.0, 0.0, -5.0));
    // Nor does a trigger.
    let trigger = Sheet { ground: Some(30), ..Sheet::floor("gray", Vec3::new(0.0, 0.0, 0.5)) };
    let files = model_with(&[wall, walkmesh, sky, trigger], &[], &[lamp]);
    // Its alpha doesn't matter.
    let pictures = [
        ("gray.tga", plain([100, 100, 100, 255])),
        ("black.tga", plain([0, 0, 0, 255])),
        ("flare.tga", plain([200, 200, 200, 0])),
    ];
    let mut studio = studio_of(Validation::CallsAndShaders, "flare", files, &pictures);
    let above = camera(Vec3::new(0.0, 0.0, 2.0), Vec3::ZERO);
    let mut step = 0;
    let mut after_steps = |studio: &mut Studio, count, eye: Vec3| {
        let view = ke_frame::Camera { eye, ..above };
        (0..count).fold(None, |_, _| {
            step += 1;
            Some(studio.picture(&after(step - 1), &after(step), 1.0, view))
        })
    };
    // The light is ten metres away, half as far as its flare can be seen, so that has half the light and side: 1 m from
    // two metres away, a quarter of the picture.
    let picture = after_steps(&mut studio, 21, Vec3::new(0.0, 0.0, 2.0)).expect("a picture");
    assert_eq!(color(&picture, MIDDLE - 4, MIDDLE), [100, 50, 0]);
    assert_eq!(color(&picture, MIDDLE + 14, MIDDLE), [200, 150, 100], "on top of the wall, which is nearer");
    assert_eq!(color(&picture, MIDDLE - 18, MIDDLE), [0; 3]);
    // From here the wall is in the way, and also behind the flare, which goes in a third of a second.
    let beside = Vec3::new(0.6, 0.0, 2.0);
    let picture = after_steps(&mut studio, 10, beside).expect("a picture");
    let fading = color(&picture, MIDDLE - 8, MIDDLE)[0];
    assert!((140..160).contains(&fading), "half of the flare on the wall and not {fading}");
    let picture = after_steps(&mut studio, 11, beside).expect("a picture");
    assert_eq!(color(&picture, MIDDLE - 8, MIDDLE), [100; 3], "only the wall is left");
    studio.assert_clean();
}

/// The corners of every blade on a face: from the foot against the clock. These are the rules of K1 0x004a87c0 once more, for
/// a texture that is the same everywhere. `grown` is what is left of the form the blades grew in.
fn blades([a, b, c]: [Vec3; 3], density: f32, size: f32, grown: f32) -> Vec<[Vec3; 4]> {
    let mut state = (c.z + b.y + a.x).round_ties_even() as i32 as u32;
    let mut next = || {
        state = state.wrapping_mul(214_013).wrapping_add(2_531_011);
        (state >> 16 & 0x7fff) % 10_000
    };
    let count = ((b - a).cross(c - b).length() * 0.5 * density).round_ties_even() as usize;
    let mut blade = || {
        let [x, y, z, turn, _quarter, height] = std::array::from_fn(|_| next() as f32 * 0.0001);
        let foot = (a * x + b * y + c * z) / (x + y + z);
        let (sine, cosine) = (turn * std::f32::consts::TAU).sin_cos();
        let side = Vec3::new(cosine, sine, 0.0) * size * 0.5;
        let height = (height - 0.5) * 0.4 + 1.0;
        let top = foot + Vec3::Z * size * height;
        let left = top - side * (1.0 + (height - 1.0) * grown);
        let right = if grown == 1.0 { top + side * height } else { left + side * 2.0 };
        [foot - side, foot + side, right, left]
    };
    (0..count).map(|_| blade()).collect()
}

#[test]
fn the_remaster_has_the_same_effects_and_lets_light_glow() {
    let sources = [still("grey", "Normal", Vec3::NEG_X), still("grey", "Lighten", Vec3::X)];
    let pictures = [("grey.tga", plain([100, 100, 100, 255]))];
    let mut studio = studio_of(Validation::Calls, "remaster_effects", model_with(&[], &sources, &[]), &pictures);
    let above = camera(Vec3::new(0.0, 0.0, 4.0), Vec3::ZERO);
    let [classic, remaster] = [Look::Classic, Look::Remaster].map(|look| {
        studio.renderer.set_look(look).expect("the driver takes the shaders");
        let picture = studio.picture(&after(1), &after(1), 1.0, above);
        [MIDDLE - 16, MIDDLE + 16].map(|x| i32::from(color(&picture, x, MIDDLE)[0]))
    });
    assert_eq!(classic, [100, 100]);
    assert!((remaster[0] - 100).abs() <= 4, "what covers is as in Classic: {remaster:?}");
    assert!((remaster[1] - 140).abs() <= 6, "what adds light is stronger: {remaster:?}");
    studio.assert_clean();
}

const DENSITY: f32 = 6.0;
const SIZE_OF_BLADES: f32 = 0.5;

/// Four square metres of ground with grass, once everything is loaded.
fn meadow(validation: Validation, test: &str, blade: Vec<u8>, beside: ke_frame::Camera) -> Studio {
    let ground = Sheet { ground: Some(1), lightmap: "light", ..Sheet::floor("dirt", Vec3::ZERO) };
    let [mdl, mdx] = model_with(&[ground], &[], &[]);
    let mut grass = Struct::new(u32::MAX);
    grass.set("Grass_TexName", Value::ResRef(b"blade".to_vec()));
    grass.set("Grass_Density", Value::F32(DENSITY));
    grass.set("Grass_QuadSize", Value::F32(SIZE_OF_BLADES));
    ["Grass_Prob_LL", "Grass_Prob_LR", "Grass_Prob_UL", "Grass_Prob_UR"]
        .into_iter()
        .for_each(|quarter| grass.set(quarter, Value::F32(0.25)));
    let mut studio = Studio::with(
        validation,
        test,
        &[
            ("area.lyt", b"beginlayout\nroomcount 1\n room 0 0 0\ndonelayout\n".to_vec()),
            ("area.are", Gff::new(*b"ARE ", grass).write()),
            ("surfacemat.2da", b"2DA V2.0\n\nlabel Grass\n0 dirt 0\n1 grass 1\n".to_vec()),
            ("room.mdl", mdl),
            ("room.mdx", mdx),
            ("dirt.tga", plain([255; 4])),
            ("blade.tga", blade),
            ("light.tga", plain([200, 100, 50, 255])),
        ],
    );
    // First the room is loaded, then its ground, then the light on it.
    (0..3).for_each(|_| drop(studio.picture(&after(0), &after(0), 1.0, beside)));
    studio
}

#[test]
fn grass_in_the_remaster_looks_as_in_classic() {
    let beside = camera(Vec3::new(0.3, -2.0, 0.4), Vec3::new(0.0, 0.0, 0.3));
    for (test, alpha) in [("solid_grass", 255), ("soft_grass", 150)] {
        let mut studio = meadow(Validation::Calls, test, plain([255, 255, 255, alpha]), beside);
        studio.renderer.remaster_settings_mut().antialiasing = Antialiasing::Off;
        let [classic, remaster] = [Look::Classic, Look::Remaster].map(|look| {
            studio.renderer.set_look(look).expect("the driver takes the shaders");
            studio.picture(&after(0), &after(0), 1.0, beside)
        });
        let mut blades = 0;
        for (x, y) in (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y))) {
            let [expected, seen] = [&classic, &remaster].map(|picture| color(picture, x, y));
            let difference = expected.iter().zip(seen).map(|(a, b)| a.abs_diff(b)).max();
            assert!(difference <= Some(6), "{test}: {seen:?} instead of {expected:?} at {x} {y}");
            blades += u32::from(expected != [0; 3]);
        }
        assert!(blades > 1500, "{test}: {blades}");
        studio.assert_clean();
    }
}

#[test]
fn blades_that_bend_are_found_again_in_the_last_frame() {
    let beside = camera(Vec3::new(0.3, -1.2, 0.4), Vec3::new(0.0, 0.0, 0.4));
    let blade = tga(64, 64, |x, y| [x * 3 + 50, y * 3 + 50, 0, 255]);
    let mut studio = meadow(Validation::Calls, "blades_again", blade, beside);
    studio.renderer.set_look(Look::Remaster).expect("the driver takes the shaders");
    studio.renderer.remaster_settings_mut().antialiasing = Antialiasing::Off;
    studio.picture(&after(0), &after(0), 1.0, beside);
    let before = studio.buffer("albedo", &after(0), beside);
    // In two seconds the blades lose most of the form they grew in.
    let moved = studio.buffer("motion", &after(120), beside);
    let now = studio.buffer("albedo", &after(120), beside);
    let [all, lost] = found_again(&before, &now, &moved);
    assert!(all > 1500 && lost < all / 10, "{lost} of {all} pixels are lost");
    let pixels = (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y)));
    let bent = pixels.filter(|&(x, y)| motion(&moved, x, y)[0].abs() > 0.5).count();
    assert!(bent > 100, "only {bent} pixels have moved");
    studio.assert_clean();
}

#[test]
fn grass_grows_where_the_original_puts_it() {
    let beside = camera(Vec3::new(0.3, -2.0, 0.4), Vec3::new(0.0, 0.0, 0.3));
    let mut studio = meadow(Validation::CallsAndShaders, "grass", plain([255; 4]), beside);
    let corners = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]].map(|[x, y]| Vec3::new(x, y, 0.0));
    // Without wind they only lose the form they grew in: by the size of a blade in a second.
    for (step, grown) in [(0, 1.0), (30, (1.0 - SIZE_OF_BLADES / 60.0).powi(30))] {
        let picture = (0..=step).fold(None, |_, step: u64| {
            let shows_it = step == 0 || step > 28;
            let before = step.saturating_sub(1);
            shows_it.then(|| studio.picture(&after(before), &after(step), 1.0, beside)).or_else(|| {
                studio.picture(&after(before), &after(step), 1.0, beside);
                None
            })
        });
        let picture = picture.expect("the last step has a picture");
        let faces = [[corners[0], corners[1], corners[2]], [corners[0], corners[2], corners[3]]];
        let all: Vec<[Vec3; 4]> =
            faces.into_iter().flat_map(|face| blades(face, DENSITY, SIZE_OF_BLADES, grown)).collect();
        assert_eq!(all.len(), 24, "two faces of two square metres");
        let right = beside.forward.cross(beside.up).normalize();
        let up = right.cross(beside.forward);
        let pixel = |at: Vec3| {
            let way = at - beside.eye;
            let half = SIZE as f32 * 0.5;
            let ahead = way.dot(beside.forward);
            Vec2::new(half + way.dot(right) / ahead * half, half - way.dot(up) / ahead * half)
        };
        let quads: Vec<[Vec2; 4]> = all.iter().map(|blade| blade.map(pixel)).collect();
        let covers = |[a, b, c]: [Vec2; 3], at: Vec2| {
            let side = |from: Vec2, to: Vec2| (to - from).perp_dot(at - from);
            let sides = [side(a, b), side(b, c), side(c, a)];
            sides.iter().all(|side| *side >= 0.0) || sides.iter().all(|side| *side <= 0.0)
        };
        let (mut covered, mut wrong) = (0, 0);
        for (x, y) in (0..SIZE).flat_map(|y| (0..SIZE).map(move |x| (x, y))) {
            let at = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
            let expected = quads.iter().any(|[a, b, c, d]| covers([*a, *b, *c], at) || covers([*a, *c, *d], at));
            let seen = color(&picture, x, y);
            assert!(seen == [0; 3] || seen == [200, 100, 50], "the light of the ground and nothing else: {seen:?}");
            covered += u32::from(expected);
            wrong += u32::from(expected != (seen != [0; 3]));
        }
        assert!(covered > 1500 && wrong < covered / 100, "{wrong} of {covered} pixels differ after {step} steps");
    }
    studio.assert_clean();
}
