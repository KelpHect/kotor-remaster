//! What the leader of the party can turn to, what it turns to by itself, and what the player can do with that.

mod common;

use common::{Play, nothing, ran, resref, wall};
use ke_formats::{Game, ResId, ResType, TwoDa};
use ke_frame::{Alert, Command, Hindrance, Lesson, Notice, ObjectId, PlayerAction, PlayingView};
use ke_game::ai::Senses;
use ke_game::area::{self, Arrival};
use ke_game::event::{Event, What};
use ke_game::faction::Factions;
use ke_game::object::{Hook, Kind};
use ke_game::placeable::Placeable;
use ke_game::trap::Trap;
use ke_game::trigger::Trigger;
use ke_game::view;
use ke_math::Vec3;
use ke_rules::{SkillRanks, testing};

/// Everybody around is an enemy of the player from faction 1 on, and a friend in faction 2.
fn play(game: Game) -> (Play, ObjectId) {
    let mut play = Play::with_rules(game);
    let table = "2DA V2.0\n\nlabel a b\n0 Player 0 100\n1 a 100 50\n2 b 50 100\n";
    play.world.factions = Factions::read(&TwoDa::read(table.as_bytes()).expect("a table"));
    let player = play.player(0.0);
    let object = play.object(player);
    object.orientation = Vec3::X;
    object.hit_points = 50;
    let creature = object.creature_mut().expect("a creature");
    creature.routine.senses = Senses::new(30.0, 30.0);
    creature.sheet = testing::sheet(0, 5);
    (play, player)
}

fn somebody(play: &mut Play, tag: &str, faction: i32, place: Vec3) -> ObjectId {
    let id = play.creature(tag, place.x);
    play.world.objects.set_position(id, place);
    let object = play.object(id);
    (object.faction, object.hit_points) = (faction, 50);
    id
}

fn door(play: &mut Play, place: Vec3) -> ObjectId {
    let id = play.place(Kind::Door(Box::default()), "door", place.x);
    play.world.objects.set_position(id, place);
    id
}

fn placeable(play: &mut Play, is_container: bool, x: f32) -> ObjectId {
    let mut part = Placeable { usable: true, ..Placeable::default() };
    part.contents.is_container = is_container;
    play.place(Kind::Placeable(Box::new(part)), "thing", x)
}

fn playing(play: &Play) -> PlayingView {
    view(&play.world, &play.content, &play.output).playing
}

fn target(play: &Play) -> ObjectId {
    play.world.target.object()
}

/// Lets some steps go by, and gives back what the player is told in them.
fn wait(play: &mut Play, steps: u32) -> Vec<Notice> {
    let mut notices = Vec::new();
    for _ in 0..steps {
        play.step();
        notices.append(&mut play.output.notices);
    }
    notices
}

/// The leader looks along +X.
#[test]
fn the_keys_go_around_to_the_left_and_k2_looks_less_far() {
    for (game, count) in [(Game::K1, 5), (Game::K2, 4)] {
        let (mut play, _) = play(game);
        let left = somebody(&mut play, "left", 2, Vec3::new(1.0, 5.0, 0.0));
        let right = somebody(&mut play, "right", 2, Vec3::new(1.0, -5.0, 0.0));
        let door = door(&mut play, Vec3::new(4.0, 0.0, 0.0));
        let enemy = somebody(&mut play, "enemy", 1, Vec3::new(-25.0, 1.0, 0.0));
        let far = placeable(&mut play, false, 12.0);
        play.object(door).orientation = Vec3::X;
        wait(&mut play, 2);
        let near: Vec<_> = playing(&play).nearby.iter().map(|near| near.object).collect();
        let all = [door, far, left, enemy, right];
        let expected: Vec<_> = all.into_iter().filter(|id| count == 5 || *id != far).collect();
        assert_eq!(near, expected, "{game:?}: things are only targets of K2 within ten metres");
        assert!(playing(&play).nearby.iter().all(|near| near.is_hostile == (near.object == enemy)));

        play.obey(Command::SetTarget(door));
        play.obey(Command::NextTarget { backwards: true });
        assert_eq!(target(&play), right, "behind the first comes the last");
        play.obey(Command::NextTarget { backwards: false });
        assert_eq!(target(&play), door);
        play.obey(Command::Act { action: PlayerAction::Attack, target: enemy });
        play.obey(Command::SetTarget(door));
        play.obey(Command::NextTarget { backwards: false });
        assert_eq!(target(&play), enemy, "in a fight only enemies count");
    }
}

