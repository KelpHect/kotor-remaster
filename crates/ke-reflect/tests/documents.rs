//! Files of older versions, and files that must be refused.

use ke_reflect::binary::{self, DocumentError};
use ke_reflect::{Reflect, json};

/// The program of today.
mod today {
    use super::*;

    #[derive(Clone, Debug, PartialEq, Reflect)]
    #[reflect(version = 2)]
    pub struct Scene {
        pub name: String,
        pub lights: Vec<Light>,
        #[reflect(since = 2, default = 1.0)]
        pub exposure: f32,
    }

    #[derive(Clone, Debug, PartialEq, Reflect)]
    #[reflect(version = 3, from = LightV2)]
    pub struct Light {
        /// Lumens.
        #[reflect(unit = "lm")]
        pub intensity: f32,
        pub shape: Shape,
    }

    /// Versions 1 and 2, which counted in watts.
    #[derive(Reflect)]
    #[reflect(name = "Light", version = 2)]
    pub struct LightV2 {
        watts: f32,
        #[reflect(since = 2)]
        radius: Option<Radius>,
    }

    #[derive(Reflect)]
    struct Radius(f32);

    impl From<LightV2> for Light {
        fn from(old: LightV2) -> Self {
            let shape = old.radius.map_or(Shape::Point, |radius| Shape::Ball { radius: radius.0 });
            Self { intensity: old.watts * 100.0, shape }
        }
    }

    #[derive(Clone, Debug, PartialEq, Reflect)]
    pub enum Shape {
        Point,
        Ball { radius: f32 },
    }
}

/// The program before that. Only its lights were different.
mod second {
    use super::*;

    #[derive(Reflect)]
    pub struct Scene {
        pub name: String,
        pub lights: Vec<Light>,
    }

    #[derive(Reflect)]
    #[reflect(version = 2)]
    pub struct Light {
        pub watts: f32,
        #[reflect(since = 2)]
        pub radius: Option<Radius>,
    }

    #[derive(Reflect)]
    pub struct Radius(pub f32);
}

/// The first program.
mod first {
    use super::*;

    #[derive(Reflect)]
    pub struct Scene {
        pub name: String,
        pub lights: Vec<Light>,
    }

    #[derive(Reflect)]
    pub struct Light {
        pub watts: f32,
    }
}

fn scene(lights: Vec<today::Light>) -> today::Scene {
    today::Scene { name: "end".to_owned(), lights, exposure: 1.0 }
}

fn ball() -> today::Light {
    today::Light { intensity: 250.0, shape: today::Shape::Ball { radius: 0.5 } }
}

#[test]
fn a_document_comes_back() {
    let scene = scene(vec![ball()]);
    assert_eq!(binary::from_document(&binary::to_document(&scene)), Ok(scene.clone()));
    let text = json::to_document(&scene);
    assert_eq!(json::from_document(&text), Ok(scene));
    let head = "{\n  \"$type\": \"Scene\",\n  \"$versions\": {\"Scene\": 2, \"Light\": 3},\n  \"name\": \"end\",\n";
    assert!(text.starts_with(head) && text.ends_with("}\n"), "{text}");
}

#[test]
fn documents_of_every_older_version_can_be_read() {
    let old = second::Scene {
        name: "end".to_owned(),
        lights: vec![
            second::Light { watts: 2.5, radius: Some(second::Radius(0.5)) },
            second::Light { watts: 1.0, radius: None },
        ],
    };
    let point = today::Light { intensity: 100.0, shape: today::Shape::Point };
    let expected = scene(vec![ball(), point.clone()]);
    assert_eq!(binary::from_document(&binary::to_document(&old)), Ok(expected.clone()));
    assert_eq!(json::from_document(&json::to_document(&old)), Ok(expected));

    let oldest = first::Scene { name: "end".to_owned(), lights: vec![first::Light { watts: 1.0 }] };
    assert_eq!(binary::from_document(&binary::to_document(&oldest)), Ok(scene(vec![point.clone()])));
    assert_eq!(json::from_document(&json::to_document(&oldest)), Ok(scene(vec![point])));
}

