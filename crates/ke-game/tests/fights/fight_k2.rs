//! What is new in the fights of the second game.

use crate::common::Code;
use crate::common::arena::{Fight, LEFT, RIGHT, SECOND};
use ke_formats::Game;
use ke_game::effect::Kind;
use ke_game::object::Hook;
use ke_rules::FeatId;
use ke_script::Action;

/// What a script answers with a number.
fn ask(fight: &mut Fight, code: Code) -> i32 {
    let hero = fight.hero;
    fight.play.printed(hero, code.call(Action::PrintInteger))[0].parse().expect("a number")
}

fn tell(fight: &mut Fight, code: Code) {
    let hero = fight.hero;
    fight.play.printed(hero, code);
}

#[test]
fn a_script_can_let_somebody_look_as_if_he_fought() {
    let mut fight = Fight::new(Game::K2);
    let foe = fight.foe("foe", 10.0);
    let the = fight.play.the(foe);
    let pretend = |fights: i32| Code::new().int(fights).with_call(the.clone()).call(Action::SetFakeCombatState);
    let fights = |fight: &mut Fight| {
        [0, 1].map(|is_real| {
            let code = Code::new().int(is_real).with_call(the.clone());
            ask(fight, code.call_with(Action::GetIsInCombat, 2))
        })
    };
    tell(&mut fight, pretend(1));
    for _ in 0..15 * SECOND {
        fight.play.step();
    }
    assert_eq!(fights(&mut fight), [1, 0], "it goes on until the script ends it");
    tell(&mut fight, pretend(0));
    assert_eq!(fights(&mut fight), [0, 0]);

    // A real fight takes the place of the other, and no script ends it.
    tell(&mut fight, pretend(1));
    fight.settle();
    fight.attack(foe);
    for _ in 0..3 * SECOND {
        fight.play.step();
    }
    tell(&mut fight, pretend(0));
    assert_eq!(fights(&mut fight), [1, 1]);
}

#[test]
fn a_duel_can_forbid_weapons() {
    let mut fight = Fight::new(Game::K2);
    let (hero, area) = (fight.hero, fight.play.world.area.object);
    fight.play.script("forfeit", Code::new().call(Action::GetUserDefinedEventNumber).call(Action::PrintInteger).end());
    fight.play.hook(area, Hook::UserDefined, "forfeit");
    let broken = Code::new().call(Action::GetLastForfeitViolation);
    let forbid = |fight: &mut Fight, what: i32| tell(fight, Code::new().int(what).call(Action::SetForfeitConditions));
    fight.arm(hero, "sword", RIGHT);
    assert_eq!(ask(&mut fight, broken.clone()), 0, "nothing is forbidden yet");
    forbid(&mut fight, 32);
    fight.arm(hero, "sword", LEFT);
    assert_eq!(ask(&mut fight, broken.clone()), 0, "a blade doesn't shoot");
    fight.arm(hero, "pistol", RIGHT);
    assert_eq!(ask(&mut fight, broken.clone()), 32);
    forbid(&mut fight, 4 | 32);
    let foe = fight.foe("foe", 3.0);
    fight.arm(foe, "pistol", RIGHT);
    assert_eq!(ask(&mut fight, broken.clone()), 32, "others may do what they like");
    let sword = fight.play.give(hero, "sword", 1);
    fight.play.put_on(hero, sword, RIGHT);
    assert_eq!(ask(&mut fight, broken), 4);
}

#[test]
fn a_droid_strikes_with_its_fists_and_shocks() {
    let mut fight = Fight::new(Game::K2);
    let hero = fight.hero;
    let sheet = &mut fight.play.object(hero).creature_mut().expect("a creature").sheet;
    sheet.feats.extend([221, 222, 223].map(FeatId));
    let foe = fight.foe("foe", 2.2);
    fight.settle();
    fight.attack(foe);
    let mut was_slow = false;
    for _ in 0..120 * SECOND {
        fight.play.object(foe).hit_points = 30;
        fight.play.step();
        was_slow |= fight.play.object(foe).effects.has(Kind::SpeedDecrease);
    }
    assert!(was_slow, "a chance of one in five, forty times, with a fortitude save");
}
