//! The thrown lightsaber, and leaps to somebody.

use crate::common::arena::{Fight, RIGHT, SECOND};
use crate::common::{Code, resref};
use ke_formats::{Game, ResId, ResType};
use ke_frame::{FlightEnd, ObjectId};
use ke_game::snapshot;
use ke_rules::FeatId;
use ke_rules::testing::{self, table};
use ke_script::Action;

/// The player's character with a lightsaber, on the fourth level, and an enemy so many metres away.
fn fight(game: Game, distance: f32) -> (Fight, ObjectId) {
    let mut fight = Fight::new(game);
    // The one of K2 has enough rows. It has to come before anybody asks for the rules.
    let powers = testing::k2_tables("spells").expect("the made-up table");
    let more = table("name casttime\n4 504 3000\n49 549 1500");
    fight.play.content.insert(ResId::new(resref("spells"), ResType::TWO_DA), powers.with_changes(&more));
    fight.play.uti("saber", 8, &[]);
    fight.arm(fight.hero, "saber", RIGHT);
    let foe = fight.foe("foe", distance);
    let hero = fight.hero;
    for id in [hero, foe] {
        fight.play.object(id).creature_mut().expect("a creature").sheet = testing::sheet(0, 4);
    }
    fight.settle();
    (fight, foe)
}

/// Puts an effect on the player's character that has the objects with these tags as its arguments.
fn affect(fight: &mut Fight, action: Action, tags: &[&str]) {
    let find = |tag| Code::new().int(0).string(tag).call(Action::GetObjectByTag);
    let effect = tags.iter().rev().fold(Code::new().int(0), |code, tag| code.with_call(find(tag))).call(action);
    let hero = fight.hero;
    fight
        .play
        .printed(hero, Code::new().float(0.0).object(0).with_call(effect).int(0).call(Action::ApplyEffectToObject));
}

fn x(fight: &Fight, id: ObjectId) -> f32 {
    fight.play.world.objects.get(id).expect("it is there").position().x
}

#[test]
fn a_thrown_lightsaber_cuts_everybody_on_its_way_and_comes_back() {
    let throw = |game: Game| {
        let (mut fight, first) = fight(game, 5.0);
        let second = fight.foe("second", 10.0);
        let hero = fight.hero;
        let in_hand = |fight: &Fight| {
            let seen = snapshot(&fight.play.world, &fight.play.content);
            let hero = seen.instances.iter().find(|instance| instance.object == hero).expect("he is there");
            hero.attachments.iter().any(|attachment| attachment.node == "rhand")
        };
        assert!(in_hand(&fight));
        affect(&mut fight, Action::EffectLightsaberThrow, &["foe", "second", "nobody"]);
        let seen = snapshot(&fight.play.world, &fight.play.content);
        let [flight] = &seen.flights[..] else { panic!("one flies: {:?}", seen.flights) };
        let ends: Vec<_> = flight.legs.iter().map(|leg| (leg.to, leg.millis)).collect();
        let body = |id, node| FlightEnd::Body(id, resref(node));
        assert!(!in_hand(&fight), "it is in the air");
        let times = [first, second].map(|foe| {
            let before = fight.play.object(foe).hit_points;
            let mut steps = 0;
            while fight.play.object(foe).hit_points == before {
                fight.play.step();
                steps += 1;
                assert!(steps < 5 * SECOND, "it never hits");
            }
            let lost = before - fight.play.object(foe).hit_points;
            assert!((2..=12).contains(&lost), "two dice: {lost}");
            steps
        });
        for _ in 0..2 * SECOND {
            fight.play.step();
        }
        assert!(in_hand(&fight), "it is back");
        assert_eq!(
            ends.iter().map(|(end, _)| *end).collect::<Vec<_>>(),
            [body(first, "impact"), body(second, "impact"), body(hero, "rhand")]
        );
        (ends.iter().map(|(_, millis)| *millis).collect::<Vec<_>>(), times)
    };
    // The whole way of 20 metres takes as long as casting the power.
    assert_eq!(throw(Game::K1), (vec![375, 375, 750], [23, 22]));
    // K2 looks at another power when he doesn't know the better ones.
    assert_eq!(throw(Game::K2), (vec![750, 750, 1500], [45, 45]));
}

#[test]
fn a_leap_ends_where_he_can_strike() {
    let (mut fight, _) = fight(Game::K1, 15.0);
    let hero = fight.hero;
    affect(&mut fight, Action::EffectForceJump, &["foe"]);
    for _ in 0..17 {
        fight.play.step();
    }
    assert_eq!(x(&fight, hero), 0.0, "he gets ready first");
    for _ in 0..22 {
        fight.play.step();
    }
    let distance = 15.0 - x(&fight, hero);
    assert!((1.0..3.5).contains(&distance), "{distance}");
}

#[test]
fn whoever_has_learned_it_jumps_at_an_enemy_who_is_far_away() {
    let near_after = |distance: f32, feats: &[FeatId]| {
        let (mut fight, foe) = fight(Game::K1, distance);
        let hero = fight.hero;
        fight.play.object(hero).creature_mut().expect("a creature").sheet.feats.extend(feats);
        fight.attack(foe);
        let (mut steps, start) = (0, x(&fight, foe));
        while start - x(&fight, hero) > 3.5 {
            fight.play.step();
            steps += 1;
            assert!(steps < 10 * SECOND, "he never comes there");
        }
        steps
    };
    let jump = [FeatId::FORCE_JUMP];
    assert!(near_after(15.0, &jump) < SECOND);
    assert!(near_after(15.0, &[]) > 2 * SECOND, "he runs");
    assert!(near_after(9.5, &jump) > SECOND, "he only jumps from ten metres on");
}
