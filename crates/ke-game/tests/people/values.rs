//! Actions that only compute, called from scripts.

use crate::common;
use crate::common::{Code, Play};
use ke_formats::Game;
use ke_game::object::Hook;
use ke_script::{Action, Text};

/// What a script printed that runs on a creature.
fn printed(game: Game, code: Code) -> Vec<String> {
    let mut play = Play::new(game);
    let creature = play.creature("creature", 0.0);
    play.printed(creature, code)
}

/// Prints the results of several pieces of code. Their arguments stand in the order of the stack: the last one first.
fn check(cases: &[(Code, &str)]) {
    for (number, (code, expected)) in cases.iter().enumerate() {
        assert_eq!(printed(Game::K1, code.clone()), [*expected], "case {number}");
    }
}

#[test]
fn strings_are_cut_and_joined_like_the_original_does_it() {
    let text = |code: Code, action: Action| code.string("Trask").call(action).call(Action::PrintString);
    let new = Code::new;
    check(&[
        (text(new().int(2), Action::GetStringLeft), "Tr"),
        (text(new().int(99), Action::GetStringLeft), "Trask"),
        (text(new().int(-1), Action::GetStringLeft), ""),
        (text(new().int(2), Action::GetStringRight), "sk"),
        (text(new().int(99), Action::GetStringRight), "Trask"),
        (text(new().int(3).int(1), Action::GetSubString), "ras"),
        (text(new().int(-1).int(1), Action::GetSubString), "rask"),
        (text(new().int(1).int(5), Action::GetSubString), ""),
        (text(new().int(0).string("a "), Action::InsertString), "a Trask"),
        (text(new().int(5).string("!"), Action::InsertString), "Trask"),
        (text(new(), Action::GetStringUpperCase), "TRASK"),
        (text(new(), Action::GetStringLowerCase), "trask"),
    ]);
}

#[test]
fn strings_give_numbers_and_numbers_strings() {
    let number = |code: Code, action: Action| code.call(action).call(Action::PrintInteger);
    let short = |code: Code, action: Action| {
        Code::new().int(3).int(0).with_call(code.call(action)).call(Action::FloatToString).call(Action::PrintString)
    };
    let new = Code::new;
    check(&[
        (number(new().string("Trask"), Action::GetStringLength), "5"),
        (number(new().string("as").string("Trask"), Action::FindSubString), "2"),
        (number(new().string("").string("Trask"), Action::FindSubString), "-1"),
        (number(new().string("sk ").string("Trask"), Action::FindSubString), "-1"),
        (number(new().string(" -12 credits"), Action::StringToInt), "-12"),
        (number(new().string("credits"), Action::StringToInt), "0"),
        (short(new().string("1.5e1x"), Action::StringToFloat), "15.000\\n"),
        (new().int(-1).call(Action::IntToHexString).call(Action::PrintString), "0xffffffff"),
        (new().int(2).int(8).float(-1.255).call(Action::FloatToString).call(Action::PrintString), "   -1.25\\n"),
        (number(new().float(-1.9), Action::FloatToInt), "-1"),
        (number(new().int(-5), Action::abs), "5"),
        (short(new().float(-4.0), Action::sqrt), "0.000\\n"),
        (short(new().float(2.0), Action::acos), "0.000\\n"),
        (short(new().float(0.5), Action::asin), "30.000\\n"),
        (short(new().float(180.0), Action::cos), "-1.000\\n"),
        (short(new().float(-1.0).float(0.0), Action::pow), "0.000\\n"),
        (short(new().int(2), Action::RoundsToSeconds), "6.000\\n"),
    ]);
}

#[test]
fn directions_have_the_errors_of_the_original() {
    let short =
        |code: Code| Code::new().int(3).int(0).with_call(code).call(Action::FloatToString).call(Action::PrintString);
    let vector = |x: f32, y: f32| Code::new().float(0.0).float(y).float(x).call(Action::Vector);
    let place = Code::new().float(270.0).with_call(vector(3.0, 4.0)).call(Action::Location);
    let origin = Code::new().float(0.0).with_call(vector(0.0, 0.0)).call(Action::Location);
    check(&[
        // An angle in radians, or 360 degrees less one in radians.
        (short(vector(0.0, 2.0).call(Action::VectorToAngle)), "1.571\\n"),
        (short(vector(0.0, -2.0).call(Action::VectorToAngle)), "358.429\\n"),
        (short(place.clone().call(Action::GetFacingFromLocation)), "-90.000\\n"),
        (short(place.with_call(origin).call(Action::GetDistanceBetweenLocations)), "5.000\\n"),
    ]);
}

#[test]
fn k2_has_more_variables_on_an_object() {
    // SetLocalNumber(OBJECT_SELF, 31, 7), then the same place is read. Then a switch.
    let code = Code::new().int(7).int(31).object(0).call(Action::SetLocalNumber).int(31).object(0);
    let code = code.call(Action::GetLocalNumber).call(Action::PrintInteger);
    let code = code.int(1).int(129).object(0).call(Action::SetLocalBoolean).int(129).object(0);
    let code = code.call(Action::GetLocalBoolean).call(Action::PrintInteger);
    assert_eq!(printed(Game::K1, code.clone()), ["0", "0"]);
    assert_eq!(printed(Game::K2, code), ["7", "2"]);
}

#[test]
fn scripts_of_k2_read_what_a_dialogue_gave_them() {
    let mut play = Play::new(Game::K2);
    let creature = play.creature("creature", 0.0);
    play.world.script_parameters.numbers = [10, 20, 30, 40, 50];
    play.world.script_parameters.text = Text::from("kreia");
    let read = |code: Code, number: i32| code.int(number).call(Action::GetScriptParameter).call(Action::PrintInteger);
    let code = [0, 1, 5, 6].into_iter().fold(Code::new(), read);
    let code = code.call(Action::GetScriptStringParameter).call(Action::PrintString);
    assert_eq!(play.printed(creature, code), ["0", "10", "50", "0", "kreia"]);
}

#[test]
fn global_numbers_of_k2_stop_at_the_ends_of_a_byte() {
    let mut play = Play::new(Game::K2);
    let creature = play.creature("creature", 0.0);
    play.world.globals.declare("influence", ke_game::Global::Number(100));
    let change = |action: Action, amount: i32| {
        let code = Code::new().int(amount).string("influence").call(action).string("influence");
        code.call(Action::GetGlobalNumber).call(Action::PrintInteger)
    };
    assert_eq!(play.printed(creature, change(Action::IncrementGlobalNumber, 20)), ["120"]);
    assert_eq!(play.printed(creature, change(Action::IncrementGlobalNumber, 20)), ["127"]);
    assert_eq!(play.printed(creature, change(Action::DecrementGlobalNumber, 300)), ["-128"]);
}

/// K1 leaves the first heartbeat out for ordinary creatures, K2 doesn't.
#[test]
fn creatures_of_k2_think_as_soon_as_they_live() {
    let first_runs = |game: Game| {
        let mut play = Play::new(game);
        play.script("spawn", common::nothing());
        play.script("beat", common::nothing());
        let creature = play.creature("creature", 0.0);
        play.hook(creature, Hook::Spawn, "spawn");
        play.hook(creature, Hook::Heartbeat, "beat");
        let (_, runs) = play.until_something_runs();
        runs.into_iter().map(|(script, _)| script).collect::<Vec<_>>()
    };
    assert_eq!(first_runs(Game::K1), ["spawn"]);
    assert_eq!(first_runs(Game::K2), ["spawn", "beat"]);
}
