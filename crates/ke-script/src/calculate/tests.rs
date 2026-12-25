//! What the handlers in both executables answered when they were run, each alone, in an emulator.

use ke_frame::ObjectId;

use super::*;
use crate::{Argument, Value, signatures};

const GAMES: [Game; 2] = [Game::K1, Game::K2];

trait IntoArgument {
    fn into_argument(self) -> Argument;
}

impl<T: Into<Value>> IntoArgument for T {
    fn into_argument(self) -> Argument {
        Argument::Value(self.into())
    }
}

/// The answer of an action to these arguments.
macro_rules! answer {
    ($game:expr, $action:ident($($argument:expr),*)) => {
        calculate($game, Action::$action, &Args { list: vec![$($argument),*] }, &mut Random::new(1))
            .expect("the arguments fit")
            .expect("it only calculates")
    };
}

/// Compares an answer that is the same in both games, or one for each.
macro_rules! check {
    ($action:ident($($argument:expr),*) == $answer:expr) => {
        for game in GAMES {
            assert_eq!(answer!(game, $action($($argument),*)), $answer.into(), "{game:?}");
        }
    };
    ($action:ident($($argument:expr),*) == $k1:expr, $k2:expr) => {
        assert_eq!(answer!(Game::K1, $action($($argument),*)), $k1.into());
        assert_eq!(answer!(Game::K2, $action($($argument),*)), $k2.into());
    };
}

fn i(value: i32) -> Argument {
    value.into_argument()
}

fn f(value: f32) -> Argument {
    value.into_argument()
}

fn s(value: &str) -> Argument {
    Text::from(value).into_argument()
}

fn v(x: f32, y: f32, z: f32) -> Argument {
    Argument::Vector(Vec3::new(x, y, z))
}

#[test]
fn angles_are_degrees_and_each_game_rounds_its_own_way() {
    check!(cos(f(30.0)) == 0.866_025_4_f32);
    check!(sin(f(150.0)) == 0.5_f32);
    check!(tan(f(1.5)) == 0.026_185_922_f32, 0.026_185_92_f32);
    check!(cos(f(90.0)) == 6.123_234e-17_f32, 1.216_796_4e-8_f32);
    check!(cos(f(4_294_967_296.0)) == -0.241_921_9_f32, -0.734_564_07_f32);
    check!(acos(f(0.1)) == 84.260_83_f32, 84.260_82_f32);
    check!(asin(f(0.1)) == 5.739_170_6_f32, 5.739_17_f32);
    check!(atan(f(0.5)) == 26.565_052_f32, 26.565_05_f32);
}

#[test]
fn impossible_maths_gives_0() {
    check!(acos(f(1.5)) == 0.0_f32);
    check!(asin(f(f32::NAN)) == 0.0_f32);
    check!(log(f(0.0)) == 0.0_f32);
    check!(sqrt(f(-3.0)) == 0.0_f32);
    check!(pow(f(0.0), f(-1.0)) == 0.0_f32);
}

#[test]
fn powers_roots_and_sizes() {
    check!(log(f(0.5)) == -std::f32::consts::LN_2);
    check!(sqrt(f(2.0)) == std::f32::consts::SQRT_2);
    check!(pow(f(2.0), f(10.0)) == 1024.0_f32);
    check!(pow(f(-2.0), f(3.0)) == -8.0_f32);
    check!(pow(f(1e30), f(2.0)) == f32::INFINITY);
    check!(fabs(f(-2.5)) == 2.5_f32);
    check!(abs(i(-5)) == 5);
    check!(abs(i(i32::MIN)) == i32::MIN);
}

#[test]
fn vectors_round_differently_in_each_game() {
    let vector = || v(7.710_294_7, -10.331_952, 47.625_51);
    let k1 = Vec3::new(0.156_270_19, -0.209_405_24, 0.965_261_1);
    let k2 = Vec3::new(0.156_270_2, -0.209_405_26, 0.965_261_2);
    check!(VectorNormalize(vector()) == k1, k2);
    check!(VectorNormalize(v(0.0, 0.0, 0.0)) == Vec3::ZERO);
    check!(VectorNormalize(v(0.0, 1e-10, 0.0)) == Vec3::X);
    check!(VectorMagnitude(v(-27.676_104, 12.743_322, 44.770_893)) == 54.155_26_f32, 54.155_254_f32);
    check!(VectorMagnitude(v(1e20, 1e20, 0.0)) == 1.414_213_6e20_f32, f32::INFINITY);
    check!(Vector(f(1.0), f(2.0), f(3.0)) == Vec3::new(1.0, 2.0, 3.0));
    let (x, z) = (0.999_998_45, 0.0);
    check!(AngleToVector(f(0.1)) == Vec3::new(x, 0.001_745_328_4, z), Vec3::new(x, 0.001_745_328_3, z));
}

