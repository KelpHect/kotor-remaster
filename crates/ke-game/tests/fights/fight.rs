//! Rounds, attacks and who fights whom.

use crate::common::arena::{Fight, LEFT, RIGHT, SECOND};
use crate::common::goods::{SWORD, fields};
use crate::common::{Code, nothing, ran, resref};
use ke_formats::Game;
use ke_formats::gff::Value;
use ke_frame::{ActionView, Alert, Command, FightNews, Notice, ObjectId, PlayerAction, StepInput};
use ke_game::animation::Animation;
use ke_game::combat::{self, Role};
use ke_game::effect::State;
use ke_game::object::{Hook, Kind, by_rules};
use ke_game::{step, view};
use ke_math::Vec2;
use ke_rules::{Abilities, FeatId, Skill};
use ke_script::Action;

#[test]
fn the_players_character_strikes_every_three_seconds_until_told_otherwise() {
    let mut fight = Fight::new(Game::K1);
    let foe = fight.foe("foe", 2.2);
    fight.settle();
    fight.attack(foe);
    assert_eq!(fight.state(fight.hero).targets.attacked, foe);
    assert_eq!(fight.times(9 * SECOND, "attacked", foe), [31, 211, 391], "half a second into each round");
    fight.command(Command::Disengage);
    let later = fight.times(9 * SECOND, "attacked", foe);
    assert_eq!(later, [], "nothing more was ordered");
}

/// How far the player's character gets in a second when the player steers away from an enemy.
fn walks_away(walks_in_fights: bool) -> f32 {
    let mut fight = Fight::new(Game::K1);
    let foe = fight.foe("foe", 2.2);
    fight.settle();
    fight.command(Command::SetWalkingInFights(walks_in_fights));
    fight.attack(foe);
    fight.times(SECOND, "attacked", foe);
    assert!(fight.state(fight.hero).is_alert());
    let away = StepInput { movement: Vec2::NEG_Y, ..StepInput::default() };
    let place = |fight: &Fight| fight.play.world.objects.get(fight.hero).expect("it is there").position();
    let from = place(&fight);
    for _ in 0..SECOND {
        step(&mut fight.play.world, &fight.play.content, &away, &mut fight.play.output);
    }
    from.distance(place(&fight))
}

#[test]
fn an_option_says_whether_the_player_can_walk_away_from_a_fight() {
    assert!(walks_away(true) > 1.0);
    assert_eq!(walks_away(false), 0.0);
}

#[test]
fn two_who_fight_each_other_take_turns() {
    let mut fight = Fight::new(Game::K1);
    let foe = fight.foe("foe", 2.2);
    let hero = fight.hero;
    // Whoever is attacked strikes back in every round.
    let back = Code::new().int(0).object(0).call(Action::GetLastAttacker).call(Action::ActionAttack).end();
    fight.play.script("back", back);
    fight.play.hook(foe, Hook::EndRound, "back");
    fight.play.hook(foe, Hook::Attacked, "back");
    fight.play.script("felt", nothing());
    fight.play.hook(hero, Hook::Attacked, "felt");
    fight.settle();
    fight.attack(foe);
    let duel = |fight: &Fight, id| fight.state(id).round.duel().map(|duel| (duel.partner, duel.role));
    assert_eq!(duel(&fight, hero), Some((foe, Role::First)));
    assert_eq!(duel(&fight, foe), Some((hero, Role::Second)));
    let mut blows = Vec::new();
    for step in 1..=9 * SECOND {
        let runs = fight.play.step();
        for (script, object) in runs {
            match script.as_str() {
                "back" if object == foe => blows.push(("hero", step)),
                "felt" => blows.push(("foe", step)),
                _ => {}
            }
        }
    }
    // The enemy's script also runs when its round is over, at 180 steps.
    assert_eq!(blows[..5], [("hero", 31), ("foe", 121), ("hero", 180), ("hero", 211), ("foe", 301)]);
}