#[test]
fn a_damaged_document_is_refused() {
    let bytes = binary::to_document(&scene(vec![ball()]));
    for length in 0..bytes.len() {
        assert_eq!(
            binary::from_document::<today::Scene>(&bytes[..length]),
            Err(DocumentError::Damaged),
            "{length} bytes"
        );
    }
    for bit in 0..bytes.len() * 8 {
        let mut damaged = bytes.clone();
        damaged[bit / 8] ^= 1 << (bit % 8);
        assert_eq!(binary::from_document::<today::Scene>(&damaged), Err(DocumentError::Damaged), "bit {bit}");
    }
}

fn binary_refusal<T: Reflect + std::fmt::Debug>(document: &impl Reflect) -> String {
    binary::from_document::<T>(&binary::to_document(document)).expect_err("another type or version").to_string()
}

#[test]
fn a_document_of_another_program_is_refused() {
    let today = scene(vec![ball()]);
    assert_eq!(binary_refusal::<today::Light>(&today), "the file holds `Scene`; `Light` expected");
    assert_eq!(binary_refusal::<Known>(&today), "the file holds version 2 of `Scene`; this program knows it up to 1");
    let newer = json::from_document::<Known>(&json::to_document(&today)).expect_err("too new").to_string();
    assert_eq!(newer, "line 3: the file holds version 2 of `Scene`; this program knows it up to 1");

    /// The scene with a field more, but still called version 1.
    #[derive(Debug, Reflect)]
    #[reflect(name = "Scene")]
    struct Known {
        name: String,
    }
    #[derive(Reflect)]
    #[reflect(name = "Scene")]
    struct Changed {
        name: String,
        count: u32,
    }
    assert_eq!(
        binary_refusal::<Known>(&Changed { name: String::new(), count: 1 }),
        "`Scene` was changed without a new version, so this file can't be read"
    );

    #[derive(Debug, Reflect)]
    #[reflect(name = "Light", version = 3)]
    struct Forgetful {
        #[reflect(since = 3)]
        intensity: f32,
    }
    assert_eq!(
        binary_refusal::<Forgetful>(&first::Light { watts: 1.0 }),
        "version 1 of `Light` is too old for this program"
    );
}

#[test]
fn mistakes_in_a_document_of_people_are_explained() {
    let refused = |text: &str| json::from_document::<today::Scene>(text).expect_err(text).to_string();
    let head = "\"$type\": \"Scene\", \"$versions\": {\"Scene\": 2, \"Light\": 3}";
    assert_eq!(refused("{\n\"name\": \"x\"}"), format!("line 1: `$type` is missing: start with `{head}`"));
    assert_eq!(
        refused("{\"$type\": \"Scene\", \"name\": \"x\"}"),
        format!("line 1: `$versions` is missing: start with `{head}`")
    );
    assert_eq!(
        refused("{\"$type\": \"Light\",\n\"$versions\": {}}"),
        "line 1: the file holds `Light`; `Scene` expected"
    );
    assert_eq!(
        refused("{\"$type\": \"Scene\",\n\"$versions\": {\"Light\": 3}}"),
        "line 2: `$versions` doesn't say which version of `Scene` this is"
    );
    assert_eq!(
        refused("{\"$type\": \"Scene\",\n\"$versions\": {\"Scene\": 2, \"Lamp\": 1}}"),
        "line 2: the file holds the type `Lamp`, which a `Scene` doesn't contain"
    );
    // The version of the light isn't named, so it is the first one, which had watts.
    let text = "{\"$type\": \"Scene\", \"$versions\": {\"Scene\": 2}, \"name\": \"\", \"exposure\": 1,\n\"lights\": [{\"intensity\": 1}]}";
    assert_eq!(
        refused(text),
        "line 2: lights[0]: there is no field `intensity`; there are watts (in version 1 of `Light`, which this file has \
         by its `$versions`)\nline 2: lights[0]: the field `watts` is missing and has no default (in version 1 of \
         `Light`, which this file has by its `$versions`)"
    );
}
