//! Small programs, each run on the machine and compared with what the original's interpreter does (K1 0x005d2bd0,
//! unless another address is named).

use ke_formats::ResRef;

use super::*;
use crate::{Effect, Event, Location, Talent};

const COPY_DOWN: u8 = 0x01;
const RESERVE: u8 = 0x02;
const COPY_TOP: u8 = 0x03;
const BOTH: u8 = 0x06;
const EITHER: u8 = 0x07;
const BIT_OR: u8 = 0x08;
const BIT_XOR: u8 = 0x09;
const BIT_AND: u8 = 0x0A;
const EQUAL: u8 = 0x0B;
const UNEQUAL: u8 = 0x0C;
const AT_LEAST: u8 = 0x0D;
const MORE: u8 = 0x0E;
const LESS: u8 = 0x0F;
const AT_MOST: u8 = 0x10;
const SHIFT_LEFT: u8 = 0x11;
const SHIFT_RIGHT: u8 = 0x12;
const SHIFT_RIGHT_UNSIGNED: u8 = 0x13;
const ADD: u8 = 0x14;
const SUBTRACT: u8 = 0x15;
const MULTIPLY: u8 = 0x16;
const DIVIDE: u8 = 0x17;
const REMAINDER: u8 = 0x18;
const NEGATE: u8 = 0x19;
const COMPLEMENT: u8 = 0x1A;
const DROP: u8 = 0x1B;
const STORE_ALL: u8 = 0x1C;
const JUMP: u8 = 0x1D;
const CALL: u8 = 0x1E;
const JUMP_ZERO: u8 = 0x1F;
const RETURN: u8 = 0x20;
const NOT: u8 = 0x22;
const DECREASE: u8 = 0x23;
const INCREASE: u8 = 0x24;
const JUMP_NOT_ZERO: u8 = 0x25;
const COPY_DOWN_BASE: u8 = 0x26;
const COPY_TOP_BASE: u8 = 0x27;
const DECREASE_BASE: u8 = 0x28;
const INCREASE_BASE: u8 = 0x29;
const SAVE_BASE: u8 = 0x2A;
const RESTORE_BASE: u8 = 0x2B;
const STORE_STATE: u8 = 0x2C;

const INTS: u8 = 0x20;
const FLOATS: u8 = 0x21;
const OBJECTS: u8 = 0x22;
const STRINGS: u8 = 0x23;
const INT_FLOAT: u8 = 0x25;
const FLOAT_INT: u8 = 0x26;
const EFFECTS: u8 = 0x30;
const VECTORS: u8 = 0x3A;
const VECTOR_FLOAT: u8 = 0x3B;
const FLOAT_VECTOR: u8 = 0x3C;

/// Puts a program together.
#[derive(Clone, Default)]
struct Code(Vec<u8>);

impl Code {
    fn new() -> Self {
        Self::default()
    }

    fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }

    fn op(self, code: u8, form: u8) -> Self {
        self.raw(&[code, form])
    }

    fn with(self, code: u8, form: u8, operand: i32) -> Self {
        self.op(code, form).raw(&operand.to_be_bytes())
    }

    fn int(self, value: i32) -> Self {
        self.with(0x04, 3, value)
    }

    fn float(self, value: f32) -> Self {
        self.op(0x04, 4).raw(&value.to_be_bytes())
    }

    fn vector(self, x: f32, y: f32, z: f32) -> Self {
        self.float(x).float(y).float(z)
    }

    fn string(self, text: &[u8]) -> Self {
        self.op(0x04, 5).raw(&(text.len() as u16).to_be_bytes()).raw(text)
    }

    fn object(self, number: i32) -> Self {
        self.with(0x04, 6, number)
    }

    fn copy(self, code: u8, offset: i32, size: u16) -> Self {
        self.with(code, 1, offset).raw(&size.to_be_bytes())
    }

    fn compare(self, code: u8, size: u16) -> Self {
        self.op(code, 0x24).raw(&size.to_be_bytes())
    }

    fn destruct(self, size: u16, offset: u16, keep: u16) -> Self {
        let sizes = [size, offset, keep].map(u16::to_be_bytes);
        self.op(0x21, 1).raw(sizes.as_flattened())
    }

    fn action(self, number: u16, passed: u8) -> Self {
        self.op(0x05, 0).raw(&number.to_be_bytes()).raw(&[passed])
    }

    fn store(self, resume: u8, base: i32, top: i32) -> Self {
        self.with(STORE_STATE, resume, base).raw(&top.to_be_bytes())
    }

    fn end(self) -> Self {
        self.op(RETURN, 0)
    }

    fn program(&self) -> Arc<Program> {
        Program::new(ResRef::new("test").expect("short"), &self.0)
    }
}

/// Answers every action as if it knew nothing.
struct Nobody;

impl Host for Nobody {
    fn action(&mut self, _: &mut Machine, _: Action, _: &Args) -> Result<Answer, Fault> {
        Ok(Answer::Unset)
    }
}

