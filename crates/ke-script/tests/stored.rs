//! What waits in a save: pieces of scripts with everything on their stack.

use std::sync::Arc;

use ke_formats::ResRef;
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::{Reflect, binary, compare, json};
use ke_script::{Continuation, Effect, Event, Location, Program, Random, Talent, Text, Value};

fn piece() -> Continuation {
    let inner = Arc::new(Effect::new(8, 3));
    let effect = Effect { links: [Some(inner), None], floats: [1.5, 0.0, -0.0, 2.0], ..Effect::new(7, 40) };
    let event = Event { kind: 11, ints: vec![-5], objects: vec![ObjectId::new(300)], ..Event::default() };
    let location = Location { position: Vec3::new(1.0, 2.0, 3.0), orientation: Vec3::Y };
    let stack = vec![
        Value::Int(-1),
        Value::Float(0.25),
        Value::String(Text::new(b"\xe7\xe3o")),
        Value::Object(ObjectId::INVALID),
        effect.into(),
        event.into(),
        location.into(),
        Talent { kind: 1, id: 28, ..Talent::default() }.into(),
    ];
    let program = Program::new(ResRef::new("k_later").expect("short"), &[0x2d, 0, 0x20, 0]);
    Continuation { program, position: 2, stack, base: 1 }
}

#[test]
fn a_piece_of_a_script_comes_back_as_it_was() {
    let piece = piece();
    let file = binary::to_document(&piece);
    assert_eq!(binary::from_document::<Continuation>(&file).as_ref(), Ok(&piece));
}

#[test]
fn a_change_to_another_script_can_be_taken_back() {
    let before = piece();
    let other = Program::new(ResRef::new("k_other").expect("short"), &[0x2d, 0]);
    let after = Continuation { program: other, position: 1, ..piece() };
    let mut now = after.clone();
    for change in compare(&before, &after).into_iter().rev() {
        change.reversed().apply(&mut now).expect("the part is there");
    }
    assert_eq!(now, before);
}

#[test]
fn a_cut_off_piece_is_refused() {
    let file = binary::to_bytes(&piece());
    for length in 0..file.len() {
        assert!(binary::from_bytes::<Continuation>(&file[..length]).is_err(), "{length} bytes");
    }
}

#[test]
fn a_stream_of_random_numbers_goes_on_after_a_save() {
    let mut random = Random::new(5);
    random.draw();
    let mut loaded: Random = binary::from_bytes(&binary::to_bytes(&random)).expect("just written");
    assert_eq!(loaded.draw(), random.draw());
}

/// Tools show strings in this form, so the letters of the western languages have to stay readable.
#[test]
fn strings_keep_their_letters_in_text_files() {
    let name = Text::new(b"\xe7\xe3o");
    assert_eq!(json::from_text::<Text>("\"ção\"").as_ref(), Ok(&name));
    assert!(json::from_text::<Text>("\"漢\"").is_err(), "no byte stands for this letter");
    assert_eq!(Text::describe().name, "Text");
}