#[test]
fn the_leader_turns_to_what_is_before_it_and_keeps_what_the_player_chose() {
    let (mut play, player) = play(Game::K1);
    let near = placeable(&mut play, false, 3.0);
    let next = placeable(&mut play, true, 5.0);
    let behind = placeable(&mut play, false, -1.0);
    wait(&mut play, 1);
    assert_eq!(target(&play), near);
    play.obey(Command::SetTarget(next));
    assert_eq!(target(&play), next);
    play.object(player).orientation = Vec3::NEG_X;
    wait(&mut play, 60);
    assert_eq!(target(&play), next, "it can turn away");
    play.object(next).placeable_mut().expect("a placeable").usable = false;
    wait(&mut play, 1);
    assert_eq!(target(&play), behind);
    play.object(behind).placeable_mut().expect("a placeable").usable = false;
    wait(&mut play, 1);
    assert_eq!((target(&play), playing(&play).target), (ObjectId::INVALID, None), "the others are behind it now");
}

#[test]
fn an_enemy_is_news_when_none_was_there_for_ten_seconds() {
    let (mut play, _) = play(Game::K1);
    let thing = placeable(&mut play, false, 3.0);
    wait(&mut play, 1);
    let first = somebody(&mut play, "first", 1, Vec3::new(-4.0, 0.0, 0.0));
    let told = wait(&mut play, 30);
    assert_eq!(told, [Notice::Lesson(Lesson(21)), Notice::Alert(Alert::EnemySighted)]);
    assert_eq!(target(&play), first);
    play.obey(Command::SetTarget(thing));
    somebody(&mut play, "second", 1, Vec3::new(4.0, 0.0, 0.0));
    assert_eq!(wait(&mut play, 30), []);
    assert_eq!(target(&play), thing, "the second one is no news");

    for id in [first, thing] {
        area::leave(&mut play.world, id);
    }
    let second = play.world.objects.by_tag(b"second")[0];
    area::leave(&mut play.world, second);
    wait(&mut play, 610);
    area::enter(&mut play.world, first, Arrival::Quiet);
    assert_eq!(wait(&mut play, 30).len(), 2);
}

fn swing(play: &mut Play, door: ObjectId, what: What) {
    let due = play.world.clock.now();
    play.world.events.post(Event { due, caller: ObjectId::INVALID, target: door, what });
    wait(play, 2);
}

#[test]
fn only_shut_doors_hide_things_and_a_hidden_target_stays_for_a_second() {
    let (mut play, _) = play(Game::K1);
    play.table("genericdoors", "2DA V2.0\n\nmodelname\n0 dor\n");
    play.table("placeables", "2DA V2.0\n\nmodelname\n0 plc\n");
    let meshes = [("dor0", ResType::DWK), ("dor1", ResType::DWK), ("dor2", ResType::DWK), ("plc", ResType::PWK)];
    for (name, kind) in meshes {
        play.content.insert(ResId::new(resref(name), kind), wall());
    }
    let door = door(&mut play, Vec3::new(4.0, 0.0, 0.0));
    let (near, far) = (placeable(&mut play, false, 2.0), placeable(&mut play, false, 8.0));
    let is_seen = |play: &Play| playing(play).nearby.iter().any(|thing| thing.object == far);
    assert!(!is_seen(&play));
    swing(&mut play, door, What::Open);
    play.obey(Command::SetTarget(far));
    assert!(is_seen(&play) && target(&play) == far, "past another box and an open door");
    swing(&mut play, door, What::Close);
    wait(&mut play, 55);
    assert!(!is_seen(&play) && target(&play) == far);
    wait(&mut play, 10);
    assert_eq!(target(&play), near);
}

#[test]
fn a_click_does_the_usual_thing_and_the_slots_offer_the_rest() {
    let (mut play, player) = play(Game::K1);
    let id = door(&mut play, Vec3::new(3.0, 0.0, 0.0));
    let offered = |play: &mut Play, id: ObjectId| {
        play.obey(Command::SetTarget(id));
        let target = playing(play).target.expect("a target");
        (target.usual, target.actions.map(|slot| slot.into_iter().map(|offer| offer.action).collect::<Vec<_>>()))
    };
    assert_eq!(offered(&mut play, id), (Some(PlayerAction::Open), [vec![], vec![], vec![]]));
    play.object(id).lock_mut().expect("a lock").locked = true;
    assert_eq!(offered(&mut play, id).1, [vec![PlayerAction::Bash], vec![], vec![]]);
    let sheet = &mut play.object(player).creature_mut().expect("a creature").sheet;
    sheet.skills = SkillRanks::new([0, 0, 0, 0, 0, 0, 1, 0]);
    assert_eq!(offered(&mut play, id).1, [vec![PlayerAction::Bash], vec![PlayerAction::Unlock], vec![]]);
    play.object(id).lock_mut().expect("a lock").key_required = true;
    play.object(id).plot = true;
    assert_eq!(offered(&mut play, id).1, [vec![], vec![], vec![]], "it takes the key");

    let chest = placeable(&mut play, true, 2.0);
    assert_eq!(offered(&mut play, chest), (Some(PlayerAction::Use), [vec![], vec![], vec![]]));
    play.object(chest).lock_mut().expect("a lock").locked = true;
    play.object(chest).lock_mut().expect("a lock").key_required = true;
    assert_eq!(offered(&mut play, chest).1, [vec![PlayerAction::Bash], vec![PlayerAction::Unlock], vec![]]);
    let computer = placeable(&mut play, false, 1.0);
    play.object(computer).lock_mut().expect("a lock").locked = true;
    assert_eq!(offered(&mut play, computer), (Some(PlayerAction::Use), [vec![PlayerAction::Bash], vec![], vec![]]));

    let friend = somebody(&mut play, "friend", 2, Vec3::new(1.0, 1.0, 0.0));
    let enemy = somebody(&mut play, "enemy", 1, Vec3::new(1.0, -1.0, 0.0));
    wait(&mut play, 30);
    assert_eq!(offered(&mut play, friend), (Some(PlayerAction::Talk), [vec![], vec![], vec![]]));
    assert_eq!(offered(&mut play, enemy).0, Some(PlayerAction::Attack));
    play.world.area.restricted = true;
    assert_eq!(offered(&mut play, enemy).0, None);
}