/// Runs a program and gives the stack it leaves, which a caller of the machine never sees.
fn stack_after(host: &mut dyn Host, code: &Code) -> Result<Vec<Value>, Fault> {
    stack_in(Game::K1, host, code)
}

fn stack_in(game: Game, host: &mut dyn Host, code: &Code) -> Result<Vec<Value>, Fault> {
    let mut machine = Machine::new(game);
    let program = code.program();
    machine.returns.push(END);
    machine.scripts.push(Running { program: Arc::clone(&program), object: ObjectId::new(0x1234), op: 0 });
    machine.execute(host, &program, 0).map_err(|(_, fault)| fault)?;
    Ok(machine.stack)
}

#[track_caller]
fn leaves(code: Code, stack: &[Value]) {
    assert_eq!(stack_after(&mut Nobody, &code.end()).as_deref(), Ok(stack));
}

#[track_caller]
fn fails(code: Code, fault: Fault) {
    assert_eq!(stack_after(&mut Nobody, &code.end()), Err(fault));
}

fn int(value: i32) -> Value {
    Value::Int(value)
}

fn float(value: f32) -> Value {
    Value::Float(value)
}

fn string(value: &str) -> Value {
    Value::String(value.into())
}

fn vector(x: f32, y: f32, z: f32) -> [Value; 3] {
    [x, y, z].map(Value::Float)
}

fn on_ints(op: u8, a: i32, b: i32) -> Code {
    Code::new().int(a).int(b).op(op, INTS)
}

fn on_floats(op: u8, a: f32, b: f32) -> Code {
    Code::new().float(a).float(b).op(op, FLOATS)
}

fn on_strings(op: u8, a: &str, b: &str) -> Code {
    Code::new().string(a.as_bytes()).string(b.as_bytes()).op(op, STRINGS)
}

#[test]
fn whole_numbers_have_32_bits_and_wrap() {
    leaves(on_ints(ADD, 2, 3), &[int(5)]);
    leaves(on_ints(ADD, i32::MAX, 1), &[int(i32::MIN)]);
    leaves(on_ints(SUBTRACT, i32::MIN, 1), &[int(i32::MAX)]);
    leaves(on_ints(MULTIPLY, 65536, 65536), &[int(0)]);
    leaves(Code::new().int(i32::MIN).op(NEGATE, 3), &[int(i32::MIN)]);
}

#[test]
fn division_rounds_towards_zero_and_fails_where_the_processor_would() {
    leaves(on_ints(DIVIDE, -7, 2), &[int(-3)]);
    leaves(on_ints(REMAINDER, -7, 2), &[int(-1)]);
    fails(on_ints(DIVIDE, 1, 0), Fault::DivisionByZero);
    fails(on_ints(REMAINDER, 1, 0), Fault::DivisionByZero);
    fails(on_ints(DIVIDE, i32::MIN, -1), Fault::DivisionOverflow);
    fails(on_ints(REMAINDER, i32::MIN, -1), Fault::DivisionOverflow);
}

#[test]
fn decimal_numbers_have_single_precision() {
    leaves(on_floats(ADD, 16_777_216.0, 1.0), &[float(16_777_216.0)]);
    leaves(on_floats(SUBTRACT, 1.5, 0.25), &[float(1.25)]);
    leaves(on_floats(MULTIPLY, 1.5, 2.0), &[float(3.0)]);
    leaves(on_floats(DIVIDE, 1.0, 3.0), &[float(0.333_333_34)]);
    leaves(Code::new().float(1.5).op(NEGATE, 4), &[float(-1.5)]);
    fails(on_floats(DIVIDE, 1.0, 0.0), Fault::DivisionByZero);
    fails(on_floats(DIVIDE, 1.0, -0.0), Fault::DivisionByZero);
    fails(on_floats(REMAINDER, 5.0, 2.0), Fault::BadOperands);
}

#[test]
fn mixed_numbers_become_decimal() {
    leaves(Code::new().int(3).float(0.5).op(ADD, INT_FLOAT), &[float(3.5)]);
    leaves(Code::new().float(0.5).int(3).op(SUBTRACT, FLOAT_INT), &[float(-2.5)]);
    // 2^24 + 1 has no place in 24 bits.
    leaves(Code::new().int(16_777_217).float(0.0).op(ADD, INT_FLOAT), &[float(16_777_216.0)]);
    fails(Code::new().int(1).float(0.0).op(DIVIDE, INT_FLOAT), Fault::DivisionByZero);
}

#[test]
fn operands_of_the_wrong_type_end_the_script() {
    // K1 0x005d24c0, 0x005d2510 and 0x005d25e0.
    fails(Code::new().float(1.0).int(1).op(ADD, INTS), Fault::Stack);
    fails(Code::new().int(1).int(1).op(ADD, FLOATS), Fault::Stack);
    fails(Code::new().int(1).string(b"a").op(ADD, STRINGS), Fault::Stack);
    fails(Code::new().int(1).op(ADD, INTS), Fault::Stack);
    fails(Code::new().int(1).int(1).op(ADD, EFFECTS), Fault::BadOperands);
    fails(on_floats(BOTH, 1.0, 1.0), Fault::BadOperands);
    fails(Code::new().string(b"a").op(NEGATE, 5), Fault::BadOperands);
    fails(Code::new().float(0.0).op(NOT, 4), Fault::BadOperands);
}

