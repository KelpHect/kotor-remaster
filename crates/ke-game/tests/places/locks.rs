//! What creatures do with doors and boxes, one step after the other.

use std::sync::Arc;

use crate::common::place::add_module;
use crate::common::{Code, Play, nothing, ran, resref, wall};
use ke_formats::{Game, PathPoint, Pth, ResId, ResRef, ResType, Walkmesh};
use ke_frame::{Command, ObjectId, PlayerAction, SoundEvent};
use ke_game::door::Leaf;
use ke_game::item::{Item, Screen};
use ke_game::object::{Hook, Kind, Object};
use ke_game::placeable::{Placeable, Pose};
use ke_game::task::Task;
use ke_math::{Vec2, Vec3};
use ke_rules::{SkillRanks, testing};
use ke_script::Action;

/// Somebody who knows how to deal with locks and controls the party, and the texts that the player may read.
fn play(game: Game) -> (Play, ObjectId) {
    let mut play = Play::new(game);
    play.add_rules();
    play.table("creaturespeed", "2DA V2.0\n\n2daname walkrate runrate\n0 PLAYER 2 4\n");
    let columns = "moverate perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk";
    play.table("appearance", &format!("2DA V2.0\n\n{columns}\n0 PLAYER 0.3 0.5 0.25 1.8 50 5 1.5\n"));
    let texts = [
        (329, "Security"),
        (1370, "Impossible"),
        (1392, "Success"),
        (1393, "Failure"),
        (1408, "<CUSTOM1>: <CUSTOM2>, <CUSTOM4> <CUSTOM5> <CUSTOM7> = <CUSTOM3> of <CUSTOM8>"),
        (1431, "It needs a key."),
        (1432, "The key fits."),
        (1435, "You don't know how."),
        (1437, "It is locked."),
        (1439, "Locked"),
        (1519, "Too hard"),
    ];
    play.texts(&texts);
    let player = play.player(0.0);
    learn(&mut play, player, 5);
    (play, player)
}

fn learn(play: &mut Play, id: ObjectId, rank: i8) {
    let sheet = &mut play.object(id).creature_mut().expect("a creature").sheet;
    *sheet = testing::sheet(0, 1);
    sheet.skills = SkillRanks::new([0, 0, 0, 0, 0, 0, rank, 0]);
}

fn door(play: &mut Play, x: f32) -> ObjectId {
    let id = play.place(Kind::Door(Box::default()), "door", x);
    for (hook, script) in [
        (Hook::Open, "open"),
        (Hook::Close, "close"),
        (Hook::Lock, "lock"),
        (Hook::Unlock, "unlock"),
        (Hook::FailToOpen, "fail"),
    ] {
        play.script(script, nothing());
        play.hook(id, hook, script);
    }
    id
}

fn chest(play: &mut Play, x: f32) -> ObjectId {
    let mut part = Placeable { usable: true, ..Placeable::default() };
    part.contents.is_container = true;
    let id = play.place(Kind::Placeable(Box::new(part)), "chest", x);
    for (hook, script) in [(Hook::Open, "open"), (Hook::Used, "used"), (Hook::FailToOpen, "fail")] {
        play.script(script, nothing());
        play.hook(id, hook, script);
    }
    id
}

/// The object, for a script. No other may have its tag.
fn find(play: &Play, id: ObjectId) -> Code {
    let tag = play.world.objects.get(id).expect("it is there").tag().to_string();
    Code::new().int(0).string(&tag).call(Action::GetObjectByTag)
}

/// Tells an object by a script to do something with a thing.
fn tell(play: &mut Play, who: ObjectId, action: Action, thing: ObjectId) -> Vec<(String, ObjectId)> {
    play.script("order", find(play, thing).call(action).end());
    let runs = play.run("order", who);
    runs.into_iter().filter(|(script, _)| script != "order").collect()
}