#[test]
fn whoever_went_first_before_gets_his_turn_when_he_goes_second() {
    let mut fight = Fight::new(Game::K1);
    let (friend, foe) = (fight.foe("friend", 12.2), fight.foe("foe", 14.4));
    fight.play.object(friend).faction = 0;
    fight.play.world.party.join(friend);
    let duel = |fight: &Fight, id| fight.state(id).round.duel().map(|duel| (duel.partner, duel.role));
    fight.settle();
    fight.play.act(|ctx| combat::order_attack(ctx, foe, combat::Assault::on(friend)));
    fight.times(4 * SECOND, "", foe);
    assert!(!fight.state(foe).round.is_running());
    assert_eq!(duel(&fight, foe), Some((friend, Role::First)), "it remembers that after the round");
    fight.play.act(|ctx| combat::order_attack(ctx, friend, combat::Assault::on(foe)));
    fight.times(SECOND, "", foe);
    assert_eq!([duel(&fight, friend), duel(&fight, foe)], [Some((foe, Role::First)), Some((friend, Role::Second))]);
    assert!(fight.state(foe).round.is_held(), "it waits until the other one is done");
    fight.times(SECOND, "", foe);
    assert!(!fight.state(foe).round.is_held());
}

#[test]
fn friends_near_by_stand_ready_until_eight_quiet_seconds_are_over() {
    let mut fight = Fight::new(Game::K1);
    let foe = fight.foe("foe", 2.2);
    let (near, far) = (fight.foe("near", 12.0), fight.foe("far", 40.0));
    let stranger = fight.foe("stranger", 3.0);
    fight.play.object(stranger).faction = 2;
    fight.settle();
    fight.attack(foe);
    let alert = |fight: &Fight, id| fight.state(id).alert.map(|alert| alert.is_involved);
    assert_eq!([foe, near].map(|id| alert(&fight, id)), [None, None], "nobody has seen a blow yet");
    fight.times(31, "attacked", foe);
    let alerts = [fight.hero, foe, near, far, stranger].map(|id| alert(&fight, id));
    assert_eq!(alerts, [Some(false), Some(true), Some(false), None, None], "only the one attacked is involved");
    fight.command(Command::Disengage);
    let calm = (1..=900).find(|_| {
        fight.play.step();
        !fight.state(near).is_alert()
    });
    // 480 turns and the one that notices it. Two have passed already: that of the blow and that of the command.
    assert_eq!(calm, Some(479));
    assert!(!fight.state(foe).is_alert());
}

#[test]
fn the_character_turns_to_the_next_enemy_in_reach_when_one_falls() {
    let mut fight = Fight::new(Game::K1);
    let (first, second) = (fight.foe("first", 2.2), fight.foe("second", -2.2));
    let distant = fight.foe("distant", 9.0);
    fight.settle();
    fight.attack(first);
    fight.play.act(|ctx| combat::kill(ctx, first, ObjectId::INVALID));
    fight.times(4 * SECOND, "", first);
    assert_eq!(fight.state(fight.hero).targets.attacked, second);
    fight.play.act(|ctx| combat::kill(ctx, second, ObjectId::INVALID));
    fight.times(4 * SECOND, "", first);
    assert_eq!(fight.state(fight.hero).targets.attacked, ObjectId::INVALID, "nobody walks off by himself");
    assert_eq!(fight.times(3 * SECOND, "attacked", distant), []);
}

#[test]
fn a_script_can_write_down_an_attack() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 2.2), fight.hero);
    let assault = |result, damage| {
        let script = combat::Scripted { clip: 248, result, damage };
        combat::Assault { script: Some(script), ..combat::Assault::on(foe) }
    };
    let points = |fight: &Fight| fight.play.world.objects.get(foe).expect("it is there").hit_points;
    fight.settle();
    fight.play.act(|ctx| combat::order_attack(ctx, hero, assault(1, 7)));
    assert_eq!(fight.times(2 * SECOND, "attacked", foe), [32], "it begins with the next step");
    assert_eq!(points(&fight), 23);
    // The round of such an attack is over without a word: the character doesn't go on by itself.
    assert_eq!(fight.times(4 * SECOND, "attacked", foe), []);
    fight.play.act(|ctx| combat::order_attack(ctx, hero, assault(4, 7)));
    assert_eq!(fight.times(2 * SECOND, "attacked", foe), [32]);
    assert_eq!(points(&fight), 23, "a miss does nothing, whatever the script says");
}