#[test]
fn strings_join_and_end_at_a_zero() {
    leaves(on_strings(ADD, "ab", "cd"), &[string("abcd")]);
    leaves(on_strings(ADD, "", "cd"), &[string("cd")]);
    leaves(on_strings(ADD, "ab", ""), &[string("ab")]);
    // Built as a C string (K1 0x005e5680).
    leaves(Code::new().string(b"ab\0cd"), &[string("ab")]);
}

#[test]
fn operators_without_a_result_only_take_their_operands() {
    for op in [SUBTRACT, MULTIPLY, DIVIDE] {
        leaves(on_strings(op, "a", "b"), &[]);
    }
    for op in [MULTIPLY, DIVIDE] {
        leaves(Code::new().vector(1.0, 2.0, 3.0).vector(1.0, 2.0, 3.0).op(op, VECTORS), &[]);
    }
    for op in [ADD, SUBTRACT] {
        leaves(Code::new().vector(1.0, 2.0, 3.0).float(2.0).op(op, VECTOR_FLOAT), &[]);
    }
}

#[test]
fn vectors_calculate_by_component() {
    let two = Code::new().vector(1.0, 2.0, 3.0).vector(10.0, 20.0, 30.0);
    leaves(two.clone().op(ADD, VECTORS), &vector(11.0, 22.0, 33.0));
    leaves(two.op(SUBTRACT, VECTORS), &vector(-9.0, -18.0, -27.0));
    // K1 0x00423bf0.
    leaves(Code::new().vector(1.0, 2.0, 3.0).float(2.0).op(MULTIPLY, VECTOR_FLOAT), &vector(2.0, 4.0, 6.0));
    leaves(Code::new().float(2.0).vector(1.0, 2.0, 3.0).op(MULTIPLY, FLOAT_VECTOR), &vector(2.0, 4.0, 6.0));
    fails(Code::new().vector(1.0, 2.0, 3.0).float(0.0).op(DIVIDE, VECTOR_FLOAT), Fault::DivisionByZero);
}

#[test]
fn k1_does_not_round_the_inverse_for_z() {
    // K1 0x00437a90 keeps it in a register, K2 0x0044b210 doesn't: 7 / 3 through the rounded inverse is 2.333_333_5.
    let divided = Code::new().vector(7.0, 7.0, 7.0).float(3.0).op(DIVIDE, VECTOR_FLOAT).end();
    for (game, z) in [(Game::K1, 2.333_333_3), (Game::K2, 2.333_333_5)] {
        let stack = stack_in(game, &mut Nobody, &divided);
        assert_eq!(stack.as_deref(), Ok(&vector(2.333_333_5, 2.333_333_5, z)[..]));
    }
}

#[test]
fn numbers_are_equal_by_their_bits() {
    leaves(on_ints(EQUAL, 5, 5), &[int(1)]);
    leaves(on_ints(UNEQUAL, 5, 5), &[int(0)]);
    leaves(on_floats(EQUAL, 1.5, 1.5), &[int(1)]);
    leaves(on_floats(EQUAL, -0.0, 0.0), &[int(0)]);
    leaves(on_floats(EQUAL, f32::NAN, f32::NAN), &[int(1)]);
    leaves(Code::new().object(7).object(7).op(EQUAL, OBJECTS), &[int(1)]);
    // The left cell's type isn't looked at.
    leaves(Code::new().int(0x3f80_0000).float(1.0).op(EQUAL, FLOATS), &[int(1)]);
    fails(Code::new().int(1).int(1).op(EQUAL, INT_FLOAT), Fault::BadOperands);
    fails(Code::new().int(1).op(EQUAL, INTS), Fault::Stack);
}

#[test]
fn strings_are_equal_in_upper_and_lower_case() {
    // K1 0x005e6450.
    leaves(on_strings(EQUAL, "AbC", "aBc"), &[int(1)]);
    leaves(on_strings(EQUAL, "abc", "abcd"), &[int(0)]);
    leaves(on_strings(EQUAL, "", ""), &[int(1)]);
    leaves(on_strings(UNEQUAL, "a", "b"), &[int(1)]);
    let accents = Code::new().string(b"\xc9").string(b"\xe9").op(EQUAL, STRINGS);
    leaves(accents, &[int(0)]);
}

#[test]
fn structures_are_equal_when_all_their_cells_are() {
    let structures = |last| Code::new().int(1).float(2.0).int(1).float(last);
    leaves(structures(2.0).compare(EQUAL, 8), &[int(1)]);
    leaves(structures(3.0).compare(EQUAL, 8), &[int(0)]);
    leaves(structures(3.0).compare(UNEQUAL, 8), &[int(1)]);
}

