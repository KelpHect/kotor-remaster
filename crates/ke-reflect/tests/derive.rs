//! What the derive macro makes of a definition: the description, the binary form and the replacing of parts.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use ke_math::{Quat, Vec3};
use ke_reflect::{Decoder, Edit, Encoder, Kind, Limits, Reflect, Type, hash, layout_hash};

fn encode<T: Reflect>(value: &T) -> Vec<u8> {
    let mut out = Encoder::new();
    value.encode(&mut out);
    out.into_bytes()
}

/// Reads the value and checks that nothing is left.
fn decode<T: Reflect>(bytes: &[u8]) -> T {
    let mut input = Decoder::new(bytes);
    let value = T::decode(&mut input).expect("the bytes come from the encoder");
    assert_eq!(input.remaining(), 0);
    value
}

fn stored(ty: &Type) -> Vec<&'static str> {
    let Kind::Struct(fields) = &ty.kind else { panic!("{ty:?} isn't a struct") };
    fields.stored.iter().map(|field| field.name).collect()
}

/// Names an object.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Reflect)]
struct Id(u32);

/// A creature
/// of the "test" world.
#[derive(Clone, Debug, PartialEq, Reflect)]
struct Creature {
    /// Its life.
    #[reflect(unit = "points", range = -10..=250, default = 12)]
    pub hit_points: i32,
    pub(crate) tag: Arc<str>,
    target: Option<Id>,
    r#type: Class,
    effects: Vec<Effect>,
    #[reflect(rebuilt)]
    model: Option<Handle>,
    numbers: BTreeMap<String, i32>,
    seen: BTreeSet<Id>,
    queue: VecDeque<(Id, u8)>,
    scripts: [Box<str>; 3],
}

/// Something that only lives in memory.
#[derive(Clone, Debug, PartialEq)]
struct Handle;

#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
enum Class {
    Soldier = 4,
    Scout = 7,
}

