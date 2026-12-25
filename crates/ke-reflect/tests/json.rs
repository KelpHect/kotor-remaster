//! JSON of described types: the layout, the way back, and what is said about mistakes.

use std::collections::{BTreeMap, BTreeSet};

use ke_math::Vec3;
use ke_reflect::json::{self, Json};
use ke_reflect::{Reflect, compare};

/// A place with its lights.
#[derive(Clone, Debug, PartialEq, Reflect)]
struct Scene {
    name: String,
    /// All of them.
    lights: Vec<Light>,
    corners: Vec<Vec3>,
    #[reflect(default)]
    fog: Option<Fog>,
    counts: BTreeMap<Room, u32>,
    links: BTreeMap<(u8, u8), bool>,
    tags: BTreeSet<String>,
    #[reflect(rebuilt)]
    visible: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Reflect)]
struct Room(u16);

#[derive(Clone, Debug, PartialEq, Reflect)]
struct Light {
    #[reflect(unit = "lm", range = 0.0..=1000.0)]
    intensity: f32,
    shape: Shape,
    /// Red, green and blue.
    #[reflect(range = 0.0..=1.0, default = [1.0, 1.0, 1.0])]
    color: [f32; 3],
    #[reflect(default)]
    flicker: Percent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
struct Percent(#[reflect(unit = "%", range = 0..=100)] u8);

#[derive(Clone, Debug, PartialEq, Reflect)]
enum Shape {
    Point,
    Spot(#[reflect(unit = "deg", range = ..=90.0)] f32),
    Tube { length: f64, bent: bool },
    Cone(f32, f32),
}

#[derive(Clone, Debug, PartialEq, Reflect)]
struct Fog {
    density: f32,
}

fn light(shape: Shape) -> Light {
    Light { intensity: 0.1, shape, color: [1.0, 0.5, 0.0], flicker: Percent(20) }
}

fn scene() -> Scene {
    Scene {
        name: "a \"b\"\n\u{1}ç".to_owned(),
        lights: vec![
            light(Shape::Point),
            light(Shape::Spot(45.0)),
            light(Shape::Tube { length: 1e300, bent: true }),
            light(Shape::Cone(1.0, -0.0)),
        ],
        corners: vec![Vec3::new(1.0, 2.0, 3.0), Vec3::ZERO],
        fog: Some(Fog { density: f32::MIN_POSITIVE }),
        counts: BTreeMap::from([(Room(10), 1), (Room(9), 2)]),
        links: BTreeMap::from([((1, 2), true)]),
        tags: BTreeSet::from(["x".to_owned()]),
        visible: 0,
    }
}

const TEXT: &str = r#"{
  "name": "a \"b\"\n\u0001ç",
  "lights": [
    {
      "intensity": 0.1,
      "shape": "Point",
      "color": [1.0, 0.5, 0.0],
      "flicker": 20
    },
    {
      "intensity": 0.1,
      "shape": {"Spot": 45.0},
      "color": [1.0, 0.5, 0.0],
      "flicker": 20
    },
    {
      "intensity": 0.1,
      "shape": {"Tube": {"length": 1e300, "bent": true}},
      "color": [1.0, 0.5, 0.0],
      "flicker": 20
    },
    {
      "intensity": 0.1,
      "shape": {"Cone": [1.0, -0.0]},
      "color": [1.0, 0.5, 0.0],
      "flicker": 20
    }
  ],
  "corners": [
    [1.0, 2.0, 3.0],
    [0.0, 0.0, 0.0]
  ],
  "fog": {
    "density": 1.1754944e-38
  },
  "counts": {
    "9": 2,
    "10": 1
  },
  "links": [
    [[1, 2], true]
  ],
  "tags": ["x"]
}"#;

#[test]
fn a_value_is_written_the_same_way_every_time_and_read_again() {
    assert_eq!(json::to_text(&scene()), TEXT);
    assert_eq!(json::from_text(TEXT), Ok(scene()));
    let line = json::to_line(&scene());
    assert!(
        !line.contains('\n') && line.starts_with(r#"{"name": "a \"b\"\n\u0001ç", "lights": [{"intensity": 0.1, "#),
        "{line}"
    );
    assert_eq!(json::from_text(&line), Ok(scene()));
}

#[test]
fn numbers_keep_their_value() {
    for bits in [0, 1, 0x3dcc_cccd, 0x7f7f_ffff, 0x8000_0000, 0x7f80_0000, 0xff80_0000, 0x7149_f2ca, 0x3380_0001] {
        let value = f32::from_bits(bits);
        assert_eq!(json::from_text::<f32>(&json::to_line(&value)).map(f32::to_bits), Ok(bits), "{value}");
    }
    assert_eq!(json::to_line(&f32::NAN), "\"NaN\"");
    assert!(json::from_text::<f32>("\"NaN\"").is_ok_and(f32::is_nan));
    for value in [i64::MIN, -1, 0, i64::MAX] {
        assert_eq!(json::from_text(&json::to_line(&value)), Ok(value));
    }
    assert_eq!(json::from_text("18446744073709551615"), Ok(u64::MAX));
    // Half way between two numbers of 32 bits: reading it with 64 bits first would round twice and go wrong.
    assert_eq!(json::from_text("1.00000017881393432617187499"), Ok(f32::from_bits(0x3f80_0001)));
    assert_eq!(json::from_text("1e2"), Ok(100.0_f64));
}

fn problems<T: Reflect + std::fmt::Debug>(text: &str) -> String {
    json::from_text::<T>(text).expect_err("it is wrong").to_string()
}

#[test]
fn every_mistake_is_named_with_its_place_and_what_is_allowed() {
    let text = r#"{
  "name": 5,
  "lights": [
    {"intensity": 1200.5, "shape": "Point", "color": [1, 2, 0], "flicker": 101},
    {
      "intensity": "bright", "shape": "Square", "colour": [1, 1, 1],
      "color": [1, 1]
    },
    {"shape": {"Spot": 91}},
    {"intensity": 1, "shape": "Spot"},
    {"intensity": 1, "shape": {"Point": 1}}
  ],
  "corners": {},
  "counts": {"70000": 1, "x": 1.5},
  "links": [[1]],
  "tags": ["a", "a"]
}"#;
    let expected = "\
line 2: name: a text expected, 5 found
line 4: lights[0].intensity: 1200.5 isn't allowed; allowed are 0 to 1000 lm
line 4: lights[0].color[1]: 2 isn't allowed; allowed are 0 to 1
line 4: lights[0].flicker: 101 isn't allowed; allowed are whole numbers, 0 to 100 %
line 6: lights[1]: there is no field `colour`; there are intensity, shape, color, flicker
line 6: lights[1].intensity: a number expected, the text `bright` found
line 6: lights[1].shape: there is no `Square`; there are Point, Spot, Tube, Cone
line 7: lights[1].color: 3 values expected, 2 found
line 9: lights[2]: the field `intensity` is missing and has no default
line 9: lights[2].shape.Spot: 91 isn't allowed; allowed are 90 or less deg
line 10: lights[3].shape: `Spot` has fields; write `{\"Spot\": ...}`
line 11: lights[4].shape: `Point` has no fields; write `\"Point\"`
line 13: corners: a list in square brackets expected, an object found
line 14: counts[70000]: 70000 isn't allowed; allowed are whole numbers, 0 to 65535
line 14: counts[x]: a whole number expected, the text `x` found
line 14: counts[x]: 1.5 isn't allowed; allowed are whole numbers, 0 to 4294967295
line 15: links[0]: a pair `[key, value]` expected, a list found";
    assert_eq!(problems::<Scene>(text), expected);
}

#[test]
fn what_only_the_type_can_check_is_named_with_its_place_too() {
    let text = TEXT.replace(r#"["x"]"#, r#"["x", "y", "x"]"#);
    assert_eq!(problems::<Scene>(&text), "line 43: tags: the same value is in the set twice");
}

#[test]
fn a_limit_allows_the_number_it_names() {
    #[derive(Debug, PartialEq, Reflect)]
    struct Tenth {
        #[reflect(range = 0.1..=0.3)]
        value: f32,
    }
    for value in [0.1, 0.3] {
        assert_eq!(json::from_text(&format!(r#"{{"value": {value}}}"#)), Ok(Tenth { value }));
    }
    assert_eq!(
        problems::<Tenth>(r#"{"value": 0.30001}"#),
        "line 1: value: 0.30001 isn't allowed; allowed are 0.1 to 0.3"
    );
    assert_eq!(problems::<Tenth>(r#"{"value": "NaN"}"#), "line 1: value: this isn't allowed; allowed are 0.1 to 0.3");
}

#[test]
fn text_that_is_not_json_is_refused() {
    let refused = |text: &str| Json::parse(text).expect_err(text).to_string();
    assert_eq!(refused("{\"a\": 1,\n}"), "line 2: a name in quotes expected, `}` found");
    assert_eq!(refused("[1, 2"), "line 1: `,` or `]` expected, but the text ends");
    assert_eq!(refused("[1, 2,]"), "line 1: a value expected, `]` found");
    assert_eq!(refused("{\"a\": 1, \"a\": 2}"), "line 1: the name `a` appears twice");
    assert_eq!(
        refused("\"a\nb\""),
        "line 1: write a line break or another control character in a text as `\\n` or `\\u000a`"
    );
    for text in
        ["", " ", "01", "1.", ".5", "+1", "1e", "-", "0x1", "tru", "nul", "'a'", "\"", "\"\\x\"", "\"\\u12\"", "[1 2]"]
    {
        refused(text);
    }
    for text in ["\"\\ud800\"", "\"\\ud800\\u0041\"", "\"\\udc00\"", "1 1", "{} x", "{\"a\" 1}", "{a: 1}", "// a\n1"] {
        refused(text);
    }
    assert!(refused(&"[".repeat(1 << 20)).contains("levels deep"));
    let text = Json::parse("\u{feff} \"\\ud83d\\ude00 \\u00e7\\/\\b\" \n").expect("a mark, a pair and escapes");
    assert_eq!(text.as_text(), Some("\u{1f600} ç/\u{8}"));
}

#[test]
fn a_comparison_names_every_difference() {
    let first = scene();
    let mut second = scene();
    second.visible = 7;
    assert_eq!(compare(&first, &second), [], "what is rebuilt doesn't count");
    second.name = "b".to_owned();
    second.lights[1].color[2] = 0.25;
    second.lights[2].shape = Shape::Tube { length: 2.0, bent: true };
    second.lights[3].shape = Shape::Point;
    second.corners.pop();
    second.fog = None;
    second.counts = BTreeMap::from([(Room(10), 5), (Room(11), 6)]);
    second.tags.insert("y z".to_owned());
    let expected = r#"
name: "a \"b\"\n\u0001ç" -> "b"
lights[1].color[2]: 0.0 -> 0.25
lights[2].shape.Tube.length: 1e300 -> 2.0
lights[3].shape: {"Cone": [1.0, -0.0]} -> "Point"
corners[1]: [0.0, 0.0, 0.0] -> nothing
fog: {"density": 1.1754944e-38} -> null
counts[9]: 2 -> nothing
counts[10]: 1 -> 5
counts[11]: nothing -> 6
tags[1]: nothing -> "y z""#;
    let found: String = compare(&first, &second).iter().map(|difference| format!("\n{difference}")).collect();
    assert_eq!(found, expected);
}
