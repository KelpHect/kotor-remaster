//! The form that pieces of scripts have in saves of the original.
//!
//! 95 pieces and 2,484 effects in six saves that the original wrote came through both ways unchanged, except for
//! `StackSize`. Those files can't be part of the repository, so what they look like is built here.

use std::sync::Arc;

use ke_formats::ResRef;
use ke_formats::gff::{Struct, Value as Field};
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_script::{Continuation, Effect, Event, Location, Program, Talent, Text, Value};

fn structure(id: u32, fields: Vec<(&str, Field)>) -> Struct {
    let mut structure = Struct::new(id);
    fields.into_iter().for_each(|(label, value)| structure.set(label, value));
    structure
}

/// The cells of a stack, each with its number.
fn cells(cells: Vec<(i8, &str, Field)>) -> Field {
    let cells = (0..)
        .zip(cells)
        .map(|(id, (kind, label, value))| structure(id, vec![("Type", Field::I8(kind)), (label, value)]));
    Field::List(cells.collect())
}

fn saved_piece() -> Struct {
    let parameters = |values: Vec<Field>| {
        Field::List(values.into_iter().map(|value| structure(0x69, vec![("Parameter", value)])).collect())
    };
    let event = vec![
        ("EventType", Field::U16(11)),
        ("IntList", parameters(vec![Field::I32(1001)])),
        ("ObjectList", parameters(vec![Field::U32(7)])),
    ];
    let location = [("OrientationX", 1.0), ("OrientationY", 0.0), ("OrientationZ", 0.0), ("PositionX", 5.0)];
    let location = location.into_iter().chain([("PositionY", 6.0), ("PositionZ", 7.0)]);
    let talent = vec![
        ("ID", Field::I32(28)),
        ("Type", Field::I32(1)),
        ("MultiClass", Field::U8(0)),
        ("Item", Field::U32(0x7f00_0000)),
        ("ItemPropertyIndex", Field::I32(-1)),
        ("CasterLevel", Field::U8(255)),
        ("MetaType", Field::U8(255)),
    ];
    const ENGINE_VALUE: &str = "GameDefinedStrct";
    let stack = cells(vec![
        (3, "Value", Field::I32(-1)),
        (4, "Value", Field::F32(0.5)),
        (5, "Value", Field::String(b"end_door".into())),
        (6, "Value", Field::U32(0x8000_0001)),
        (17, ENGINE_VALUE, Field::Struct(structure(1, event))),
        (18, ENGINE_VALUE, Field::Struct(structure(2, location.map(|(label, x)| (label, Field::F32(x))).collect()))),
        (19, ENGINE_VALUE, Field::Struct(structure(3, talent))),
    ]);
    let stack = vec![
        ("BasePointer", Field::I32(2)),
        ("StackPointer", Field::I32(7)),
        ("TotalSize", Field::I32(23)),
        ("Stack", stack),
    ];
    structure(
        0,
        vec![
            ("CodeSize", Field::I32(8)),
            ("Code", Field::Binary(vec![4, 3, 0, 0, 0, 5, 0x20, 0])),
            ("CRC", Field::U32(0)),
            ("InstructionPtr", Field::I32(6)),
            ("SecondaryPtr", Field::I32(0)),
            ("Name", Field::String(b"k_pend_time01".into())),
            ("StackSize", Field::I32(7)),
            ("Stack", Field::Struct(structure(0, stack))),
        ],
    )
}

fn script(name: &str, code: &[u8]) -> Arc<Program> {
    Program::new(ResRef::new(name).expect("short"), code)
}

#[test]
fn a_piece_of_a_script_goes_into_a_save_and_back() {
    let saved = saved_piece();
    let piece = Continuation::from_save(&saved, |_| None).expect("it holds the code");
    let event = Event { kind: 11, ints: vec![1001], objects: vec![ObjectId::new(7)], ..Event::default() };
    let expected = Continuation {
        program: script("k_pend_time01", &[4, 3, 0, 0, 0, 5, 0x20, 0]),
        position: 6,
        stack: vec![
            Value::Int(-1),
            Value::Float(0.5),
            Value::String("end_door".into()),
            Value::Object(ObjectId::new(0x8000_0001)),
            event.into(),
            Location { position: Vec3::new(5.0, 6.0, 7.0), orientation: Vec3::X }.into(),
            Talent { kind: 1, id: 28, ..Talent::default() }.into(),
        ],
        base: 2,
    };
    assert_eq!(piece, expected);
    assert_eq!(piece.to_save(), saved);
}

#[test]
fn an_effect_has_all_its_numbered_parameters_in_a_save() {
    let effect =
        Effect { subtype: 9, spell: 23, strings: ["a", "", "", "", "", "f"].map(Text::from), ..Effect::new(77, 38) };
    let saved = effect.to_save();
    let labels: Vec<_> = saved.fields.iter().map(|field| field.label.to_string()).collect();
    let numbers =
        ["Id", "Type", "SubType", "Duration", "SkipOnLoad", "ExpireDay", "ExpireTime", "CreatorId", "SpellId"];
    let lists = ["IsExposed", "NumIntegers", "IntList", "FloatList", "StringList", "ObjectList"];
    assert_eq!(labels, [&numbers[..], &lists[..]].concat());
    assert_eq!((saved.u64("Id"), saved.u32("SpellId"), saved.i32("IsExposed")), (Some(77), Some(23), Some(1)));
    let sizes = ["IntList", "FloatList", "StringList", "ObjectList"].map(|label| saved.list(label).len());
    assert_eq!(sizes, [8, 4, 6, 4]);
    assert_eq!(saved.list("ObjectList")[3], structure(6, vec![("Value", Field::U32(0x7f00_0000))]));
    assert_eq!(Effect::from_save(&saved), effect);

    let plain = Effect { ints: vec![], ..effect };
    assert!(plain.to_save().get("IntList").is_none(), "an empty list is left out");
    assert_eq!(Effect::from_save(&plain.to_save()), plain);
}

#[test]
fn a_piece_without_code_takes_the_script_of_its_name() {
    let mut saved = saved_piece();
    saved.set("Code", Field::Binary(Vec::new()));
    assert_eq!(Continuation::from_save(&saved, |_| None), None);
    let find = |name: ResRef| (name.as_str() == "k_pend_time01").then(|| script("k_pend_time01", &[0x20, 0]));
    let piece = Continuation::from_save(&saved, find).expect("the script is there");
    assert_eq!(piece.program.code(), [0x20, 0]);
}

#[test]
fn a_damaged_piece_is_refused_or_cut_to_size() {
    let mut saved = saved_piece();
    saved.set("Stack", Field::Struct(structure(0, vec![("Stack", cells(vec![(9, "Value", Field::I32(0))]))])));
    assert_eq!(Continuation::from_save(&saved, |_| None), None, "no cell has the type 9");
    saved.set("Stack", Field::Struct(structure(0, vec![("BasePointer", Field::I32(50))])));
    let piece = Continuation::from_save(&saved, |_| None).expect("an empty stack is fine");
    assert_eq!((piece.base, piece.stack), (0, vec![]));
}