/// Which scripts of things run while so many milliseconds go by.
fn wait(play: &mut Play, millis: u64) -> Vec<(String, ObjectId)> {
    let mut runs = Vec::new();
    // Not by the clock, which stands still while the player looks into a box.
    for _ in 0..millis * 60 / 1000 {
        runs.extend(play.step());
    }
    runs
}

fn leaf(play: &Play, id: ObjectId) -> Leaf {
    play.world.objects.get(id).and_then(Object::door).expect("a door").goal()
}

fn lines(play: &Play) -> Vec<String> {
    play.world.messages.view().into_iter().map(|notice| notice.text).collect()
}

/// Gives somebody an item with this tag.
fn give(play: &mut Play, who: ObjectId, tag: &str) -> ObjectId {
    let mut key = Object::new(Kind::Item(Box::<Item>::default()), tag);
    key.template = resref("key");
    let key = play.world.add(key);
    ke_game::item::hand_over(&mut play.world, &play.content, key, ObjectId::INVALID, who, true);
    key
}

#[test]
fn a_creature_walks_up_to_a_door_and_opens_it() {
    let (mut play, player) = play(Game::K1);
    let id = door(&mut play, 10.0);
    assert_eq!(tell(&mut play, player, Action::ActionOpenDoor, id), []);
    assert_eq!(wait(&mut play, 6000), [ran("open", id)]);
    assert_eq!(leaf(&play, id), Leaf::OpenFromBehind);
    let creature = play.world.objects.get(player).expect("it is there");
    let left = 10.0 - creature.position().x;
    assert!((0.5..1.5).contains(&left) && creature.orientation.x > 0.9, "{left} m before it, facing it");
    assert!(creature.tasks.is_empty());
}

/// With `preciseuse` a creature has to stand exactly there.
#[test]
fn a_box_is_used_from_the_nearer_of_its_two_places() {
    for (is_precise, away) in [(0, 1.05), (1, 0.1)] {
        let (mut play, player) = play(Game::K1);
        play.table("placeables", &format!("2DA V2.0\n\nmodelname preciseuse\n0 plc {is_precise}\n"));
        let mesh = Walkmesh {
            in_area: false,
            position: Vec3::ZERO,
            use_points: [Vec3::new(2.0, 0.0, 0.0), Vec3::new(-2.0, 0.0, 0.0)],
            vertices: Vec::new(),
            faces: Vec::new(),
            neighbours: Vec::new(),
            boxes: Vec::new(),
            borders: Vec::new(),
        };
        play.content.insert(ResId::new(resref("plc"), ResType::PWK), Arc::new(mesh));
        let id = chest(&mut play, 10.0);
        tell(&mut play, player, Action::ActionInteractObject, id);
        assert_eq!(wait(&mut play, 5000), [ran("open", id), ran("used", id)]);
        let left = 8.0 - play.world.objects.get(player).expect("it is there").position().x;
        assert!((left - away).abs() < 0.1, "{left} m are left with {is_precise}");
    }
}

