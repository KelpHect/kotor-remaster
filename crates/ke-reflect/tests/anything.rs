//! What must hold for every value: thousands of them, made by chance but the same in every run.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use ke_math::Vec3;
use ke_reflect::json::{self, AnyJson, Json};
use ke_reflect::{Change, Reflect, Value, binary, compare, hash, read_part, remove_part, write_part};

/// Something of every kind, inside each other.
#[derive(Clone, Debug, PartialEq, Reflect)]
struct Everything {
    truth: bool,
    small: i8,
    long: u64,
    real: f64,
    place: Vec3,
    text: String,
    shared: Arc<str>,
    maybe: Option<Id>,
    doubtful: Option<Option<u16>>,
    form: Form,
    children: Vec<Everything>,
    by_name: BTreeMap<String, Form>,
    by_id: BTreeMap<Id, Vec<u8>>,
    by_pair: BTreeMap<(u8, Side), i32>,
    names: BTreeSet<String>,
    queue: VecDeque<(Id, Option<f32>)>,
    fixed: [Side; 2],
    any: AnyJson,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Reflect)]
struct Id(u32);

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Reflect)]
enum Side {
    Left,
    Right,
}

#[derive(Clone, Debug, PartialEq, Reflect)]
enum Form {
    Nothing,
    Wrapped(Box<Form>),
    Pair(i32, String),
    Fields { r#type: Side, list: Vec<Option<Side>> },
}

/// Numbers that look random. The small ranges make equal keys and equal values likely.
struct Chance(u64);

impl Chance {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 33) % limit
    }

    fn some<T>(&mut self, most: u64, make: impl Fn(&mut Self) -> T) -> Vec<T> {
        (0..self.below(most + 1)).map(|_| make(self)).collect()
    }

    fn text(&mut self) -> String {
        let words = ["", "a", "b", "7", "a.b", "[0]", "x y", "\"q\"", "\\", "\n", "ç€", "\u{1f600}", "null"];
        words[self.below(words.len() as u64) as usize].to_owned()
    }

    fn side(&mut self) -> Side {
        if self.below(2) == 0 { Side::Left } else { Side::Right }
    }

    fn form(&mut self, depth: u32) -> Form {
        match self.below(4) {
            1 if depth < 3 => Form::Wrapped(Box::new(self.form(depth + 1))),
            2 => Form::Pair(self.below(5) as i32 - 2, self.text()),
            3 => Form::Fields {
                r#type: self.side(),
                list: self.some(3, |chance| (chance.below(2) == 0).then(|| chance.side())),
            },
            _ => Form::Nothing,
        }
    }

    fn real(&mut self) -> f64 {
        [0.0, -0.0, 0.1, -1e300, 5e-324, f64::INFINITY, 1.0 / 3.0][self.below(7) as usize]
    }

    fn everything(&mut self, depth: u32) -> Everything {
        let children = if depth < 2 { self.some(3, |chance| chance.everything(depth + 1)) } else { Vec::new() };
        let any = ["null", "[1, {}]", "\"x\"", "{\"a\": 1.50}"][self.below(4) as usize];
        Everything {
            truth: self.below(2) == 0,
            small: self.below(256) as u8 as i8,
            long: [0, 127, 128, u64::MAX][self.below(4) as usize],
            real: self.real(),
            place: Vec3::new(self.real() as f32, 1.0, self.below(3) as f32),
            text: self.text(),
            shared: self.text().into(),
            maybe: (self.below(2) == 0).then(|| Id(self.below(3) as u32)),
            doubtful: [None, Some(None), Some(Some(300))][self.below(3) as usize],
            form: self.form(0),
            children,
            by_name: self.some(4, |chance| (chance.text(), chance.form(2))).into_iter().collect(),
            by_id: self
                .some(4, |chance| (Id(chance.below(5) as u32), chance.some(3, |chance| chance.below(200) as u8)))
                .into_iter()
                .collect(),
            by_pair: self.some(4, |chance| ((chance.below(2) as u8, chance.side()), 5)).into_iter().collect(),
            names: self.some(4, Self::text).into_iter().collect(),
            queue: self.some(3, |chance| (Id(1), Some(chance.real() as f32))).into(),
            fixed: [self.side(), self.side()],
            any: AnyJson::new(any).expect("valid JSON"),
        }
    }
}