#[test]
fn the_angle_of_a_vector_mixes_radians_and_degrees() {
    check!(VectorToAngle(v(0.0, 5.0, 0.0)) == 1.570_796_4_f32);
    check!(VectorToAngle(v(0.0, -5.0, 0.0)) == 358.429_2_f32);
}

#[test]
fn locations() {
    let at = |x, y| Location { position: Vec3::new(1.0, 2.0, 3.0), orientation: Vec3::new(x, y, 0.0) };
    check!(Location(v(1.0, 2.0, 3.0), f(100.0)) == at(-0.173_648_18, 0.984_807_7), at(-0.173_648_18, 0.984_807_85));
    let facing = at(-9.05, 3.31).into_argument();
    check!(GetFacingFromLocation(facing.clone()) == 159.910_22_f32);
    check!(GetPositionFromLocation(facing.clone()) == Vec3::new(1.0, 2.0, 3.0));
    let far = Location { position: Vec3::new(4.0, 6.0, 3.5), ..Location::default() }.into_argument();
    check!(GetDistanceBetweenLocations(facing.clone(), far.clone()) == 5.024_937_6_f32);
    check!(GetDistanceBetweenLocations2D(facing.clone(), far.clone()) == 5.0_f32);
}

#[test]
fn strings_are_cut_by_bytes() {
    check!(GetStringLength(s("hello")) == 5);
    check!(GetStringLeft(s("hello"), i(2)) == Text::from("he"));
    check!(GetStringLeft(s("hello"), i(-1)) == Text::default());
    check!(GetStringRight(s("hello"), i(2)) == Text::from("lo"));
    check!(GetStringRight(s("hello"), i(9)) == Text::from("hello"));
    check!(GetSubString(s("hello"), i(3), i(9)) == Text::from("lo"));
    check!(GetSubString(s("hello"), i(2), i(-1)) == Text::from("llo"));
    check!(GetSubString(s("hello"), i(-1), i(3)) == Text::default());
    check!(GetSubString(s("hello"), i(5), i(1)) == Text::default());
    check!(FindSubString(s("hello"), s("l")) == 2);
    check!(FindSubString(s("hello"), s("L")) == -1);
    check!(FindSubString(s("hello"), s("")) == -1);
}

#[test]
fn nothing_can_be_inserted_at_the_end() {
    check!(InsertString(s("hello"), s("XY"), i(0)) == Text::from("XYhello"));
    check!(InsertString(s("hello"), s("XY"), i(4)) == Text::from("hellXYo"));
    for place in [-1, 5, 9] {
        check!(InsertString(s("hello"), s("XY"), i(place)) == Text::from("hello"));
    }
}

#[test]
fn letters_outside_of_ascii_have_one_case() {
    let text = || Text::new(b"Caf\xe9 \xc9").into_argument();
    check!(GetStringUpperCase(text()) == Text::new(b"CAF\xe9 \xc9"));
    check!(GetStringLowerCase(text()) == Text::new(b"caf\xe9 \xc9"));
}

#[test]
fn whole_numbers_are_read_like_c_does() {
    check!(StringToInt(s(" -12abc")) == -12);
    check!(StringToInt(s("0x10")) == 0);
    check!(StringToInt(s("abc")) == 0);
    check!(StringToInt(s("99999999999")) == 1_215_752_191, i32::MAX);
    check!(StringToInt(s("-99999999999")) == -1_215_752_191, i32::MIN);
    check!(StringToInt(Text::new(b"\xa07").into_argument()) == 0);
}

#[test]
fn decimal_numbers_are_read_like_c_does() {
    let numbers = [
        ("1.5e1x", 15.0),
        (" -.5", -0.5),
        ("5.e1", 50.0),
        ("1d2", 100.0),
        ("1e", 1.0),
        (".", 0.0),
        ("inf", 0.0),
        ("0.1", 0.1),
        ("1e40", f32::INFINITY),
        ("1e-46", 0.0),
    ];
    for (text, number) in numbers {
        check!(StringToFloat(s(text)) == number);
    }
}