#[test]
fn nobody_attacks_a_friend_or_somebody_who_has_given_up() {
    let mut fight = Fight::new(Game::K1);
    let (foe, friend) = (fight.foe("foe", 2.2), fight.foe("friend", -2.2));
    fight.play.object(friend).faction = 2;
    fight.settle();
    fight.attack(friend);
    assert_eq!(fight.times(3 * SECOND, "attacked", friend), []);
    fight.attack(foe);
    assert_eq!(fight.times(SECOND, "attacked", foe), [31]);
    let gives_up = Code::new().call(Action::SurrenderToEnemies).end();
    fight.play.script("gives_up", gives_up);
    fight.command(Command::RunScript { script: resref("gives_up"), object: foe });
    assert_eq!(fight.play.world.objects.get(foe).map(|foe| foe.faction), Some(5));
    let is_alert = |id| fight.state(id).is_alert();
    assert!(!is_alert(foe) && !is_alert(fight.hero));
    assert_eq!(fight.times(5 * SECOND, "attacked", foe), []);
}

#[test]
fn the_list_has_four_places_and_gives_the_last_one_back() {
    let mut fight = Fight::new(Game::K1);
    let foe = fight.foe("foe", 2.2);
    fight.settle();
    for _ in 0..7 {
        fight.attack(foe);
    }
    let hero = fight.hero;
    assert_eq!(fight.state(hero).list().len(), 4, "the first attack has begun already");
    fight.command(Command::TakeBackAction);
    assert_eq!(fight.state(hero).list().len(), 3);
    for _ in 0..3 {
        fight.command(Command::TakeBackAction);
    }
    assert_ne!(fight.play.world.objects.get(hero).expect("it is there").tasks.waiting().len(), 0);
    fight.command(Command::TakeBackAction);
    assert_eq!(fight.play.world.objects.get(hero).expect("it is there").tasks.waiting().len(), 0);
}

#[test]
fn a_power_takes_the_turn_of_both() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 2.2), fight.hero);
    fight.settle();
    fight.play.act(|ctx| {
        assert!(combat::begin_deed(ctx, hero, foe, None, 2000, false));
        assert!(!combat::begin_deed(ctx, hero, foe, None, 2000, false), "one deed is enough for a round");
    });
    let steps = |fight: &mut Fight, id| {
        (1..=900).find(|_| {
            fight.play.step();
            !fight.state(id).round.is_held()
        })
    };
    assert_eq!(steps(&mut fight, foe), Some(120), "two seconds");
    fight.play.step();
    assert!(!fight.state(hero).round.is_held() && fight.state(hero).round.is_running());
}

#[test]
fn two_blades_against_each_other_have_clips_that_fit() {
    let mut fight = Fight::new(Game::K1);
    // Such clips are made for 0.7 metres between the bodies.
    let (foe, hero) = (fight.foe("foe", 1.6), fight.hero);
    let sword = fight.arm(hero, "sword", RIGHT);
    fight.arm(foe, "sword", RIGHT);
    fight.settle();
    let mut last = 0;
    let mut answers = [0; 3];
    for _ in 0..40 {
        fight.attack(foe);
        let shown = |id| fight.play.world.objects.get(id).map(|object| object.animation.wanted());
        let (Some(Animation(attack)), Some(Animation(answer))) = (shown(hero), shown(foe)) else { panic!("both move") };
        assert!((94..=98).contains(&attack), "a duel has five attacks, but this is {attack}");
        assert_ne!(attack, last, "never the same one twice");
        let kind = (answer - attack) / 100;
        assert!((5..=7).contains(&kind) && answer == attack + kind * 100, "{answer} doesn't fit {attack}");
        answers[usize::from(kind) - 5] += 1;
        last = attack;
        fight.times(SECOND, "", foe);
        fight.command(Command::Disengage);
        fight.play.object(foe).hit_points = 30;
        fight.times(2 * SECOND, "", foe);
    }
    assert!(answers[0] > 5 && answers[1] > 5 && answers[2] == 0, "some hit, some miss, no bolt to stop: {answers:?}");
    assert_eq!(fight.state(hero).weapon, sword);
}

#[test]
fn a_second_weapon_strikes_once_more() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 2.2), fight.hero);
    fight.arm(hero, "sword", RIGHT);
    let left = fight.arm(hero, "sword", LEFT);
    fight.settle();
    fight.attack(foe);
    assert_eq!(fight.times(3 * SECOND - 1, "attacked", foe), [31, 32], "the tables only time the first blow");
    assert_eq!(fight.state(hero).weapon, left);
}