/// The box itself stands where it is used from, so the way ends beside that place. The leader still comes near the place, and
/// not only near the end of the way.
#[test]
fn a_box_is_used_from_beside_a_place_where_nobody_can_stand() {
    let (mut play, player) = play(Game::K1);
    let columns = "moverate perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk";
    play.table("appearance", &format!("2DA V2.0\n\n{columns}\n0 PLAYER 0.5 0.5 0.25 1.8 50 5 1.5\n"));
    play.table("placeables", "2DA V2.0\n\nmodelname\n0 plc\n1 wall\n");
    let mut small = Arc::unwrap_or_clone(wall());
    small.vertices.iter_mut().for_each(|corner| corner.y *= 0.1);
    play.content.insert(ResId::new(resref("plc"), ResType::PWK), Arc::new(small));
    play.content.insert(ResId::new(resref("wall"), ResType::PWK), wall());
    // The path points lead around a wall that is in the way.
    let barrier = Placeable { appearance: 1, ..Placeable::default() };
    play.place(Kind::Placeable(Box::new(barrier)), "wall", 5.0);
    add_module(&mut play);
    let point = |x: f32, y: f32, next: usize| PathPoint { position: Vec2::new(x, y), leads_to: vec![next] };
    let paths = Pth { points: vec![point(5.0, -3.0, 1), point(8.0, -0.5, 0)] };
    play.content.insert(ResId::new(resref("area"), ResType::PTH), paths);

    let id = chest(&mut play, 10.0);
    tell(&mut play, player, Action::ActionInteractObject, id);
    let place = (0..600).find_map(|_| {
        play.step();
        let leader = play.object(player);
        matches!(leader.tasks.waiting().next(), Some(Task::Wait(_))).then(|| leader.position())
    });
    let left = place.expect("the walk ends").distance(Vec3::new(10.0, 0.0, 0.0));
    assert!((1.0..1.25).contains(&left), "{left} m are left");
    assert_eq!(wait(&mut play, 1000), [ran("open", id), ran("used", id)]);
}

#[test]
fn things_open_doors_from_where_they_are() {
    let (mut play, _) = play(Game::K1);
    let (id, chest) = (door(&mut play, 10.0), chest(&mut play, 90.0));
    play.object(id).lock_mut().expect("a lock").locked = true;
    tell(&mut play, chest, Action::ActionOpenDoor, id);
    assert_eq!(wait(&mut play, 100), [ran("open", id)], "a lock doesn't stop them");
    let waits = play.world.objects.get(chest).expect("it is there").tasks.waiting().next();
    assert_eq!(waits, Some(&Task::Wait(500)));
}

#[test]
fn a_locked_door_says_so_and_only_to_the_player() {
    let (mut play, player) = play(Game::K1);
    play.table("genericdoors", "2DA V2.0\n\nmodelname soundapptype\n0 dor_a 0\n");
    play.table("placeableobjsnds", "2DA V2.0\n\nopened locked\n0 creak rattle\n");
    let id = door(&mut play, 1.0);
    play.object(id).lock_mut().expect("a lock").locked = true;
    let other = play.creature("other", 0.5);
    assert_eq!(tell(&mut play, other, Action::ActionOpenDoor, id), [ran("fail", id)]);
    assert!(lines(&play).is_empty() && play.output.sounds.is_empty());

    assert_eq!(tell(&mut play, player, Action::ActionOpenDoor, id), [ran("fail", id)]);
    let sounds: Vec<ResRef> = play.output.sounds.iter().filter_map(sound).collect();
    assert_eq!((lines(&play), sounds), (vec!["It is locked.".into()], vec![resref("rattle")]));
    assert_eq!(play.world.messages.remark(id), Some("Locked"));
    wait(&mut play, 5000);
    assert_eq!((play.world.messages.remark(id), leaf(&play, id)), (None, Leaf::Closed));
}

fn sound(event: &SoundEvent) -> Option<ResRef> {
    match event {
        SoundEvent::Play(sound) => Some(sound.name),
        _ => None,
    }
}

#[test]
fn a_key_opens_what_it_fits_and_may_be_used_up() {
    let (mut play, player) = play(Game::K1);
    let id = door(&mut play, 1.0);
    let lock = play.object(id).lock_mut().expect("a lock");
    (lock.locked, lock.key_required, lock.key, lock.uses_up_key) = (true, true, "blue".into(), true);
    give(&mut play, player, "red");
    assert_eq!(tell(&mut play, player, Action::ActionOpenDoor, id), [ran("fail", id)]);
    let key = give(&mut play, player, "blue");
    assert_eq!(tell(&mut play, player, Action::ActionOpenDoor, id), [ran("open", id)]);
    assert_eq!(lines(&play).last().map(String::as_str), Some("The key fits."));
    wait(&mut play, 100);
    let lock = play.world.objects.get(id).and_then(Object::lock).expect("a lock");
    assert!(!lock.locked && !play.world.objects.contains(key));
}

