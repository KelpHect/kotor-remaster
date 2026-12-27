//! What the file of a scene may say, and what then stands where.

use std::f32::consts::FRAC_1_SQRT_2;

use ke_formats::ResRef;
use ke_math::Vec3;
use ke_scene::{AreaScene, Covered, Hours, Lamp, MeshName, SceneError, Stage};

fn read(entries: &str) -> Result<AreaScene, SceneError> {
    let scene = AreaScene::default().to_text();
    let head = scene.trim_end().trim_end_matches('}').split("\"things\"").next().expect("the head of a document");
    AreaScene::from_text(&format!("{head}{entries}}}"))
}

fn scene(entries: &str) -> AreaScene {
    read(entries).unwrap_or_else(|error| panic!("{error}"))
}

/// What is wrong with a file, as one line.
fn complaint(entries: &str) -> String {
    read(entries).expect_err("it is wrong").to_string()
}

fn near(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < 1e-4
}

const POST: &str = r#""things": {"post": {
    "why": "It lights the way to the door.", "model": "lamp_post", "position": [10, 20, 3], "heading": 90, "size": 2
}}"#;

fn lamp(more: &str) -> Lamp {
    let entries = format!(
        r#"{POST}, "lamps": {{"light": {{
            "why": "It shows the door.", "position": [0, 1, 2], "color": [1, 0.5, 0.25], "strength": 2, "reach": 8, {more}
        }}}}"#
    );
    Stage::of(&scene(&entries), 12.0).lamps[0]
}

#[test]
fn a_file_comes_back_as_it_was() {
    let scene = scene(&format!(
        r#"{POST},
        "scatters": {{"grass": {{
            "why": "Tall grass between the stones.", "models": ["grass_a", "grass_b"], "density": 300,
            "outline": [[0, 0], [10, 0], [10, 10]]
        }}}},
        "covers": {{"far_land": {{
            "why": "Hills that go on to the horizon.", "hidden": [{{"Room": "m14aa_12a"}}, {{"Mesh": "m14aa_01a/Hill3"}}],
            "model": "far_hills"
        }}}}"#
    ));
    let text = scene.to_text();
    assert_eq!(AreaScene::from_text(&text).as_ref(), Ok(&scene));
    assert_eq!(scene.names().collect::<Vec<_>>(), ["post", "grass", "far_land"]);
    assert_eq!(scene.models().collect::<Vec<_>>(), ["lamp_post", "grass_a", "grass_b", "far_hills"]);
    for end in (0..text.trim_end().len()).filter(|end| text.is_char_boundary(*end)) {
        assert!(AreaScene::from_text(&text[..end]).is_err(), "{end} bytes are not a file");
    }
}

#[test]
fn a_thing_is_enlarged_turned_and_put_in_its_place() {
    let stage = Stage::of(&scene(POST), 12.0);
    let [post] = &stage.things[..] else { panic!("one thing: {stage:?}") };
    assert_eq!((&*post.name, &*post.model, post.glow), ("post", "lamp_post", 1.0));
    // It looked to Y and now looks to -X.
    assert!(near(post.place.transform_point3(Vec3::Y), Vec3::new(8.0, 20.0, 3.0)), "{:?}", post.place);
    assert!(near(post.place.transform_point3(Vec3::Z), Vec3::new(10.0, 20.0, 5.0)), "{:?}", post.place);
}