#[test]
fn a_companion_leaves_boxes_shut_while_the_player_lies_on_the_ground() {
    let (mut play, player) = play(Game::K1);
    let friend = somebody(&mut play, "friend", 0, Vec3::new(1.0, 0.0, 0.0));
    play.world.party.join(friend);
    let chest = placeable(&mut play, true, 2.0);
    play.object(chest).lock_mut().expect("a lock").locked = true;
    play.object(player).hit_points = 0;
    play.obey(Command::Lead { member: friend });
    play.obey(Command::SetTarget(chest));
    let target = playing(&play).target.expect("a target");
    assert_eq!((target.usual, target.actions[0][0].hindrance), (None, Some(Hindrance::PlayerFallen)));
    play.object(chest).talker.with_anybody = true;
    let target = playing(&play).target.expect("a target");
    assert_eq!((target.usual, target.actions[0][0].hindrance), (Some(PlayerAction::Use), None));
}

#[test]
fn a_lightsaber_opens_the_doors_of_k2() {
    let (mut play, player) = play(Game::K2);
    let id = door(&mut play, Vec3::new(3.0, 0.0, 0.0));
    for (hook, script) in [(Hook::Open, "open"), (Hook::Unlock, "unlock")] {
        play.script(script, nothing());
        play.hook(id, hook, script);
    }
    let lock = play.object(id).lock_mut().expect("a lock");
    (lock.locked, lock.key_required) = (true, true);
    play.uti("saber", 8, &[]);
    let saber = play.give(player, "saber", 1);
    play.put_on(player, saber, 4);
    play.obey(Command::SetTarget(id));
    let action = PlayerAction::CutOpen;
    let offers = playing(&play).target.expect("a target").actions;
    assert_eq!(offers.map(|slot| slot.len()), [1, 0, 0]);
    let mut runs = play.obey(Command::Act { action, target: id });
    (0..480).for_each(|_| runs.append(&mut play.step()));
    assert_eq!(runs, [ran("open", id), ran("unlock", id)]);
}

#[test]
fn a_noticed_mine_is_news_and_a_target() {
    let (mut play, player) = play(Game::K1);
    let trap = Trap { kind: Some(0), is_detectable: true, is_disarmable: true, ..Trap::default() };
    let part = Trigger { trap: Some(Box::new(trap)), ..Trigger::default() };
    let mine = play.place(Kind::Trigger(Box::new(part)), "mine", 4.0);
    play.object(mine).faction = 1;
    wait(&mut play, 1);
    assert_eq!(target(&play), ObjectId::INVALID, "nobody has noticed it");
    let part = play.object(mine).trigger_mut().expect("a trigger");
    part.trap.as_deref_mut().expect("a mine").noticed_by.push(player);
    assert_eq!(wait(&mut play, 2), [Notice::Alert(Alert::MineSighted)]);
    let actions =
        |play: &Play| playing(play).target.map(|target| (target.usual, target.actions.map(|slot| slot.len())));
    assert_eq!(actions(&play), Some((None, [0, 0, 0])), "it takes the skill to do something about it");
    let sheet = &mut play.object(player).creature_mut().expect("a creature").sheet;
    sheet.skills = SkillRanks::new([0, 1, 0, 0, 0, 0, 0, 0]);
    assert_eq!(actions(&play), Some((Some(PlayerAction::DisableMine), [1, 1, 0])));
    play.object(mine).faction = 0;
    assert_eq!(actions(&play), Some((Some(PlayerAction::RecoverMine), [0, 1, 0])), "one's own is only taken along");
}