#[test]
fn it_takes_time_and_skill_to_pick_a_lock() {
    let (mut play, player) = play(Game::K1);
    let id = door(&mut play, 1.0);
    let lock = play.object(id).lock_mut().expect("a lock");
    (lock.locked, lock.open_dc) = (true, 26);
    tell(&mut play, player, Action::ActionUnlockObject, id);
    assert_eq!(wait(&mut play, 1600), []);
    assert_eq!(lines(&play), ["Security: Failure, 20 + 5 = 25 of 26"]);
    assert_eq!(play.world.messages.remark(id), Some("Security *Too hard*"));

    learn(&mut play, player, 6);
    tell(&mut play, player, Action::ActionUnlockObject, id);
    assert_eq!(wait(&mut play, 1400), []);
    assert_eq!(wait(&mut play, 200), [ran("open", id)], "K1 has no script for unlocking");
    assert_eq!(lines(&play).last().map(String::as_str), Some("Security: Success, 20 + 6 = 26 of 26"));

    play.object(id).lock_mut().expect("a lock").open_dc = 60;
    play.object(id).lock_mut().expect("a lock").locked = true;
    tell(&mut play, player, Action::ActionUnlockObject, id);
    wait(&mut play, 1600);
    assert_eq!(play.world.messages.remark(id), Some("*Impossible*"), "together that is too long");
}

#[test]
fn a_door_of_k2_hears_of_its_lock_both_ways() {
    let (mut play, player) = play(Game::K2);
    let id = door(&mut play, 1.0);
    // In a normal game that is 21 and 5.
    let lock = play.object(id).lock_mut().expect("a lock");
    (lock.locked, lock.open_dc, lock.step_modifier) = (true, 99, 5);
    learn(&mut play, player, 5);
    tell(&mut play, player, Action::ActionUnlockObject, id);
    assert_eq!(wait(&mut play, 1600), [ran("fail", id)]);
    assert_eq!(play.world.messages.remark(id), Some("Security *Too hard*"), "and not that it is locked");
    learn(&mut play, player, 6);
    tell(&mut play, player, Action::ActionUnlockObject, id);
    assert_eq!(wait(&mut play, 1600), [ran("open", id), ran("unlock", id)]);
    let experience = play.world.objects.get(player).and_then(Object::creature).map(|player| player.sheet.experience);
    assert_eq!(experience, Some(10), "for a lock that is 20 harder than the player's level or more");
}

#[test]
fn who_knows_nothing_of_locks_leaves_them_alone() {
    let (mut play, player) = play(Game::K1);
    learn(&mut play, player, 0);
    let id = door(&mut play, 1.0);
    for action in [Action::ActionUnlockObject, Action::ActionLockObject] {
        tell(&mut play, player, action, id);
        assert!(play.world.objects.get(player).expect("it is there").tasks.is_empty());
    }
    assert_eq!(lines(&play), ["You don't know how."]);
}

#[test]
fn a_door_is_locked_with_the_same_skill() {
    let (mut play, player) = play(Game::K1);
    let id = door(&mut play, 1.0);
    play.object(id).lock_mut().expect("a lock").close_dc = 25;
    tell(&mut play, player, Action::ActionLockObject, id);
    assert_eq!(wait(&mut play, 1600), [ran("lock", id)]);
    assert!(play.world.objects.get(id).and_then(Object::lock).is_some_and(|lock| lock.locked));
}

#[test]
fn the_lid_opens_before_the_player_looks_into_a_box() {
    let (mut play, player) = play(Game::K1);
    let id = chest(&mut play, 1.0);
    assert_eq!(tell(&mut play, player, Action::ActionInteractObject, id), [ran("open", id), ran("used", id)]);
    assert_eq!(play.world.supplies.screen, Some(Screen::Container(id)));
    assert_eq!(play.world.objects.get(id).and_then(Object::placeable).map(|chest| chest.pose), Some(Pose::Open));

    play.act(|ctx| ke_game::item::close(ctx, id, player));
    play.world.objects.remove(id);
    let id = chest(&mut play, 1.0);
    play.object(id).lock_mut().expect("a lock").locked = true;
    assert_eq!(tell(&mut play, player, Action::ActionInteractObject, id), [ran("used", id)], "its script always runs");
    assert_eq!(lines(&play), ["It is locked."]);
}