#[test]
fn a_thing_leans_to_its_right_and_lifts_its_front() {
    let turned = |how: &str| {
        let text = format!(r#""things": {{"a": {{"why": "x", "model": "m", "position": [0, 0, 0], {how}}}}}"#);
        Stage::of(&scene(&text), 12.0).things[0].place
    };
    assert!(near(turned(r#""pitch": 90"#).transform_point3(Vec3::Y), Vec3::Z));
    assert!(near(turned(r#""roll": 90"#).transform_point3(Vec3::Z), Vec3::X));
    let both = turned(r#""heading": 90, "pitch": 45"#).transform_point3(Vec3::Y);
    assert!(near(both, Vec3::new(-FRAC_1_SQRT_2, 0.0, FRAC_1_SQRT_2)), "{both:?}");
}

#[test]
fn a_lamp_goes_and_turns_with_its_fixture() {
    let free = lamp(r#""shadows": false"#);
    assert_eq!((free.position, free.light, free.reach), (Vec3::new(0.0, 1.0, 2.0), Vec3::new(2.0, 1.0, 0.5), 8.0));
    assert!(!free.throws_shadows && free.beam.is_none());
    let held = lamp(r#""fixture": "post", "beam": {"heading": 0, "pitch": -90, "inner": 20, "outer": 30}"#);
    assert_eq!(held.id, free.id, "the name says which lamp it is");
    assert!(near(held.position, Vec3::new(8.0, 20.0, 7.0)), "{held:?}");
    let beam = held.beam.expect("it has one");
    assert!(near(beam.direction, Vec3::NEG_Z) && beam.inner < beam.outer, "{beam:?}");
}

#[test]
fn a_lamp_is_lit_in_its_hours() {
    let night = Hours { from: 19.0, to: 6.0 };
    assert_eq!([12.0, 18.9, 6.1].map(|hour| night.share(hour)), [0.0; 3]);
    assert_eq!([19.5, 0.0, 24.0, 5.5].map(|hour| night.share(hour)), [1.0; 4]);
    assert!((0.1..0.9).contains(&night.share(19.1)), "it comes slowly");
    assert_eq!([0.0, 12.0, 24.0].map(|hour| Hours { from: 0.0, to: 24.0 }.share(hour)), [1.0; 3]);
    let entries = format!(
        r#"{POST}, "lamps": {{"light": {{
            "why": "x", "fixture": "post", "position": [0, 0, 0], "strength": 1, "reach": 8, "hours": {{"from": 19, "to": 6}}
        }}}}"#
    );
    let shown = |hour| {
        let stage = Stage::of(&scene(&entries), hour);
        (stage.lamps[0].light, stage.things[0].glow)
    };
    assert_eq!(shown(12.0), (Vec3::ZERO, 0.0));
    assert_eq!(shown(23.0), (Vec3::ONE, 1.0));
}

#[test]
fn a_cover_names_all_that_it_hides() {
    let scene = scene(
        r#""covers": {"yard": {"why": "x", "hidden": [{"Room": "Yard"}, {"Mesh": "hall/Wall01"}, {"Model": "plc_crate"}]}}"#,
    );
    let stage = Stage::of(&scene, 12.0);
    let name = |name| ResRef::new(name).expect("short");
    let hidden: Vec<Covered> = stage.covers.iter().map(|cover| cover.hidden.clone()).collect();
    let wall = Covered::Mesh(MeshName::new(name("hall"), "Wall01"));
    assert_eq!(hidden, [Covered::Room(name("yard")), wall, Covered::Model(name("plc_crate"))]);
    assert!(stage.hides_room(name("YARD")) && !stage.hides_room(name("hall")));
}

#[test]
fn a_file_says_which_entry_is_wrong() {
    let thing = |name: &str, more: &str| {
        format!(r#""things": {{"{name}": {{"why": "x", "model": "m", "position": [0, 0, 0]{more}}}}}"#)
    };
    assert!(complaint(&thing("Lamp Post", "")).contains("small letters"));
    assert!(complaint(&thing("a", r#", "size": 0"#)).contains("size"));
    assert!(complaint(&thing("a", r#", "colour": 0"#)).contains("colour"));
    let lamp = |name: &str, more: &str| {
        let lamp = format!(r#""why": "x", "position": [0, 0, 0], "strength": 1, "reach": 8{more}"#);
        format!(r#"{}, "lamps": {{"{name}": {{{lamp}}}}}"#, thing("a", ""))
    };
    assert!(complaint(&lamp("a", "")).contains("two entries"));
    assert!(complaint(&lamp("b", r#", "fixture": "c""#)).contains("`c` isn't among the things"));
    assert!(complaint(&lamp("b", r#", "color": [2, 1, 1]"#)).contains("from 0 to 1"));
    let beam = r#", "beam": {"heading": 0, "pitch": 0, "inner": 40, "outer": 20}"#;
    assert!(complaint(&lamp("b", beam)).contains("wider"));
    let scatter = r#""why": " ", "models": [], "outline": [[0, 0]], "density": 1, "sizes": [2, 1]"#;
    let all = complaint(&format!(r#""scatters": {{"s": {{{scatter}}}}}"#));
    for what in ["three corners", "no models", "smallest to the largest", "why it is there"] {
        assert!(all.contains(what), "{all}");
    }
    assert!(complaint(r#""covers": {"c": {"why": "x", "hidden": []}}"#).contains("hides nothing"));
}