#[test]
fn engine_values_have_their_own_rules_for_equality() {
    // K1 0x0052c510.
    let first = Effect::new(1, 5);
    let changed = Effect { subtype: 8, ..first.clone() };
    assert!(same(&first.clone().into(), &changed.into()), "a copy keeps its number");
    assert!(!same(&first.clone().into(), &Effect::new(2, 5).into()), "a second effect is another one");

    let event = Event { kind: 1, ints: vec![7], ..Event::default() };
    assert!(same(&event.clone().into(), &Event { kind: 2, ..event.clone() }.into()), "the kind isn't compared");
    assert!(!same(&event.clone().into(), &Event { ints: vec![7, 0], ..event }.into()));

    let place = Location { position: Vec3::X, orientation: Vec3::Y };
    assert!(same(&place.into(), &place.into()));
    assert!(!same(&place.into(), &Location { orientation: Vec3::X, ..place }.into()));

    let talent = Talent { kind: 1, id: 4, ..Talent::default() };
    assert!(same(&talent.into(), &talent.into()));
    assert!(!same(&talent.into(), &Talent { caster_level: 3, ..talent }.into()));

    let unset = Code::new().op(RESERVE, 0x10).op(RESERVE, 0x10).op(EQUAL, EFFECTS);
    leaves(unset, &[int(1)]);
}

#[test]
fn numbers_have_an_order_and_strings_do_not() {
    let orders = [(AT_LEAST, [0, 1, 1]), (MORE, [0, 0, 1]), (LESS, [1, 0, 0]), (AT_MOST, [1, 1, 0])];
    for (op, results) in orders {
        for (a, result) in [2, 3, 4].into_iter().zip(results) {
            leaves(on_ints(op, a, 3), &[int(result)]);
            leaves(on_floats(op, a as f32, 3.0), &[int(result)]);
        }
        leaves(on_floats(op, f32::NAN, 3.0), &[int(0)]);
        fails(on_strings(op, "a", "b"), Fault::BadOperands);
    }
}

#[test]
fn logic_and_bits() {
    leaves(on_ints(BOTH, 2, 4), &[int(1)]);
    leaves(on_ints(BOTH, 2, 0), &[int(0)]);
    leaves(on_ints(EITHER, 0, 4), &[int(1)]);
    leaves(on_ints(BIT_OR, 5, 2), &[int(7)]);
    leaves(on_ints(BIT_XOR, 5, 1), &[int(4)]);
    leaves(on_ints(BIT_AND, 6, 3), &[int(2)]);
    leaves(Code::new().int(5).op(COMPLEMENT, 3), &[int(-6)]);
    leaves(Code::new().int(0).op(NOT, 3).int(7).op(NOT, 3), &[int(1), int(0)]);
}

#[test]
fn shifts_keep_the_sign() {
    leaves(on_ints(SHIFT_LEFT, 3, 33), &[int(6)]);
    leaves(on_ints(SHIFT_LEFT, 1, 31), &[int(i32::MIN)]);
    leaves(on_ints(SHIFT_RIGHT, 5, 1), &[int(2)]);
    leaves(on_ints(SHIFT_RIGHT, -5, 1), &[int(-2)]);
    leaves(on_ints(SHIFT_RIGHT, i32::MIN, 4), &[int(1 << 27)]);
    leaves(on_ints(SHIFT_RIGHT_UNSIGNED, -5, 1), &[int(-3)]);
}

#[test]
fn variables_start_unset() {
    let all = [3, 4, 5, 6, 0x10, 0x11, 0x12, 0x13].into_iter().fold(Code::new(), |code, kind| code.op(RESERVE, kind));
    let unset = [
        int(0),
        float(0.0),
        string(""),
        Value::Object(ObjectId::INVALID),
        Effect::default().into(),
        Event::default().into(),
        Location::default().into(),
        Talent::default().into(),
    ];
    leaves(all, &unset);
    fails(Code::new().op(RESERVE, 7), Fault::BadOperands);
}

#[test]
fn cells_are_dropped_and_copied() {
    let three = || Code::new().int(1).int(2).int(3);
    // K1 0x005d21f0.
    leaves(three().with(DROP, 0, -8), &[int(1)]);
    leaves(three().with(DROP, 0, 8), &[int(1), int(2), int(3)]);
    fails(three().with(DROP, 0, -16), Fault::Stack);

    leaves(Code::new().int(1).int(2).copy(COPY_TOP, -8, 8), &[int(1), int(2), int(1), int(2)]);
    // A copy may reach the cells it has just made (K1 0x005d1c40).
    leaves(Code::new().int(1).int(2).copy(COPY_TOP, -4, 8), &[int(1), int(2), int(2), int(2)]);
    fails(Code::new().int(1).copy(COPY_TOP, -8, 4), Fault::Stack);
    leaves(three().copy(COPY_DOWN, -12, 4), &[int(3), int(2), int(3)]);
    fails(three().copy(COPY_DOWN, -16, 4), Fault::Stack);
    fails(three().copy(COPY_DOWN, 0, 4), Fault::Stack);
}

