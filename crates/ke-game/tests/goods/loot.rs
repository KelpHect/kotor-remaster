//! Containers and what the dead leave behind.

use std::f32::consts::FRAC_PI_2;

use crate::common::goods::{CREDITS, MEDPAC, NOTES, SWORD};
use crate::common::{Code, Play, nothing, ran};
use ke_formats::gff::Value;
use ke_formats::{Game, ResType};
use ke_frame::{Command, ItemCommand, ObjectId, PlayerAction};
use ke_game::combat;
use ke_game::item::{self, Screen};
use ke_game::object::{Hook, Object, ObjectType};
use ke_game::placeable::Pose;
use ke_math::Vec3;
use ke_script::Action;

/// Some templates: a medpac, a sword, a relic that the story needs, and money.
fn templates(play: &mut Play) {
    play.uti("medpac", MEDPAC, &[]);
    play.uti("sword", SWORD, &[]);
    play.uti("relic", SWORD, &[("Plot", Value::U8(1))]);
    play.uti("g_i_credits001", CREDITS, &[]);
}

fn steps(play: &mut Play, count: usize) {
    (0..count).for_each(|_| {
        play.step();
    });
}

fn bags(play: &Play) -> Vec<ObjectId> {
    let placed = |id: &ObjectId| play.world.objects.placed().contains(id);
    play.world.objects.by_tag(b"body bag").iter().copied().filter(placed).collect()
}

fn pose(play: &Play, id: ObjectId) -> Pose {
    play.world.objects.get(id).and_then(Object::placeable).expect("a placeable").pose
}

#[test]
fn the_player_empties_a_container() {
    let mut play = Play::with_rules(Game::K1);
    templates(&mut play);
    let (hero, chest) = (play.hero(), play.chest("chest", 1.0));
    play.script("opened", nothing());
    play.script("closed", nothing());
    play.hook(chest, Hook::Open, "opened");
    play.hook(chest, Hook::Close, "closed");
    play.give(chest, "medpac", 2);
    play.give(chest, "sword", 1);
    play.give(chest, "g_i_credits001", 25);

    play.act(|ctx| item::open(ctx, chest, hero));
    assert_eq!((play.world.supplies.screen, pose(&play, chest)), (Some(Screen::Container(chest)), Pose::Open));
    assert!(play.world.clock.is_paused());
    assert_eq!(play.step(), [ran("opened", chest)]);
    play.act(|ctx| item::open(ctx, chest, hero));
    assert_eq!(play.step(), [], "it is open already");

    play.script("disturbed", nothing());
    play.hook(chest, Hook::Disturbed, "disturbed");
    let runs = play.command(ItemCommand::TakeAll);
    assert_eq!(runs, [ran("disturbed", chest), ran("disturbed", chest), ran("closed", chest)], "money makes no noise");
    assert_eq!((play.world.supplies.screen, pose(&play, chest)), (None, Pose::Closed));
    assert!(!play.world.clock.is_paused());
    assert_eq!(play.inventory(hero), [("sword".to_owned(), 1), ("medpac".to_owned(), 2)]);
    assert_eq!(item::purse(&play.world, hero).expect("a purse").credits, 25);
    assert_eq!((play.inventory(chest).len(), play.world.objects.contains(chest)), (0, true));
    assert_eq!(play.command(ItemCommand::TakeAll), [], "nothing is open");
}

#[test]
fn the_player_takes_one_thing_and_puts_another_in() {
    let mut play = Play::with_rules(Game::K1);
    templates(&mut play);
    let (hero, chest) = (play.hero(), play.chest("chest", 1.0));
    let sword = play.give(chest, "sword", 1);
    let (medpacs, relic) = (play.give(hero, "medpac", 5), play.give(hero, "relic", 1));
    play.command(ItemCommand::PutIn { item: medpacs, count: 2 });
    assert_eq!(play.inventory(hero).len(), 2, "no container is open");

    play.act(|ctx| item::open(ctx, chest, hero));
    play.command(ItemCommand::Take(sword));
    play.command(ItemCommand::PutIn { item: medpacs, count: 2 });
    play.command(ItemCommand::PutIn { item: relic, count: 1 });
    play.step();
    assert_eq!(play.inventory(chest), [("medpac".to_owned(), 2)], "the relic can't be left anywhere");
    let left = [("relic".to_owned(), 1), ("sword".to_owned(), 1), ("medpac".to_owned(), 3)];
    assert_eq!(play.inventory(hero), left);
    play.command(ItemCommand::Close);
    assert_eq!(play.inventory(chest).len(), 1, "closing takes nothing");
}

