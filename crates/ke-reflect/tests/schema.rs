//! The description of a type for tools and agents.

use std::collections::{BTreeMap, BTreeSet};

use ke_reflect::json::{Json, document_schema, schema, schema_alone};
use ke_reflect::{Kind, Reflect, Type};

/// A place with its lights.
#[derive(Reflect)]
#[reflect(version = 2)]
struct Scene {
    /// All of them.
    lights: Vec<Light>,
    #[reflect(since = 2, default = 0.5, unit = "EV", range = -8.0..=8.0)]
    exposure: f32,
    counts: BTreeMap<Id, u32>,
    pairs: BTreeMap<(Id, Id), Side>,
    #[reflect(rebuilt)]
    #[expect(dead_code, reason = "it stands for a field that files don't have")]
    seen: bool,
}

/// Names an object.
#[derive(PartialEq, Eq, PartialOrd, Ord, Reflect)]
struct Id(u32);

#[derive(Reflect)]
enum Side {
    Left,
    Right,
}

/// A lamp.
#[derive(Reflect)]
struct Light {
    /// Red, green and blue.
    #[reflect(range = 0.0..=1.0)]
    color: Option<[f32; 3]>,
    /// Whom it follows.
    owner: Id,
    shape: Shape,
    children: Vec<Light>,
}

#[derive(Reflect)]
enum Shape {
    /// In all directions.
    Point,
    Spot(#[reflect(unit = "deg", range = ..=90)] f32),
    Tube {
        length: f64,
    },
}

const EXPECTED: &str = r##"{
  "$schema": "https://json-schema.org/draft/2020-12/schema",
  "title": "Scene",
  "description": "A place with its lights.",
  "type": "object",
  "properties": {
    "$type": {"const": "Scene"},
    "$versions": {
      "type": "object",
      "properties": {
        "Scene": {"const": 2}
      },
      "required": ["Scene"]
    },
    "lights": {
      "description": "All of them.",
      "type": "array",
      "items": {
        "$ref": "#/$defs/Light"
      }
    },
    "exposure": {
      "type": "number",
      "minimum": -8,
      "maximum": 8,
      "x-unit": "EV",
      "default": 0.5
    },
    "counts": {
      "type": "object",
      "additionalProperties": {
        "type": "integer",
        "minimum": 0,
        "maximum": 4294967295
      }
    },
    "pairs": {
      "type": "array",
      "items": {
        "type": "array",
        "prefixItems": [
          {
            "type": "array",
            "prefixItems": [
              {
                "title": "Id",
                "description": "Names an object.",
                "type": "integer",
                "minimum": 0,
                "maximum": 4294967295
              },
              {
                "title": "Id",
                "description": "Names an object.",
                "type": "integer",
                "minimum": 0,
                "maximum": 4294967295
              }
            ],
            "minItems": 2,
            "maxItems": 2
          },
          {
            "title": "Side",
            "enum": ["Left", "Right"]
          }
        ],
        "minItems": 2,
        "maxItems": 2
      }
    }
  },
  "required": ["$type", "$versions", "lights", "counts", "pairs"],
  "additionalProperties": false,
  "$defs": {
    "Light": {
      "title": "Light",
      "description": "A lamp.",
      "type": "object",
      "properties": {
        "color": {
          "description": "Red, green and blue.",
          "anyOf": [
            {
              "type": "array",
              "items": {
                "type": "number",
                "minimum": 0,
                "maximum": 1
              },
              "minItems": 3,
              "maxItems": 3
            },
            {"type": "null"}
          ]
        },
        "owner": {
          "title": "Id",
          "description": "Whom it follows.",
          "type": "integer",
          "minimum": 0,
          "maximum": 4294967295
        },
        "shape": {
          "$ref": "#/$defs/Shape"
        },
        "children": {
          "type": "array",
          "items": {
            "$ref": "#/$defs/Light"
          }
        }
      },
      "required": ["color", "owner", "shape", "children"],
      "additionalProperties": false
    },
    "Shape": {
      "title": "Shape",
      "oneOf": [
        {
          "description": "In all directions.",
          "const": "Point"
        },
        {
          "type": "object",
          "properties": {
            "Spot": {
              "type": "number",
              "maximum": 90,
              "x-unit": "deg"
            }
          },
          "required": ["Spot"],
          "additionalProperties": false
        },
        {
          "type": "object",
          "properties": {
            "Tube": {
              "type": "object",
              "properties": {
                "length": {
                  "type": "number"
                }
              },
              "required": ["length"],
              "additionalProperties": false
            }
          },
          "required": ["Tube"],
          "additionalProperties": false
        }
      ]
    }
  }
}
"##;

#[test]
fn a_schema_says_what_the_definition_says() {
    assert_eq!(document_schema(Scene::describe()), EXPECTED);
    Json::parse(EXPECTED).expect("a schema is JSON");
}

#[test]
fn a_type_that_contains_itself_refers_to_the_whole() {
    let schema = schema(Light::describe());
    assert!(schema.contains(r##""children": {"type": "array", "items": {"$ref": "#"}}"##), "{schema}");
    assert!(!schema.contains(r#""Light": {"#), "{schema}");
    assert!(schema.contains("$defs") && schema.starts_with(schema_alone(Light::describe()).trim_end_matches('}')));
    let names: Vec<&str> = Scene::describe().definitions().iter().map(|ty| ty.name).collect();
    assert_eq!(names, ["Scene", "Light", "Id", "Shape", "Side"]);
}

#[test]
fn simple_types_have_a_schema_too() {
    assert_eq!(
        schema(<()>::describe()),
        r#"{"type": "object", "properties": {}, "required": [], "additionalProperties": false}"#
    );
    assert_eq!(schema(i8::describe()), r#"{"type": "integer", "minimum": -128, "maximum": 127}"#);
    assert_eq!(
        schema(<BTreeSet<bool>>::describe()),
        r#"{"type": "array", "items": {"type": "boolean"}, "uniqueItems": true}"#
    );
    static NAME: Type = Type { name: "Name", docs: "At most 16 letters.", ..Type::unnamed(Kind::Text) };
    assert_eq!(schema(&NAME), r#"{"title": "Name", "description": "At most 16 letters.", "type": "string"}"#);
}