#[test]
fn global_variables_lie_under_the_base() {
    let global = |value| Code::new().int(value).op(SAVE_BASE, 0);
    leaves(global(1).int(5).copy(COPY_TOP_BASE, -4, 4), &[int(1), int(0), int(5), int(1)]);
    leaves(global(1).int(5).copy(COPY_DOWN_BASE, -4, 4), &[int(5), int(0), int(5)]);
    leaves(global(1).op(RESTORE_BASE, 0), &[int(1)]);
    leaves(global(5).with(INCREASE_BASE, 3, -4), &[int(6), int(0)]);
    leaves(global(5).with(DECREASE_BASE, 3, -4), &[int(4), int(0)]);
    fails(Code::new().op(RESTORE_BASE, 0), Fault::Stack);
}

#[test]
fn a_field_is_cut_out_of_a_structure() {
    let three = || Code::new().int(1).int(2).int(3);
    leaves(three().destruct(12, 4, 4), &[int(2)]);
    leaves(three().destruct(12, 0, 4), &[int(1)]);
    leaves(three().destruct(12, 8, 4), &[int(3)]);
    leaves(three().destruct(8, 4, 4), &[int(1), int(3)]);
    fails(Code::new().int(1).destruct(8, 0, 4), Fault::Stack);
    leaves(three().destruct(0x8000, 4, 4), &[int(1), int(3)]);
    fails(three().destruct(12, 0x8000, 4), Fault::Stack);
}

#[test]
fn counting_changes_whole_numbers_only() {
    // K1 0x005d16c0.
    leaves(Code::new().int(5).with(INCREASE, 3, -4), &[int(6)]);
    leaves(Code::new().int(5).with(DECREASE, 3, -4), &[int(4)]);
    leaves(Code::new().int(i32::MAX).with(INCREASE, 3, -4), &[int(i32::MIN)]);
    leaves(Code::new().float(5.0).with(INCREASE, 3, -4), &[float(5.0)]);
    leaves(Code::new().int(5).with(INCREASE, 4, -4), &[int(5)]);
}

#[test]
fn jumps_and_calls() {
    leaves(Code::new().with(JUMP, 0, 12).int(9).int(1), &[int(1)]);
    let branch = |value, op| Code::new().int(value).with(op, 0, 14).int(9).end().int(1);
    leaves(branch(0, JUMP_ZERO), &[int(1)]);
    leaves(branch(3, JUMP_ZERO), &[int(9)]);
    leaves(branch(3, JUMP_NOT_ZERO), &[int(1)]);
    leaves(branch(0, JUMP_NOT_ZERO), &[int(9)]);
    fails(Code::new().float(1.0).with(JUMP_ZERO, 0, 6), Fault::Stack);
    leaves(Code::new().with(CALL, 0, 8).end().int(4), &[int(4)]);
    leaves(Code::new().int(1).end().int(2), &[int(1)]);
}

#[test]
fn code_that_ends_or_makes_no_sense_ends_the_script() {
    let raw = |code: Code| stack_after(&mut Nobody, &code);
    assert_eq!(raw(Code::new().int(1)), Err(Fault::EndOfCode));
    assert_eq!(raw(Code::new()), Err(Fault::EndOfCode));
    assert_eq!(raw(Code::new().with(JUMP, 0, 7)), Err(Fault::EndOfCode));
    assert_eq!(raw(Code::new().with(JUMP, 0, -1)), Err(Fault::EndOfCode));
    assert_eq!(raw(Code::new().raw(&[0x04, 0x03, 0, 0])), Err(Fault::EndOfCode), "cut off");
    // The table of instructions ends before 0x2D, which the notes on the format call a no-operation (K1 0x005d2c45).
    fails(Code::new().op(0x2D, 0), Fault::UnknownInstruction);
    fails(Code::new().op(0x00, 0), Fault::UnknownInstruction);
    leaves(Code::new().int(1).end().op(0x2D, 0), &[int(1)]);
}

#[test]
fn calls_end_at_the_limit_that_all_scripts_share() {
    // K1 0x005d17f0. The script itself takes one of the 128 places (K1 0x005d4270).
    fails(Code::new().with(CALL, 0, 0), Fault::CallLimit);
    let mut machine = Machine::new(Game::K1);
    let once = Code::new().with(CALL, 0, 8).end().end().program();
    machine.returns = vec![0; 125];
    assert_eq!(machine.run(&mut Nobody, &once, ObjectId::INVALID).result, Ok(None));
    machine.returns.push(0);
    let error = machine.run(&mut Nobody, &once, ObjectId::INVALID).result.expect_err("no place is left");
    assert_eq!(error.fault, Fault::CallLimit);
    assert_eq!(machine.returns.len(), 126, "a script gives its places back");
}

#[test]
fn a_script_runs_131071_instructions_at_most() {
    let forever = Code::new().int(1).with(JUMP, 0, 0).program();
    let outcome = Machine::new(Game::K1).run(&mut Nobody, &forever, ObjectId::INVALID);
    let error = ScriptError { script: forever.name(), position: 6, action: None, fault: Fault::InstructionLimit };
    assert_eq!(outcome.result, Err(error));
    assert_eq!(outcome.steps, 131_071);
}