#[test]
fn the_player_of_k2_reads_the_data_pad_that_he_takes_out_with_everything_else() {
    let mut play = Play::with_rules(Game::K2);
    ["first", "second", "third"].iter().for_each(|pad| play.uti(pad, NOTES, &[]));
    let (hero, chest, locker) = (play.hero(), play.chest("chest", 1.0), play.chest("LockerTSFInv", 1.0));
    let empty = |play: &mut Play, chest: ObjectId| {
        play.act(|ctx| item::open(ctx, chest, hero));
        play.command(ItemCommand::TakeAll);
        play.world.supplies.screen
    };
    play.give(chest, "first", 1);
    let second = play.give(chest, "second", 1);
    assert_eq!(empty(&mut play, chest), Some(Screen::DataPad(second)), "the one that comes last");
    assert!(play.world.clock.is_paused() && play.inventory(chest).is_empty());
    play.command(ItemCommand::Close);
    // He knows both, and never sees what is in the locker.
    for (place, pad) in [(chest, second), (locker, play.give(locker, "third", 1))] {
        play.act(|ctx| item::open(ctx, place, hero));
        play.command(ItemCommand::PutIn { item: pad, count: 1 });
        play.command(ItemCommand::Close);
        assert_eq!(empty(&mut play, place), None);
    }
}

#[test]
fn a_bag_disappears_once_it_is_empty() {
    let mut play = Play::with_rules(Game::K1);
    templates(&mut play);
    let (hero, bag) = (play.hero(), play.chest("bag", 1.0));
    play.object(bag).placeable_mut().expect("a placeable").contents.vanishes = true;
    play.give(bag, "medpac", 1);
    play.act(|ctx| item::open(ctx, bag, hero));
    play.command(ItemCommand::Close);
    steps(&mut play, 3);
    assert!(play.world.objects.contains(bag), "there is something left");
    play.act(|ctx| item::open(ctx, bag, hero));
    play.command(ItemCommand::TakeAll);
    steps(&mut play, 2);
    assert!(!play.world.objects.contains(bag));
    assert_eq!(play.inventory(hero).len(), 1);
}

#[test]
fn only_containers_open_and_only_the_player_sees_them() {
    for (game, opens) in [(Game::K1, true), (Game::K2, false)] {
        let mut play = Play::with_rules(game);
        let (hero, thief) = (play.hero(), play.creature("thief", 1.0));
        let (chest, table) = (play.chest("chest", 1.0), play.chest("table", 2.0));
        play.object(table).placeable_mut().expect("a placeable").contents.is_container = false;
        play.act(|ctx| {
            item::open(ctx, table, hero);
            item::open(ctx, chest, thief);
        });
        let is_open = |id| play.world.objects.get(id).and_then(Object::placeable).expect("one").contents.is_open;
        assert_eq!([table, chest].map(is_open), [false, opens], "{game:?}");
        assert_eq!(play.world.supplies.screen, None);
    }
}

#[test]
fn the_dead_leave_behind_what_their_template_says() {
    let mut play = Play::with_rules(Game::K1);
    templates(&mut play);
    play.table("bodybag", "2DA V2.0\n\nlabel name appearance corpse\n0 none 1 **** 0\n1 bag 1 3 0\n2 beast 1 217 1\n");
    play.table("appearance", "2DA V2.0\n\nlabel body_bag\n0 man 1\n1 beast 2\n");
    let hero = play.hero();
    let (worn, carried) = ([("sword", 16, true)], [("medpac", true), ("relic", false)]);
    play.utc("guard", &worn, &carried, &[("Gold", Value::U32(30))]);
    play.utc("beggar", &[], &[("relic", false)], &[]);
    let [guard, beggar] = play.open(&[("guard", ResType::UTC), ("beggar", ResType::UTC)])[..] else { panic!("two") };
    steps(&mut play, 2);
    play.act(|ctx| {
        combat::kill(ctx, guard, hero);
        combat::kill(ctx, beggar, hero);
    });
    steps(&mut play, 190);
    assert!(!play.world.objects.contains(guard), "the body is gone after three seconds");
    assert_eq!(bags(&play), [], "the bag isn't there yet");
    steps(&mut play, 30);
    let [bag] = bags(&play)[..] else { panic!("the beggar had nothing to leave") };
    let found = [("g_i_credits001", 30), ("medpac", 1), ("sword", 1)].map(|(tag, count)| (tag.to_owned(), count));
    assert_eq!(play.inventory(bag), found);
    let placeable = play.world.objects.get(bag).and_then(Object::placeable).expect("a placeable");
    assert_eq!((placeable.appearance, placeable.contents.vanishes, placeable.contents.owner), (3, true, guard));
    assert_eq!(play.world.objects.by_tag(b"relic").len(), 0, "the rest is gone with them");
    let place = play.world.objects.get(bag).expect("a bag").position();
    play.world.objects.set_position(hero, place);
    play.obey(Command::Act { action: PlayerAction::Use, target: bag });
    steps(&mut play, 60);
    assert_eq!(play.world.supplies.screen, Some(Screen::Container(bag)), "the player looks into it");
}