#[test]
fn a_box_that_was_unlocked_is_looked_into_at_once() {
    let (mut play, player) = play(Game::K1);
    let id = chest(&mut play, 1.0);
    let lock = play.object(id).lock_mut().expect("a lock");
    (lock.locked, lock.open_dc) = (true, 20);
    tell(&mut play, player, Action::ActionUnlockObject, id);
    assert_eq!(wait(&mut play, 1700), [ran("open", id), ran("used", id)]);
}

#[test]
fn scripts_ask_what_can_be_done_with_a_door() {
    let (mut play, player) = play(Game::K1);
    let id = door(&mut play, 1.0);
    let all = (0..5).fold(Code::new(), |code, action| {
        let ask = Code::new().int(action).with_call(find(&play, id)).call(Action::GetIsDoorActionPossible);
        code.with_call(ask.call(Action::PrintInteger))
    });
    assert_eq!(play.printed(player, all.clone()), ["1", "0", "1", "1", "0"], "open, unlock, bash, ignore, knock");
    let lock = play.object(id).lock_mut().expect("a lock");
    (lock.locked, lock.open_dc) = (true, 25);
    play.object(id).plot = true;
    assert_eq!(play.printed(player, all.clone()), ["0", "1", "0", "1", "0"]);
    play.object(id).lock_mut().expect("a lock").open_dc = 26;
    assert_eq!(play.printed(player, all), ["0", "0", "0", "1", "0"]);
}

#[test]
fn the_player_sends_the_leader_to_doors_and_boxes() {
    let (mut play, player) = play(Game::K1);
    let (door, chest, far) = (door(&mut play, 6.0), chest(&mut play, 1.0), chest(&mut play, 12.0));
    let order = |play: &mut Play, action, target| play.step_with(vec![Command::Act { action, target }]);
    order(&mut play, PlayerAction::Open, door);
    order(&mut play, PlayerAction::Use, chest);
    let first_the_door = [ran("open", door), ran("open", chest), ran("used", chest)];
    assert_eq!(wait(&mut play, 6000), first_the_door, "the box waits until it is done with the door");
    play.act(|ctx| ke_game::item::close(ctx, chest, player));

    order(&mut play, PlayerAction::Use, far);
    order(&mut play, PlayerAction::Open, door);
    assert_eq!(wait(&mut play, 6000), [ran("close", door)], "an open door closes, and the other box is forgotten");

    order(&mut play, PlayerAction::Unlock, door);
    assert!(play.world.objects.get(player).expect("it is there").tasks.is_empty(), "it isn't locked");
    play.object(door).lock_mut().expect("a lock").locked = true;
    order(&mut play, PlayerAction::Unlock, door);
    assert_eq!(wait(&mut play, 1700), [ran("open", door)]);
}

#[test]
fn a_script_shuts_a_door_at_once() {
    for (game, shut) in [(Game::K1, Action::YavinHackCloseDoor), (Game::K2, Action::YavinHackDoorClose)] {
        let (mut play, hero) = play(game);
        let id = door(&mut play, 3.0);
        tell(&mut play, hero, Action::ActionOpenDoor, id);
        wait(&mut play, 3000);
        assert_ne!(leaf(&play, id), Leaf::Closed);
        let runs = tell(&mut play, hero, shut, id);
        assert_eq!(leaf(&play, id), Leaf::Closed);
        assert!(runs.iter().all(|(_, object)| *object != id), "the door hears nothing of it: {runs:?}");
    }
}