#[derive(Clone, Debug, PartialEq, Reflect)]
enum Effect {
    /// Until dispelled.
    Permanent,
    Heal(#[reflect(range = 0..)] u32),
    Poison {
        damage: f32,
        #[reflect(unit = "s")]
        left: f64,
        #[reflect(rebuilt)]
        icon: Option<Handle>,
    },
    Both(Box<Effect>, Box<Effect>),
}

fn creature() -> Creature {
    let poison = Effect::Poison { damage: 1.5, left: 0.1, icon: Some(Handle) };
    Creature {
        hit_points: -3,
        tag: "end_door".into(),
        target: Some(Id(0x7f00_0000)),
        r#type: Class::Scout,
        effects: vec![Effect::Permanent, Effect::Both(Box::new(Effect::Heal(300)), Box::new(poison))],
        model: Some(Handle),
        numbers: BTreeMap::from([("b".to_owned(), 1), ("a".to_owned(), i32::MIN)]),
        seen: BTreeSet::from([Id(3), Id(1)]),
        queue: VecDeque::from([(Id(1), 200)]),
        scripts: ["".into(), "k_def".into(), "ação".into()],
    }
}

#[test]
fn a_value_comes_back_without_what_is_rebuilt() {
    let mut expected = creature();
    expected.model = None;
    let Effect::Both(_, poison) = &mut expected.effects[1] else { unreachable!() };
    **poison = Effect::Poison { damage: 1.5, left: 0.1, icon: None };
    assert_eq!(decode::<Creature>(&encode(&creature())), expected);
}

#[test]
fn the_binary_form_is_small_and_fixed() {
    assert_eq!(encode(&Id(5)), [5]);
    assert_eq!(encode(&(300_u32, -1_i32, 200_u8, true)), [0xac, 2, 1, 200, 1]);
    assert_eq!(encode(&(u64::MAX, i64::MIN)), [[0xff; 9].as_slice(), &[1], &[0xff; 9], &[1]].concat());
    assert_eq!(encode(&vec!["ab".to_owned(), String::new()]), [2, 2, b'a', b'b', 0]);
    assert_eq!(encode(&Class::Scout), [1], "a variant is stored by its position");
    assert_eq!(encode(&Effect::Heal(7)), [1, 7]);
    assert_eq!(encode(&Some(1.0_f32)), [1, 0, 0, 0x80, 0x3f]);
}

#[test]
fn a_vector_is_an_array_of_its_parts() {
    let place = (Vec3::new(1.0, -2.0, 0.5), Quat::from_xyzw(0.0, 0.6, 0.0, 0.8));
    let bytes = encode(&place);
    assert_eq!(bytes, encode(&([1.0_f32, -2.0, 0.5], [0.0_f32, 0.6, 0.0, 0.8])));
    assert_eq!(decode::<(Vec3, Quat)>(&bytes), place);
    let mut moved = place;
    moved.edit(&[0, 2], Edit::Replace, &mut Decoder::new(&encode(&7.0_f32))).expect("z");
    assert_eq!(moved, (Vec3::new(1.0, -2.0, 7.0), place.1));
}

#[test]
fn numbers_keep_every_bit() {
    for value in [0.0, -0.0, f32::MIN_POSITIVE, f32::INFINITY, f32::from_bits(0x7fc0_1234)] {
        assert_eq!(decode::<f32>(&encode(&value)).to_bits(), value.to_bits());
    }
    for value in [i64::MIN, -129, -128, -65, -64, -1, 0, 63, 64, 127, 128, i64::MAX] {
        assert_eq!(decode::<i64>(&encode(&value)), value);
        assert_eq!(decode::<u64>(&encode(&value.cast_unsigned())), value.cast_unsigned());
    }
}

#[test]
fn the_description_says_what_the_definition_says() {
    let ty = Creature::describe();
    assert_eq!((ty.name, ty.docs, ty.version), ("Creature", "A creature\nof the \"test\" world.", 1));
    let Kind::Struct(fields) = &ty.kind else { panic!("{ty:?}") };
    assert_eq!(fields.rebuilt, ["model"]);
    let names = ["hit_points", "tag", "target", "type", "effects", "numbers", "seen", "queue", "scripts"];
    assert_eq!(stored(ty), names);
    let life = &fields.stored[0];
    assert_eq!((life.docs, life.unit), ("Its life.", "points"));
    assert_eq!(life.limits, Limits { min: Some(-10.0), max: Some(250.0) });
    let mut default = Encoder::new();
    life.default.expect("it has a default")(&mut default);
    assert_eq!(decode::<i32>(default.as_bytes()), 12);
    assert!(fields.stored[1].default.is_none());

    let Kind::Enum([permanent, heal, poison, _]) = &Effect::describe().kind else { panic!("four variants") };
    assert_eq!((permanent.name, permanent.docs), ("Permanent", "Until dispelled."));
    assert_eq!((heal.fields.named, heal.fields.stored[0].limits.min), (false, Some(0.0)));
    assert_eq!((poison.fields.stored[1].unit, poison.fields.rebuilt), ("s", ["icon"].as_slice()));
}

/// The second version of a door, which had only a lock before.
#[derive(Debug, PartialEq, Reflect)]
#[reflect(version = 4, from = OldDoor)]
struct Door {
    locked: bool,
    /// Whether it can be broken.
    #[reflect(since = 4, default = 30)]
    hardness: u8,
    state: DoorState,
}

/// Versions 1 and 2, in which a door was a text and later got a lock.
#[derive(Reflect)]
#[reflect(name = "Door", version = 2)]
struct OldDoor {
    state: String,
    #[reflect(since = 2)]
    locked: bool,
}

impl From<OldDoor> for Door {
    fn from(old: OldDoor) -> Self {
        let state = if old.state == "open" { DoorState::Open } else { DoorState::Closed };
        Self { locked: old.locked, hardness: 1, state }
    }
}

#[derive(Debug, PartialEq, Reflect)]
#[reflect(version = 2)]
enum DoorState {
    Open,
    Closed,
    #[reflect(since = 2)]
    Broken,
}

#[test]
fn older_versions_become_the_current_one() {
    let read =
        |bytes: &[u8], versions: &[(&'static str, u32)]| Door::decode(&mut Decoder::with_versions(bytes, versions));
    let door = |locked, hardness, state| Ok(Door { locked, hardness, state });
    assert_eq!(read(&[1, 9, 2], &[]), door(true, 9, DoorState::Broken));
    assert_eq!(read(&[1, 0], &[("Door", 3), ("DoorState", 1)]), door(true, 30, DoorState::Open));
    assert_eq!(read(&[4, b'o', b'p', b'e', b'n', 1], &[("Door", 2)]), door(true, 1, DoorState::Open));
    assert_eq!(read(&[0], &[("Door", 1)]), door(false, 1, DoorState::Closed));
}

#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(default)]
struct Settings {
    volume: f32,
    #[reflect(default = "en".to_owned())]
    language: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { volume: 0.8, language: "from the type".to_owned() }
    }
}

#[test]
fn the_default_of_a_type_gives_the_defaults_of_its_fields() {
    let Kind::Struct(fields) = &Settings::describe().kind else { panic!("a struct") };
    let mut out = Encoder::new();
    for field in fields.stored {
        field.default.expect("every field has a default")(&mut out);
    }
    let expected = Settings { language: "en".to_owned(), ..Settings::default() };
    assert_eq!(decode::<Settings>(out.as_bytes()), expected, "a field's own default goes first");
}

#[test]
fn a_part_is_replaced_in_place() {
    let mut value = creature();
    let mut replace = |path: &[usize], bytes: &[u8]| value.edit(path, Edit::Replace, &mut Decoder::new(bytes));
    replace(&[0], &encode(&77_i32)).expect("hit_points");
    replace(&[2, 0], &encode(&9_u32)).expect("the number inside the option");
    replace(&[4, 1, 1, 0], &encode(&2.5_f32)).expect("the damage of the second part of the second effect");
    replace(&[5, 0], &encode(&5_i32)).expect("the entry with the first key");
    replace(&[7, 0, 1], &encode(&6_u8)).expect("the second half of the first item");
    replace(&[8, 1], &encode(&"new".to_owned())).expect("the second script");
    assert!(replace(&[4, 7], &encode(&Effect::Permanent)).is_err(), "there are two effects");
    assert!(replace(&[9], &[0]).is_err(), "there are nine stored fields");
    assert!(replace(&[3], &[2]).is_err(), "there are two classes");

    let mut expected = creature();
    expected.hit_points = 77;
    expected.target = Some(Id(9));
    let Effect::Both(_, poison) = &mut expected.effects[1] else { unreachable!() };
    **poison = Effect::Poison { damage: 2.5, left: 0.1, icon: Some(Handle) };
    expected.numbers.insert("a".to_owned(), 5);
    expected.queue[0].1 = 6;
    expected.scripts[1] = "new".into();
    assert_eq!(value, expected, "the model is still there, because it isn't part of what was replaced");
}

#[test]
fn damaged_bytes_are_refused() {
    let bytes = encode(&creature());
    for length in 0..bytes.len() {
        assert!(Creature::decode(&mut Decoder::new(&bytes[..length])).is_err(), "cut off after {length} bytes");
    }
    for place in 0..bytes.len() {
        for value in [0, 1, 0x7f, 0x80, 0xff] {
            let mut damaged = bytes.clone();
            damaged[place] = value;
            // Many changes give another valid value. What counts is that none of them panics or takes for ever.
            let _ = Creature::decode(&mut Decoder::new(&damaged));
        }
    }
    let refused = |result: Result<String, ke_reflect::DecodeError>| result.expect_err("damaged").to_string();
    assert_eq!(refused(String::decode(&mut Decoder::new(&[1, 0xff]))), "byte 0: the text isn't valid UTF-8");
    assert_eq!(
        refused(String::decode(&mut Decoder::new(&[9, b'a']))),
        "byte 0: 9 items don't fit into the 1 bytes left"
    );
    assert!(u64::decode(&mut Decoder::new(&[[0xff; 9].as_slice(), &[2]].concat())).is_err(), "65 bits");
    assert!(u16::decode(&mut Decoder::new(&encode(&70_000_u32))).is_err());
    assert!(BTreeSet::<u8>::decode(&mut Decoder::new(&[2, 5, 5])).is_err(), "the same value twice");
    assert!(BTreeMap::<u8, u8>::decode(&mut Decoder::new(&[2, 5, 0, 5, 1])).is_err(), "the same key twice");
}

#[test]
fn values_inside_each_other_cannot_exhaust_the_stack() {
    let nested = vec![3; 1 << 20];
    let error = Effect::decode(&mut Decoder::new(&nested)).expect_err("a million levels");
    assert_eq!(error.problem, "values lie more than 100 levels deep");
}

#[test]
fn the_hash_follows_what_is_stored() {
    let value = creature();
    let mut other = creature();
    other.model = None;
    assert_eq!(hash(&value), hash(&other), "the model is rebuilt after loading");
    other.scripts[2] = "acao".into();
    assert_ne!(hash(&value), hash(&other));
}

#[test]
fn every_bit_changes_the_hash() {
    let mut seen = BTreeSet::new();
    for length in 0..70 {
        let mut bytes = vec![0_u8; length];
        let hash_of = |bytes: &[u8]| {
            let mut out = Encoder::new();
            out.bytes(bytes);
            out.hash()
        };
        assert!(seen.insert(hash_of(&bytes)), "{length} zeros");
        for bit in 0..length * 8 {
            bytes[bit / 8] ^= 1 << (bit % 8);
            assert!(seen.insert(hash_of(&bytes)), "bit {bit} of {length} bytes");
            bytes[bit / 8] ^= 1 << (bit % 8);
        }
    }
}

/// A list that several places share.
#[derive(Clone, Debug, PartialEq, Reflect)]
struct Shared {
    first: Arc<Vec<u8>>,
    second: Arc<Vec<u8>>,
}

#[test]
fn a_shared_value_is_changed_in_one_place_only() {
    let list = Arc::new(vec![1, 2]);
    let mut shared = Shared { first: Arc::clone(&list), second: list };
    assert_eq!(decode::<Shared>(&encode(&shared)), shared);
    shared.edit(&[0, 1], Edit::Replace, &mut Decoder::new(&encode(&7_u8))).expect("there is a second item");
    assert_eq!((shared.first.as_slice(), shared.second.as_slice()), (&[1, 7][..], &[1, 2][..]));
}

#[test]
fn the_layout_hash_follows_the_stored_form_alone() {
    mod documented {
        use super::*;

        /// A place.
        #[derive(Reflect)]
        pub struct Place {
            /// How far north.
            #[reflect(range = 0.0..=1.0, unit = "m")]
            north: f32,
            /// What it is.
            class: Class,
        }
    }
    mod plain {
        use super::*;

        #[derive(Reflect)]
        pub struct Place {
            north: f32,
            class: Class,
        }
    }
    mod other {
        use super::*;

        #[derive(Reflect)]
        pub struct Place {
            north: f32,
            class: Kind,
        }

        #[derive(Reflect)]
        #[reflect(name = "Class")]
        enum Kind {
            Soldier,
            Scout,
            Scoundrel,
        }
    }
    let of = |ty: &'static Type| layout_hash(ty);
    assert_eq!(of(documented::Place::describe()), of(plain::Place::describe()));
    assert_ne!(of(plain::Place::describe()), of(other::Place::describe()), "a type inside has another form");
}