#[test]
fn one_whole_number_is_the_value_of_a_script() {
    // K1 0x005d45d0.
    let returned =
        |code: Code| Machine::new(Game::K1).run(&mut Nobody, &code.end().program(), ObjectId::INVALID).returned();
    assert_eq!(returned(Code::new().int(4)), Some(4));
    assert_eq!(returned(Code::new()), None);
    assert_eq!(returned(Code::new().int(1).int(2)), None);
    assert_eq!(returned(Code::new().float(1.0)), None);
    assert_eq!(returned(Code::new().int(4).int(0).int(0).op(DIVIDE, INTS)), None);
}

#[test]
fn object_0_runs_the_script_and_other_numbers_are_no_object() {
    let objects = Code::new().object(0).object(1).object(0x1234);
    let nothing = Value::Object(ObjectId::INVALID);
    leaves(objects, &[Value::Object(ObjectId::new(0x1234)), nothing.clone(), nothing]);
}

#[test]
fn arguments_are_checked_before_the_action_runs() {
    // Random, AddPartyMember, and an action that K1 doesn't have.
    fails(Code::new().string(b"x").action(0, 1), Fault::Arguments);
    fails(Code::new().object(1).action(574, 1), Fault::Arguments);
    fails(Code::new().action(772, 0), Fault::UnknownAction(772));
    leaves(Code::new().int(7).action(0, 1), &[int(0)]);
    // GetPosition answers with three cells.
    leaves(Code::new().object(0).action(27, 1), &vector(0.0, 0.0, 0.0));
}

/// Notes the arguments it gets.
#[derive(Default)]
struct Listener(Vec<Argument>);

impl Host for Listener {
    fn action(&mut self, _: &mut Machine, _: Action, args: &Args) -> Result<Answer, Fault> {
        self.0.clone_from(&args.list);
        Ok(Answer::Unset)
    }
}

#[track_caller]
fn hears(code: Code, arguments: &[Value], stack: &[Value]) {
    let mut listener = Listener::default();
    assert_eq!(stack_after(&mut listener, &code.end()).as_deref(), Ok(stack));
    let arguments: Vec<_> = arguments.iter().cloned().map(Argument::Value).collect();
    assert_eq!(listener.0, arguments);
}

#[test]
fn an_action_takes_what_its_handler_takes() {
    let nobody = Value::Object(ObjectId::INVALID);
    let myself = Value::Object(ObjectId::new(0x1234));
    // Scripts of K1 call these three with fewer arguments than nwscript.nss declares: BeginConversation, EndGame and
    // DestroyObject.
    hears(Code::new().action(255, 0), &[string(""), nobody.clone()], &[int(0)]);
    hears(Code::new().action(564, 0), &[int(1)], &[]);
    hears(Code::new().float(2.0).object(0).action(241, 2), &[myself.clone(), float(2.0), int(0), float(0.0)], &[]);
    // And these with more: StartCreditSequence takes the string, ActionBarkString doesn't.
    hears(Code::new().string(b"end").int(0).action(518, 2), &[int(0), string("end")], &[]);
    hears(Code::new().object(0).int(5).action(700, 2), &[int(5)], std::slice::from_ref(&myself));
    // SWMG_AdjustFollowerHitPoints leaves its third argument behind as the result.
    hears(Code::new().int(8).int(-3).object(0).action(590, 3), &[myself, int(-3)], &[int(8)]);
    // SWMG_SetPlayerInvincibility wants an object that no script passes.
    fails(Code::new().float(1.0).action(648, 1), Fault::Arguments);
}

#[test]
fn a_store_without_an_action_changes_nothing() {
    leaves(Code::new().int(1).op(STORE_ALL, 0x10), &[int(1)]);
}

/// Keeps the pieces of scripts it gets.
#[derive(Default)]
struct Later(Vec<Continuation>);

impl Host for Later {
    fn action(&mut self, _: &mut Machine, _: Action, args: &Args) -> Result<Answer, Fault> {
        self.0.push(args.command(1)?.clone());
        Ok(Answer::Nothing)
    }
}

/// One global and one local variable, then `DelayCommand(1.0, ...)` with a piece that reads the global one.
fn delaying(base: i32, top: i32) -> Code {
    Code::new()
        .int(7)
        .op(SAVE_BASE, 0)
        .int(8)
        .store(16, base, top) // Starts at byte 14, so the piece starts at 30.
        .with(JUMP, 0, 16)
        .copy(COPY_TOP_BASE, -4, 4)
        .end()
        .float(1.0)
        .action(7, 2)
        .end()
}

#[test]
fn a_piece_keeps_its_part_of_the_stack_and_runs_later() {
    // K1 0x005d4380 and 0x005d28f0.
    let mut later = Later::default();
    let code = delaying(4, 4);
    assert_eq!(stack_after(&mut later, &code), Ok(vec![int(7), int(0), int(8)]), "the script goes on after it");
    let piece = later.0.pop().expect("one was passed");
    assert_eq!(piece, Continuation { program: code.program(), position: 30, stack: vec![int(7), int(8)], base: 1 });

    let mut machine = Machine::new(Game::K1);
    let end = piece.program.op_at(piece.position) + 1;
    machine.stack = piece.stack.clone();
    machine.base = 1;
    machine.returns.push(END);
    assert_eq!(machine.execute(&mut Nobody, &piece.program, end - 1), Ok(()));
    assert_eq!(machine.stack, [int(7), int(8), int(7)], "it finds the global variable");

    let outcome = Machine::new(Game::K1).resume(&mut Nobody, piece, ObjectId::INVALID);
    assert_eq!(outcome, Outcome { steps: 2, result: Ok(None) });
}