#[test]
fn numbers_are_printed_like_c_does() {
    let printed = [
        (1.5, 18, 9, "       1.500000000\n"),
        (-1.25, 5, 1, " -1.3\n"),
        (2.5, 0, 0, "3\n"),
        (0.5, 0, 0, "1\n"),
        (99.95, 0, 1, "99.9\n"),
        (9.996, 0, 2, "10.00\n"),
        (-0.001, -3, 2, "-0.00\n"),
        (0.1, 30, 30, "       0.100000001\n"),
        (1e10, 9, 2, "10000000000.00\n"),
        (123_456.79, 3, 3, "123456.789\n"),
        (f32::INFINITY, 8, 2, "    1.#J\n"),
        (f32::NEG_INFINITY, 0, 9, "-1.#INF00000\n"),
        (f32::from_bits(0x7fc0_0000), 0, 6, "1.#QNAN0\n"),
        (f32::from_bits(0xffc0_0000), 0, 4, "-1.#IND\n"),
    ];
    for (number, width, decimals, text) in printed {
        check!(FloatToString(f(number), i(width), i(decimals)) == Text::from(text));
    }
    check!(FloatToString(f(-0.0), i(6), i(3)) == Text::from(" 0.000\n"), Text::from("-0.000\n"));
    check!(IntToString(i(i32::MIN)) == Text::from("-2147483648"));
    check!(IntToHexString(i(255)) == Text::from("0x000000ff"));
    check!(IntToHexString(i(-1)) == Text::from("0xffffffff"));
}

#[test]
fn numbers_change_their_type() {
    check!(IntToFloat(i(16_777_217)) == 16_777_216.0_f32);
    check!(FloatToInt(f(-2.7)) == -2);
    check!(FloatToInt(f(3.0e9)) == -1_294_967_296);
    check!(FloatToInt(f(1.0e30)) == 0);
    check!(FloatToInt(f(f32::NAN)) == 0);
}

#[test]
fn a_round_has_3_seconds_and_a_turn_30() {
    check!(RoundsToSeconds(i(7)) == 21.0_f32);
    check!(TurnsToSeconds(i(7)) == 210.0_f32);
    assert_eq!(hours_to_seconds(3, 5), 900.0);
    check!(FeetToMeters(f(10.0)) == 3.048_f32);
    check!(YardsToMeters(f(10.0)) == 9.144_f32);
}

#[test]
fn random_numbers_come_from_the_given_stream() {
    check!(Random(i(100)) == 41);
    check!(d6(i(2)) == 12);
    check!(d100(i(1)) == 42);
    let mut random = Random::new(1);
    let args = Args { list: vec![i(100)] };
    let mut roll = || calculate(Game::K1, Action::Random, &args, &mut random);
    assert_eq!([roll(), roll()], [Ok(Some(41.into())), Ok(Some(67.into()))]);
}

#[test]
fn talents_say_what_they_are() {
    check!(TalentFeat(i(42)) == Talent { kind: 1, id: 42, ..Talent::default() });
    check!(TalentSkill(i(3)) == Talent { kind: 2, id: 3, ..Talent::default() });
    let power = Talent { kind: 0, id: 12, item: ObjectId::new(5), ..Talent::default() };
    check!(GetTypeFromTalent(power.into_argument()) == 0);
    check!(GetIdFromTalent(power.into_argument()) == 12);
    check!(GetIsTalentValid(power.into_argument()) == true);
    check!(GetIsTalentValid(Talent::default().into_argument()) == false);
}

#[test]
fn an_action_answers_with_its_own_type_or_leaves_it_to_the_game() {
    for signature in signatures(Game::K2) {
        let list = signature.parameters.iter().map(|parameter| match parameter.kind {
            crate::Kind::Vector => v(1.0, 2.0, 3.0),
            // No action that only calculates takes one.
            crate::Kind::Command => i(0),
            kind => Argument::Value(Value::unset(kind).expect("one cell")),
        });
        let args = Args { list: list.collect() };
        let answer = calculate(Game::K2, signature.action, &args, &mut Random::new(1)).expect("they fit");
        assert_eq!(answer.is_some(), CALCULATED.contains(&signature.action), "{}", signature.action);
        let Some(answer) = answer else { continue };
        let kind = match answer {
            Answer::Value(value) => value.kind(),
            Answer::Vector(_) => crate::Kind::Vector,
            Answer::Nothing | Answer::Unset => panic!("{} answers nothing", signature.action),
        };
        assert_eq!(Some(kind), signature.result, "{}", signature.action);
    }
}