#[test]
fn some_beasts_stay_as_their_own_container() {
    let mut play = Play::with_rules(Game::K1);
    templates(&mut play);
    play.table("bodybag", "2DA V2.0\n\nlabel name appearance corpse\n0 none 1 **** 0\n1 bag 1 3 0\n2 beast 1 217 1\n");
    play.table("appearance", "2DA V2.0\n\nlabel body_bag\n0 man 1\n1 beast 2\n");
    let hero = play.hero();
    play.utc("rancor", &[], &[], &[("Appearance_Type", Value::U16(1)), ("BodyBag", Value::U8(2))]);
    let rancor = play.open(&[("rancor", ResType::UTC)])[0];
    steps(&mut play, 2);
    play.object(rancor).orientation = -Vec3::X;
    play.act(|ctx| combat::kill(ctx, rancor, hero));
    steps(&mut play, 220);
    let [body] = bags(&play)[..] else { panic!("a body") };
    let object = play.world.objects.get(body).expect("a body");
    let placeable = object.placeable().expect("a placeable");
    assert_eq!((placeable.appearance, placeable.contents.is_corpse), (217, true));
    assert_eq!((placeable.contents.is_container, placeable.contents.vanishes, object.plot), (false, false, false));
    assert_eq!((object.orientation, placeable.bearing), (-Vec3::X, FRAC_PI_2), "its walkmesh lies as the beast fell");
}

#[test]
fn a_broken_box_spills_what_was_in_it() {
    let mut play = Play::with_rules(Game::K1);
    templates(&mut play);
    play.table("bodybag", "2DA V2.0\n\nlabel name appearance corpse\n0 none 1 **** 0\n1 bag 1 3 0\n");
    play.utp("crate", &["medpac", "sword"], &[("CurrentHP", Value::I16(5))]);
    play.utp("empty", &[], &[("CurrentHP", Value::I16(5))]);
    let hero = play.hero();
    let [full, empty] = play.open(&[("crate", ResType::UTP), ("empty", ResType::UTP)])[..] else { panic!("two") };
    assert_eq!(play.inventory(full), [("sword".to_owned(), 1), ("medpac".to_owned(), 1)]);
    play.act(|ctx| {
        combat::kill(ctx, full, hero);
        combat::kill(ctx, empty, hero);
    });
    steps(&mut play, 160);
    assert!(!play.world.objects.contains(full) && !play.world.objects.contains(empty));
    let [bag] = bags(&play)[..] else { panic!("one bag") };
    assert_eq!(play.inventory(bag).len(), 2);
    assert_eq!(play.world.objects.of_type(ObjectType::Item).count(), 2);
}

#[test]
fn what_the_player_looks_at_is_his_when_it_breaks() {
    let mut play = Play::with_rules(Game::K1);
    templates(&mut play);
    let (hero, chest) = (play.hero(), play.chest("chest", 1.0));
    play.give(chest, "medpac", 4);
    play.act(|ctx| item::open(ctx, chest, hero));
    let destroy = Code::new().float(0.0).int(0).float(0.0).with_call(play.the(chest)).call(Action::DestroyObject);
    play.printed(hero, destroy);
    assert_eq!((play.world.supplies.screen, play.world.objects.contains(chest)), (None, false));
    assert_eq!(play.inventory(hero), [("medpac".to_owned(), 4)]);
}

#[test]
fn a_script_can_make_somebody_stay() {
    let mut play = Play::with_rules(Game::K1);
    templates(&mut play);
    let hero = play.hero();
    let soldier = play.fighter("soldier", 1.0);
    let sword = play.give(soldier, "sword", 1);
    play.printed(soldier, Code::new().int(1).int(1).int(0).call(Action::SetIsDestroyable));
    let destroy = |target: Code| Code::new().float(0.0).int(0).float(0.0).with_call(target).call(Action::DestroyObject);
    let target = play.the(soldier);
    play.printed(hero, destroy(target.clone()));
    assert!(play.world.objects.contains(soldier));
    play.printed(soldier, Code::new().int(1).int(1).int(1).call(Action::SetIsDestroyable));
    play.printed(hero, destroy(target));
    assert!(!play.world.objects.contains(soldier) && !play.world.objects.contains(sword));
    assert_eq!(bags(&play), [], "he wasn't dead");
}