#[test]
fn a_piece_with_sizes_of_0_keeps_the_whole_stack() {
    let mut later = Later::default();
    assert!(stack_after(&mut later, &delaying(0, 0)).is_ok());
    let piece = later.0.pop().expect("one was passed");
    assert_eq!((piece.stack, piece.base), (vec![int(7), int(0), int(8)], 1));
}

/// Runs `inner` when a script calls `ExecuteScript`.
struct Nesting {
    inner: Arc<Program>,
    outcomes: Vec<Outcome>,
}

impl Host for Nesting {
    fn action(&mut self, machine: &mut Machine, _: Action, args: &Args) -> Result<Answer, Fault> {
        let inner = Arc::clone(&self.inner);
        let outcome = machine.run(self, &inner, args.object(1)?);
        self.outcomes.push(outcome);
        Ok(Answer::Nothing)
    }
}

fn execute_script() -> Code {
    Code::new().int(-1).object(0).string(b"inner").action(8, 3)
}

#[test]
fn a_script_inside_another_shares_its_count_and_not_its_fault() {
    // K1 0x005d45d0.
    let inner = Code::new().int(1).with(JUMP, 0, 0).program();
    let mut host = Nesting { inner, outcomes: Vec::new() };
    let outer = Code::new().int(5).op(SAVE_BASE, 0).raw(&execute_script().0).copy(COPY_TOP_BASE, -4, 4).end();
    let mut machine = Machine::new(Game::K1);
    let outcome = machine.run(&mut host, &outer.program(), ObjectId::new(9));
    let inner = host.outcomes.pop().expect("one ran");
    assert_eq!(inner.result.map_err(|error| error.fault), Err(Fault::InstructionLimit));
    assert_eq!(inner.steps, 131_071 - 6, "the outer script had run six");
    let error = outcome.result.expect_err("nothing is left for the outer script");
    assert_eq!((error.fault, error.position), (Fault::InstructionLimit, 34));

    let mut host = Nesting { inner: Code::new().op(ADD, INTS).program(), outcomes: Vec::new() };
    let outer = Code::new().raw(&execute_script().0).int(3).end();
    assert_eq!(machine.run(&mut host, &outer.program(), ObjectId::new(9)).returned(), Some(3), "it goes on");
    assert!(host.outcomes[0].result.is_err());
}

#[test]
fn a_failed_script_gives_the_outer_one_its_variables_back() {
    let inner = Code::new().int(1).op(SAVE_BASE, 0).op(ADD, FLOATS).program();
    let outer = Code::new().int(5).op(SAVE_BASE, 0).raw(&execute_script().0).copy(COPY_TOP_BASE, -4, 4);
    let mut host = Nesting { inner, outcomes: Vec::new() };
    assert_eq!(stack_after(&mut host, &outer.end()), Ok(vec![int(5), int(0), int(5)]));
}

#[test]
fn eight_scripts_run_inside_each_other() {
    // K1 0x005d2260.
    let inner = execute_script().end().program();
    let mut host = Nesting { inner: Arc::clone(&inner), outcomes: Vec::new() };
    let outcome = Machine::new(Game::K1).run(&mut host, &inner, ObjectId::INVALID);
    assert_eq!(outcome.result, Ok(None));
    assert_eq!(host.outcomes.len(), 8);
    let refused = host.outcomes[0].result.clone().map_err(|error| error.fault);
    assert_eq!(refused, Err(Fault::ScriptLimit), "the ninth");
    assert!(host.outcomes[1..].iter().all(|outcome| outcome.result.is_ok()));
}

/// Notes who runs, and refuses.
#[derive(Default)]
struct Witness(Vec<(ObjectId, Option<ResRef>, Option<u32>)>);

impl Host for Witness {
    fn action(&mut self, machine: &mut Machine, _: Action, _: &Args) -> Result<Answer, Fault> {
        self.0.push((machine.object(), machine.script(), machine.position()));
        Err(Fault::Refused("not today".into()))
    }
}

#[test]
fn the_game_learns_who_calls_and_can_refuse() {
    let mut witness = Witness::default();
    let code = Code::new().int(1).action(0, 1).end().program();
    let outcome = Machine::new(Game::K1).run(&mut witness, &code, ObjectId::new(77));
    assert_eq!(witness.0, [(ObjectId::new(77), ResRef::new("test"), Some(6))]);
    let error = outcome.result.expect_err("the action refused");
    assert_eq!(error.to_string(), "script test, byte 6: Random: not today");
}

/// Answers every action with a string.
struct Confused;