#[test]
fn bolts_take_their_time_to_the_target() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 21.0), fight.hero);
    fight.arm(hero, "pistol", RIGHT);
    fight.settle();
    let mut hits = 0;
    for _ in 0..20 {
        fight.attack(foe);
        let (mut shot, mut hurt) = (None, None);
        for step in 1..3 * SECOND {
            if fight.play.step().contains(&ran("attacked", foe)) {
                assert_eq!(shot.replace(step), None, "one of the two bolts is only for the eye");
            }
            if fight.play.object(foe).hit_points < 30 {
                hurt.get_or_insert(step);
                fight.play.object(foe).hit_points = 30;
            }
        }
        let shot = shot.expect("one of the bolts counts");
        assert!([19, 43].contains(&shot), "the bolts leave after 0.3 and 0.7 seconds, but it was step {shot}");
        if let Some(hurt) = hurt {
            assert_eq!(hurt - shot, 30, "21 metres take half a second");
            hits += 1;
        }
        fight.command(Command::Disengage);
        fight.play.step();
    }
    assert!((3..20).contains(&hits), "{hits} of 20 have hit");
}

#[test]
fn whoever_attacks_from_afar_runs_there_first() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 10.0), fight.hero);
    fight.settle();
    fight.attack(foe);
    let place = |fight: &Fight, id| fight.play.world.objects.get(id).expect("it is there").position().x;
    let action = Code::new().object(0).call(Action::GetCurrentAction).call(Action::PrintInteger);
    assert_eq!(fight.play.printed(hero, action), ["3"], "scripts hear that he attacks");
    // 7.9 metres at 5.4 metres a second, a little slower at both ends, and then half a second for the blow.
    let blows = fight.times(3 * SECOND, "attacked", foe);
    assert_eq!(blows.len(), 1);
    assert!((110..150).contains(&blows[0]), "the first blow lands after {} steps", blows[0]);
    let gap = place(&fight, foe) - place(&fight, hero);
    assert!((2.0..=2.6).contains(&gap), "near enough for the clips: {gap} metres");

    // Strangers keep the distance that their clips are made for.
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 1.0), fight.hero);
    fight.settle();
    fight.play.act(|ctx| combat::order_attack(ctx, foe, combat::Assault::on(hero)));
    fight.times(2 * SECOND, "", foe);
    let gap = place(&fight, foe) - place(&fight, hero);
    assert!((2.05..=2.2).contains(&gap), "it has stepped back to {gap} metres");
}

/// The hero has stopped, but the fight isn't over for him yet.
#[test]
fn whoever_fights_takes_a_chance_with_a_lock() {
    let mut fight = Fight::new(Game::K1);
    fight.play.texts(&[(329, "Security"), (1392, "Success"), (1408, "<CUSTOM2> <CUSTOM4>")]);
    let (hero, foe) = (fight.hero, fight.foe("foe", 2.2));
    let door = fight.play.place(Kind::Door(Box::default()), "door", 0.5);
    let sheet = &mut fight.play.object(hero).creature_mut().expect("a creature").sheet;
    sheet.skills.set(Skill::Security, 1);
    fight.settle();
    fight.attack(foe);
    fight.times(31, "attacked", foe);
    fight.command(Command::Disengage);
    let pick = Code::new().int(0).string("door").call(Action::GetObjectByTag).call(Action::ActionUnlockObject);
    fight.play.script("pick", pick.end());
    let rolls: Vec<String> = (0..4)
        .map(|_| {
            fight.play.object(door).lock_mut().expect("a lock").locked = true;
            fight.command(Command::RunScript { script: resref("pick"), object: hero });
            fight.times(100, "", door);
            fight.play.world.messages.view().pop().expect("a line").text
        })
        .collect();
    assert!(fight.state(hero).is_alert());
    assert!(rolls.iter().all(|line| line.starts_with("Success ")), "{rolls:?}");
    assert!(rolls.iter().any(|line| line != "Success 20"), "{rolls:?}");
}

