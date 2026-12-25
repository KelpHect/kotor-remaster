//! What the player reads about fights.

use crate::common::Code;
use crate::common::arena::{Fight, RIGHT, SECOND};
use ke_formats::Game;
use ke_frame::{NoticeView, ObjectId};
use ke_game::combat::{self, Cause, Hurt};
use ke_game::view;
use ke_rules::{Damage, DamageTypes};
use ke_script::Action;

/// Texts that name their numbers, so that a line can be taken apart again.
const TEXTS: [(u32, &str); 40] = [
    (1392, "success"),
    (1393, "failure"),
    (1402, "<CUSTOM0> hurt <CUSTOM2>"),
    (1403, "<CUSTOM0> hurts <CUSTOM1> <CUSTOM2>"),
    (1406, "<CUSTOM0> save <CUSTOM1> <CUSTOM2> <CUSTOM3> d<CUSTOM4><CUSTOM5> dc<CUSTOM6>"),
    (1407, "<CUSTOM0> killed <CUSTOM1>: <CUSTOM2>"),
    (1423, "physical <CUSTOM0>"),
    (1444, "fire <CUSTOM0>"),
    (1459, "sneak"),
    (1511, "critical"),
    (42030, "<CUSTOM0> <CUSTOM1>"),
    (42032, "stunned"),
    (42042, "<CUSTOM0> <CUSTOM1> <CUSTOM2>"),
    (42043, "hits"),
    (42044, "misses"),
    (42046, "with <CUSTOM0>"),
    (42119, "<CUSTOM0> <CUSTOM1> <CUSTOM2> <CUSTOM3>"),
    (42133, "hit"),
    (42134, "miss"),
    (42146, "attack <CUSTOM0> <CUSTOM1> ="),
    (42148, "threat <CUSTOM0> <CUSTOM1> <CUSTOM2> <CUSTOM3> <CUSTOM4>"),
    (42149, "defence <CUSTOM0> = 10"),
    (42150, "damage <CUSTOM0> = <CUSTOM1>"),
    (42154, " str <CUSTOM0>"),
    (42303, "death"),
    (42314, "main"),
    (42315, "off"),
    (42316, " <CUSTOM0>"),
    (42318, " <CUSTOM0> <CUSTOM1>"),
    (42331, " focus <CUSTOM0>"),
    (42332, " effects <CUSTOM0>"),
    (42333, " two <CUSTOM0>"),
    (42334, " small <CUSTOM0>"),
    (42338, " armor <CUSTOM0>"),
    (42339, " dex <CUSTOM0>"),
    (42340, " class <CUSTOM0>"),
    (42343, " feat <CUSTOM0>"),
    (42390, "always"),
    (42391, "never"),
    (42392, " base <CUSTOM0>"),
];

fn lines(fight: &Fight) -> Vec<NoticeView> {
    view(&fight.play.world, &fight.play.content, &fight.play.output).menu.notices.clone()
}

/// The sum of all numbers behind the sign of equality, and the number before it.
fn sums(line: &str) -> (i32, i32) {
    let numbers = |text: &str| text.split(' ').filter_map(|word| word.parse::<i32>().ok()).sum();
    let (total, parts) = line.split_once(" =").expect("a sum");
    (numbers(total), numbers(parts))
}

#[test]
fn every_attack_is_told_with_its_parts() {
    let mut fight = Fight::new(Game::K1);
    fight.play.texts(&TEXTS);
    let hero = fight.hero;
    fight.arm(hero, "sword", RIGHT);
    let foe = fight.foe("foe", 2.2);
    fight.settle();
    assert_eq!(lines(&fight), []);
    fight.attack(foe);
    for _ in 0..20 * SECOND {
        fight.play.object(foe).hit_points = 30;
        fight.play.step();
    }
    let lines = lines(&fight);
    let summaries: Vec<&str> = lines.iter().filter(|line| line.is_warning).map(|line| line.text.as_str()).collect();
    assert!(summaries.len() >= 6, "{summaries:?}");
    let starts = |line: &str, words: &str| line.starts_with(words);
    assert!(summaries.iter().all(|line| starts(line, " hits . ") || starts(line, " misses . ")), "{summaries:?}");
    for line in lines.iter().map(|line| line.text.as_str()) {
        let is_sum = ["attack", "defence", "damage"].iter().any(|words| starts(line, words));
        if is_sum && !line.contains("always") && !line.contains("never") {
            let (total, parts) = sums(line);
            assert_eq!(total, parts, "{line}");
        }
    }
    let count = |words: &str| lines.iter().filter(|line| starts(&line.text, words)).count();
    assert_eq!((count("attack"), count("defence")), (summaries.len(), summaries.len()));
    let hits = summaries.iter().filter(|line| line.contains(" hits ")).count();
    assert!(hits > 0 && count("damage") == hits, "{lines:#?}");
}

#[test]
fn k2_tells_of_fights_in_a_list_of_their_own() {
    let mut fight = Fight::new(Game::K2);
    fight.play.texts(&TEXTS);
    let hurt = Hurt { damage: Damage::new(DamageTypes::FIRE, 7), cause: Cause::Other(DamageTypes::FIRE) };
    let hero = fight.hero;
    fight.play.act(|ctx| combat::damage(ctx, hero, ObjectId::INVALID, &hurt));
    let menu = view(&fight.play.world, &fight.play.content, &fight.play.output).menu;
    let told: Vec<&str> = menu.fights.iter().map(|line| line.text.as_str()).collect();
    assert_eq!((told, menu.notices.len()), (vec![" hurt 7 (fire 7)"], 0));
}

#[test]
fn what_happens_without_a_blow_is_told_too() {
    let mut fight = Fight::new(Game::K1);
    fight.play.texts(&TEXTS);
    let (hero, foe) = (fight.hero, fight.foe("foe", 2.2));
    let texts = |fight: &Fight| lines(fight).into_iter().map(|line| line.text).collect::<Vec<_>>();
    let hurt = |fight: &mut Fight, id, by| {
        let hurt = Hurt { damage: Damage::new(DamageTypes::FIRE, 7), cause: Cause::Other(DamageTypes::FIRE) };
        fight.play.act(|ctx| combat::damage(ctx, id, by, &hurt));
    };
    hurt(&mut fight, foe, hero);
    hurt(&mut fight, hero, ObjectId::INVALID);
    assert_eq!(texts(&fight), [" hurts  7 (fire 7)", " hurt 7 (fire 7)"]);
    let throw = Code::new().object(foe.raw()).int(0).int(1).object(0).call(Action::WillSave).call(Action::PrintInteger);
    assert_eq!(fight.play.printed(hero, throw), ["1"]);
    let line = texts(&fight).pop().expect("a line");
    assert!(line.contains(" success ") && line.ends_with(" dc1"), "{line}");

    // Strangers settle their affairs among themselves, and so does everybody far away.
    let other = fight.foe("other", 3.0);
    let count = texts(&fight).len();
    hurt(&mut fight, foe, other);
    fight.play.world.objects.set_position(foe, ke_math::Vec3::new(31.0, 0.0, 0.0));
    hurt(&mut fight, foe, other);
    assert_eq!(texts(&fight).len(), count);
}