impl Host for Confused {
    fn action(&mut self, _: &mut Machine, _: Action, _: &Args) -> Result<Answer, Fault> {
        Ok(Text::from("what?").into())
    }
}

#[test]
fn an_answer_of_the_wrong_type_never_reaches_the_script() {
    let code = Code::new().int(1).action(0, 1).end();
    assert_eq!(stack_after(&mut Confused, &code), Err(Fault::WrongAnswer));
}

#[test]
fn a_script_cannot_use_up_the_memory() {
    // Doubles a string for ever, copies the largest block for ever, and keeps it for later for ever.
    let double = Code::new().string(b"ab").copy(COPY_TOP, -4, 4).op(ADD, STRINGS).with(JUMP, 0, -10);
    fails(double, Fault::MemoryLimit);
    let copy = Code::new().int(1).copy(COPY_TOP, -4, 0x7FFC).with(JUMP, 0, -8);
    fails(copy, Fault::MemoryLimit);
    let many = (0..6).fold(Code::new().int(1), |code, _| code.copy(COPY_TOP, -4, 0x7FFC));
    let keep = many.store(16, 0, 0).with(JUMP, 0, 6).float(1.0).action(7, 2).with(JUMP, 0, -27);
    fails(keep, Fault::MemoryLimit);
}

/// Numbers that look random and are the same in every run.
fn scramble(state: &mut u32) -> usize {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    *state as usize
}

/// A program that uses every instruction once.
fn everything() -> Code {
    let calculate = Code::new()
        .raw(&on_ints(MULTIPLY, 6, 7).0)
        .raw(&on_floats(DIVIDE, 1.0, 3.0).0)
        .raw(&on_strings(ADD, "ab", "cd").0)
        .vector(1.0, 2.0, 3.0)
        .float(2.0)
        .op(DIVIDE, VECTOR_FLOAT)
        .op(RESERVE, 0x10)
        .op(RESERVE, 0x10)
        .op(EQUAL, EFFECTS)
        .raw(&on_ints(SHIFT_RIGHT, -9, 1).0)
        .op(NOT, 3)
        .op(COMPLEMENT, 3)
        .op(NEGATE, 3);
    Code::new()
        .int(1)
        .op(SAVE_BASE, 0)
        .with(CALL, 0, 8)
        .end()
        .raw(&calculate.0)
        .copy(COPY_TOP_BASE, -4, 4)
        .with(INCREASE_BASE, 3, -4)
        .copy(COPY_DOWN_BASE, -4, 4)
        .destruct(12, 4, 4)
        .with(DECREASE, 3, -4)
        .with(JUMP_NOT_ZERO, 0, 6)
        .raw(&delaying(4, 4).0[14..51])
        .raw(&execute_script().0)
        .with(DROP, 0, -24)
        .op(RESTORE_BASE, 0)
        .end()
}

/// Answers with nothing special, starts the same script again and runs its pieces at once.
struct Repeat;

impl Host for Repeat {
    fn action(&mut self, machine: &mut Machine, action: Action, args: &Args) -> Result<Answer, Fault> {
        let program = Arc::clone(&machine.scripts.last().expect("a script calls").program);
        match action {
            Action::ExecuteScript => _ = machine.run(self, &program, args.object(1)?),
            Action::DelayCommand => _ = machine.resume(self, args.command(1)?.clone(), ObjectId::INVALID),
            _ => {}
        }
        Ok(Answer::Unset)
    }
}

#[test]
fn damaged_code_always_ends() {
    let whole = everything();
    let mut machine = Machine::new(Game::K1);
    let mut ends = |code: &Code| {
        let program = code.program();
        let outcome = machine.run(&mut Repeat, &program, ObjectId::INVALID);
        assert!(outcome.steps <= INSTRUCTION_LIMIT);
        assert!(machine.stack.is_empty() && machine.returns.is_empty() && machine.scripts.is_empty());
        outcome.result
    };
    assert_eq!(ends(&whole), Ok(Some(1)));
    for length in 0..whole.0.len() {
        ends(&Code(whole.0[..length].to_vec())).expect_err("the end is missing");
    }
    let mut state = 1;
    for _ in 0..4_000 {
        let mut code = whole.clone();
        for _ in 0..=scramble(&mut state) % 4 {
            let place = scramble(&mut state) % code.0.len();
            code.0[place] = scramble(&mut state) as u8;
        }
        let _ = ends(&code);
    }
}

#[test]
fn a_file_that_is_no_script_is_refused() {
    let name = ResRef::new("test").expect("short");
    let file = [b"NCS V1.0B\0\0\0\x0f".as_slice(), &[RETURN, 0]].concat();
    assert!(Program::read(name, &file).is_ok());
    for length in 0..13 {
        assert!(Program::read(name, &file[..length]).is_err(), "{length} bytes");
    }
    // The version and the byte behind it are checked, the size isn't (K1 0x005d2260).
    for (place, accepted) in [(0, false), (5, false), (8, false), (12, true)] {
        let mut file = file.clone();
        file[place] ^= 0x55;
        assert_eq!(Program::read(name, &file).is_ok(), accepted, "byte {place}");
    }
}