#[test]
fn the_display_shows_what_the_leader_does_and_will_do() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 2.2), fight.hero);
    fight.arm(hero, "sword", RIGHT);
    fight.settle();
    let shown = |fight: &Fight| view(&fight.play.world, &fight.play.content, &fight.play.output).playing.fight;
    assert_eq!(shown(&fight), None, "the weapon is put away");
    let offers = combat::offers(&fight.play.world, &fight.play.content, foe);
    assert_eq!(
        offers.map(|slot| slot.iter().map(|offer| offer.action).collect::<Vec<_>>()),
        [vec![PlayerAction::Attack], vec![], vec![]]
    );
    fight.attack(foe);
    fight.attack(foe);
    let attack = resref("i_attack");
    let now = shown(&fight).expect("it fights");
    assert_eq!((now.queue, now.is_acting, now.news), (vec![attack; 2], true, FightNews::Engaged));
    // The round ends, the character goes on by itself, and the player may want to pause there.
    let alert = (1..=200).find(|_| {
        fight.play.step();
        fight.play.output.notices.contains(&Notice::Alert(Alert::RoundOver))
    });
    assert_eq!(alert, Some(179));
    fight.command(Command::Disengage);
    assert_eq!(shown(&fight), None);
    assert_eq!(combat::offers(&fight.play.world, &fight.play.content, hero), <[Vec<ActionView>; 3]>::default());
}

#[test]
fn a_critical_strike_stuns_and_costs_defence() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 2.2), fight.hero);
    fight.arm(hero, "sword", RIGHT);
    let sheet = &mut fight.play.object(hero).creature_mut().expect("a creature").sheet;
    sheet.feats.push(FeatId::CRITICAL_STRIKE);
    // The stronger he is, the harder it is to resist: here the target needs 13.
    sheet.abilities = Abilities::new([30, 10, 10, 10, 10, 10]);
    fight.settle();
    let defence = |fight: &Fight| {
        by_rules(&fight.play.world, &fight.play.content, hero, |hero| hero.defence().total()).expect("there are rules")
    };
    let before = defence(&fight);
    let mut stunned = 0;
    for round in 0..20 {
        fight.command(Command::Act { action: PlayerAction::Feat(FeatId::CRITICAL_STRIKE.0), target: foe });
        assert_eq!(defence(&fight), before - 5, "round {round}");
        fight.times(SECOND, "", foe);
        let state = fight.play.object(foe).creature().expect("a creature").condition.state;
        stunned += u32::from(state == Some(State::Stunned));
        fight.command(Command::Disengage);
        fight.play.object(foe).hit_points = 30;
        fight.times(7 * SECOND, "", foe);
        assert_eq!(defence(&fight), before, "the cost is for three seconds");
        assert_eq!(
            fight.play.object(foe).creature().expect("a creature").condition.state,
            None,
            "six seconds are over"
        );
    }
    assert!((3..18).contains(&stunned), "{stunned} of 20 attacks have stunned");
    assert_eq!(fight.state(hero).last_deed.feat, Some(FeatId::CRITICAL_STRIKE));
}

#[test]
fn a_weapon_can_do_more_than_hurt() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 2.2), fight.hero);
    // Whoever is hit falls asleep for two rounds, one time in four, if he fails a saving throw against 14.
    let sleep = fields(&[
        ("PropertyName", Value::U16(32)),
        ("Subtype", Value::U16(0)),
        ("CostTable", Value::U8(25)),
        ("CostValue", Value::U16(1)),
        ("Param1", Value::U8(0)),
        ("Param1Value", Value::U8(0)),
    ]);
    fight.play.uti("dreamer", SWORD, &[("PropertiesList", Value::List(vec![sleep]))]);
    fight.arm(hero, "dreamer", RIGHT);
    fight.settle();
    fight.attack(foe);
    let slept = (0..200 * SECOND).any(|_| {
        fight.play.step();
        fight.play.object(foe).hit_points = 30;
        fight.play.object(foe).creature().expect("a creature").condition.state == Some(State::Asleep)
    });
    assert!(slept, "nobody fell asleep in three minutes");
    fight.command(Command::Disengage);
    let awake = (1..1000).find(|_| {
        fight.play.step();
        fight.play.object(foe).creature().expect("a creature").condition.state.is_none()
    });
    assert_eq!(awake, Some(720), "twelve seconds after the step in which it fell asleep");

    // Whoever is asleep and has no more than four levels dies of the next blow.
    fight.play.act(|ctx| combat::order_attack(ctx, hero, combat::Assault::on(foe)));
    while fight.play.object(foe).creature().expect("a creature").condition.state.is_none() {
        fight.play.step();
        fight.play.object(foe).hit_points = 30;
    }
    fight.play.object(foe).hit_points = 1000;
    fight.times(6 * SECOND, "", foe);
    assert!(fight.play.world.is_dead(foe) || !fight.play.world.objects.contains(foe));
}