#[test]
fn every_value_survives_every_form() {
    let mut chance = Chance(1);
    for _ in 0..2000 {
        let value = chance.everything(0);
        assert_eq!(binary::from_document(&binary::to_document(&value)).as_ref(), Ok(&value));
        assert_eq!(json::from_text(&json::to_line(&value)).as_ref(), Ok(&value));
        assert_eq!(json::from_document(&json::to_document(&value)).as_ref(), Ok(&value));
        let read: Everything = json::from_text(&json::to_text(&value)).expect("the same text in lines");
        assert_eq!(hash(&read), hash(&value), "every bit is the same");
    }
}

#[test]
fn the_changes_between_two_values_lead_there_and_back() {
    let mut chance = Chance(2);
    for _ in 0..2000 {
        let (before, after) = (chance.everything(0), chance.everything(0));
        let changes = compare(&before, &after);
        let mut value = before.clone();
        for change in &changes {
            change.apply(&mut value).unwrap_or_else(|error| panic!("{change}: {error}"));
        }
        assert_eq!(hash(&value), hash(&after));
        for change in changes.into_iter().rev().map(Change::reversed) {
            change.apply(&mut value).unwrap_or_else(|error| panic!("{change}: {error}"));
        }
        assert_eq!(hash(&value), hash(&before));
    }
}

/// Every part of a value below a path, with its own path.
fn all_parts(value: &Value, path: &str, found: &mut Vec<(String, Value)>) {
    for (path, part) in value.parts(path) {
        all_parts(&part, &path, found);
        found.push((path, part));
    }
}

#[test]
fn every_part_has_a_path_that_reads_and_writes_it() {
    let mut chance = Chance(3);
    for _ in 0..60 {
        let (value, other) = (chance.everything(1), chance.everything(1));
        let mut parts = Vec::new();
        all_parts(&Value::of(&value), "", &mut parts);
        for (path, part) in parts {
            assert_eq!(read_part(&value, &path).as_ref(), Ok(&part), "{path}");
            let mut copy = value.clone();
            let same = part.to_string();
            write_part(&mut copy, &path, &Json::parse(&same).expect("valid JSON")).expect(&path);
            assert_eq!(hash(&copy), hash(&value), "{path} got the value it had");
            if let Ok(removed) = remove_part(&mut copy, &path) {
                assert_ne!(hash(&copy), hash(&value), "{path}");
                removed.reversed().apply(&mut copy).expect(&path);
                assert_eq!(hash(&copy), hash(&value), "{path} came back");
            }
            // The same part of another value, if it has one.
            if let Ok(part) = read_part(&other, &path) {
                let written = write_part(&mut copy, &path, &Json::parse(&part.to_string()).expect("valid JSON"));
                if written.is_ok() {
                    assert_eq!(read_part(&copy, &path).as_ref(), Ok(&part), "{path}");
                }
            }
        }
    }
}

#[test]
fn damaged_texts_and_paths_give_an_error_and_never_a_panic() {
    let mut chance = Chance(4);
    let value = chance.everything(0);
    let text = json::to_text(&value);
    for (end, _) in text.char_indices() {
        assert!(json::from_text::<Everything>(&text[..end]).is_err(), "cut off after {end} bytes");
    }
    let mut paths = Vec::new();
    all_parts(&Value::of(&value), "", &mut paths);
    let paths = paths.into_iter().map(|(path, _)| path);
    for mut text in std::iter::repeat_n(text, 3000).chain(paths) {
        let places: Vec<usize> = text.char_indices().map(|(place, _)| place).collect();
        let place = places[chance.below(places.len() as u64) as usize];
        let with =
            ["\"", "[", "]", "{", "}", ",", ":", ".", "\\", "0", "-", "é", "\u{0}", "null"][chance.below(14) as usize];
        text.remove(place);
        text.insert_str(place, with);
        // Many of these are still right. What counts is that none of them panics.
        let _ = json::from_text::<Everything>(&text);
        let _ = read_part(&value, &text);
    }
}
