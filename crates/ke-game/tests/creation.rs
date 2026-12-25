//! What scripts make out of templates, and how they change what somebody looks like.

mod common;

use common::{Code, Play, nothing, ran, resref};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{Game, ResId, ResType};
use ke_frame::ObjectId;
use ke_game::Global;
use ke_game::combat::kill;
use ke_game::module::{self, Stage};
use ke_game::object::{Creature, Hook, Kind, Object, by_rules};
use ke_math::Vec3;
use ke_rules::testing;
use ke_script::Action;

const CREATURE: i32 = 1;
const ITEM: i32 = 2;
const PLACEABLE: i32 = 64;

/// A world with a normal body, a huge and slow one, and a second one with the head of the first.
fn play(game: Game) -> Play {
    let mut play = Play::new(game);
    play.table("creaturespeed", "2DA V2.0\n\n2daname walkrate runrate\n0 PLAYER 2 4\n1 GIANT 1 1\n");
    let columns = "moverate perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk sizecategory \
                   modeltype normalhead backuphead";
    let (human, giant, other) = (
        "PLAYER 0.3 0.5 0.25 1.8 50 5 1.5 3 B 1 2",
        "GIANT 2 2 0.25 5 50 5 1.5 5 F 9 9",
        "PLAYER 0.3 0.5 0 1.8 50 5 1.5 3 B 1 3",
    );
    play.table("appearance", &format!("2DA V2.0\n\n{columns}\n0 {human}\n1 {giant}\n2 {other}\n"));
    play
}

fn template(play: &mut Play, name: &str, kind: ResType) {
    let mut fields = Struct::new(u32::MAX);
    fields.set("Tag", Value::String(name.as_bytes().to_vec()));
    fields.set("ScriptSpawn", Value::ResRef(b"spawn".to_vec()));
    let magic = kind.extension().expect("a known type").to_uppercase() + " ";
    let magic = magic.as_bytes().try_into().expect("four letters");
    play.content.add(ResId::new(resref(name), kind), Gff::new(magic, fields).write());
}

/// A place on the plain, with a direction in degrees.
fn place(x: f32, y: f32, facing: f32) -> Code {
    Code::new().float(facing).float(0.0).float(y).float(x).call(Action::Vector).call(Action::Location)
}

/// Lets a script make an object, and gives back which scripts have run on it or because of it.
fn create(play: &mut Play, kind: i32, template: &str, place: Code) -> (ObjectId, Vec<(String, ObjectId)>) {
    let make = Code::new().int(0).with_call(place).string(template).int(kind).call(Action::CreateObject);
    play.script("make", make.call(Action::PrintObject).end());
    let caller = play.world.module.object;
    let mut runs = play.run("make", caller);
    runs.retain(|(script, _)| script != "make");
    (ObjectId::new(u32::from_str_radix(&play.output.printed[0], 16).expect("a number")), runs)
}

fn object(play: &Play, id: ObjectId) -> &Object {
    play.world.objects.get(id).expect("it is there")
}

fn creature(play: &Play, id: ObjectId) -> &Creature {
    object(play, id).creature().expect("a creature")
}

/// Code that finds an object by its tag.
fn find(tag: &str) -> Code {
    Code::new().int(0).string(tag).call(Action::GetObjectByTag)
}

/// Runs a script of its own on an object.
fn run(play: &mut Play, on: ObjectId, code: Code) {
    play.script("order", code.end());
    play.run("order", on);
}

/// Puts a disguise on an object for so many seconds.
fn disguise(play: &mut Play, on: ObjectId, appearance: i32, seconds: f32) {
    let effect = Code::new().int(appearance).call(Action::EffectDisguise);
    let itself = Code::new().object(0);
    let put = Code::new().float(seconds).with_call(itself).with_call(effect).int(1).call(Action::ApplyEffectToObject);
    run(play, on, put);
}

#[test]
fn a_new_creature_stands_where_there_is_room() {
    let mut play = play(Game::K1);
    play.player(20.0);
    template(&mut play, "guard", ResType::UTC);
    play.script("spawn", nothing());
    play.script("enter", nothing());
    let area = play.world.area.object;
    play.hook(area, Hook::Enter, "enter");
    assert_eq!(play.step(), [ran("enter", area)], "it hears of the player");
    let (first, runs) = create(&mut play, CREATURE, "guard", place(3.0, 4.0, 90.0));
    assert_eq!(runs, [ran("spawn", first)], "but not of it");
    assert_eq!(object(&play, first).position(), Vec3::new(3.0, 4.0, 0.0));
    assert!(object(&play, first).orientation.y > 0.99 && object(&play, first).tag().as_bytes() == b"guard");
    let (second, _) = create(&mut play, CREATURE, "guard", place(3.0, 4.0, 90.0));
    let between = object(&play, second).position().distance(Vec3::new(3.0, 4.0, 0.0));
    assert!((0.9..3.0).contains(&between), "{between} m from the other one");
    let runs: Vec<_> = (0..120).flat_map(|_| play.step()).collect();
    assert_eq!(runs, []);
}

#[test]
fn a_script_makes_things_exactly_where_it_wants_them() {
    let mut play = play(Game::K1);
    template(&mut play, "box", ResType::UTP);
    template(&mut play, "sword", ResType::UTI);
    let (id, _) = create(&mut play, PLACEABLE, "box", place(1.0, 2.0, 180.0));
    let bearing = object(&play, id).placeable().expect("a placeable").bearing;
    assert_eq!(object(&play, id).position(), Vec3::new(1.0, 2.0, 0.0));
    assert!((bearing - std::f32::consts::FRAC_PI_2).abs() < 0.001, "it faces west at {bearing}");
    let (item, _) = create(&mut play, ITEM, "sword", place(1.0, 2.0, 0.0));
    assert!(play.world.objects.placed().contains(&item) && object(&play, item).item().is_some());
    assert_eq!(create(&mut play, CREATURE, "nobody", place(0.0, 0.0, 0.0)).0, ObjectId::INVALID);
    assert_eq!(create(&mut play, 8, "box", place(0.0, 0.0, 0.0)).0, ObjectId::INVALID, "doors can't be made");
}

#[test]
fn a_disguise_changes_size_and_speed_until_it_ends() {
    let mut play = play(Game::K1);
    let id = play.creature("spy", 0.0);
    let friend = play.creature("friend", 1.0);
    let looks = |play: &mut Play| {
        let size = play.printed(id, Code::new().object(0).call(Action::GetCreatureSize).call(Action::PrintInteger));
        let creature = creature(play, id);
        (creature.appearance, creature.own_appearance, creature.movement.speed, size[0].clone())
    };
    assert_eq!(looks(&mut play), (0, None, 0, "3".into()));
    disguise(&mut play, id, 1, 2.0);
    assert_eq!(looks(&mut play), (1, Some(0), 1, "5".into()));
    let between = object(&play, id).position().distance(object(&play, friend).position());
    assert!(between > 1.5, "the giant needs more room than {between} m");
    disguise(&mut play, id, 2, 1.0);
    assert_eq!(looks(&mut play), (2, Some(0), 0, "3".into()), "the second takes the place of the first");
    (0..70).for_each(|_| drop(play.step()));
    assert_eq!(looks(&mut play), (0, None, 0, "3".into()));
}

#[test]
fn a_body_that_will_vanish_keeps_its_disguise() {
    for (vanishes, left) in [(true, 1), (false, 0)] {
        let mut play = play(Game::K1);
        play.player(9.0);
        let id = play.creature("spy", 0.0);
        play.object(id).remains.destroyable = vanishes;
        disguise(&mut play, id, 1, 1.0);
        play.act(|ctx| kill(ctx, id, ObjectId::INVALID));
        (0..70).for_each(|_| drop(play.step()));
        assert_eq!(creature(&play, id).appearance, left);
        disguise(&mut play, id, 2, 1.0);
        assert_eq!(creature(&play, id).appearance, left, "and the dead put nothing on");
    }
}

#[test]
fn a_new_appearance_in_k2_lasts() {
    let mut play = play(Game::K2);
    let id = play.creature("sion", 0.0);
    let change = |appearance: i32| Code::new().int(appearance).object(0).call(Action::ChangeObjectAppearance);
    run(&mut play, id, change(1));
    assert_eq!((creature(&play, id).appearance, creature(&play, id).own_appearance), (1, None));
    disguise(&mut play, id, 0, 60.0);
    run(&mut play, id, change(2));
    assert_eq!(creature(&play, id).appearance, 0, "a disguise hides it");
}

#[test]
fn nobody_else_has_the_head_of_the_player() {
    let mut play = play(Game::K1);
    let [double, other] = [0, 1].map(|appearance| {
        let part = Creature { appearance, ..Creature::default() };
        play.place(Kind::Creature(Box::new(part)), if appearance == 0 { "double" } else { "other" }, 5.0)
    });
    let player = module::add_player(&mut play.world, Object::new(Kind::Creature(Box::default()), "player"));
    play.world.module.stage = Stage::Opening;
    for id in [double, other] {
        play.object(id).creature_mut().expect("a creature").routine.spawned = true;
    }
    play.step();
    let faces = [double, other, player].map(|id| creature(&play, id).face.is_second);
    assert_eq!(faces, [true, false, false]);

    let copy = |play: &mut Play, to: ObjectId, from: &str| {
        run(play, to, find(from).object(0).call(Action::DuplicateHeadAppearance));
        creature(play, to).face.head
    };
    assert_eq!(copy(&mut play, other, "player"), Some(1));
    assert_eq!(copy(&mut play, other, "double"), Some(2), "the head that it shows");
    assert_eq!(copy(&mut play, other, "nobody"), Some(2));
}

/// In the made-up table a level of the player gives half as many hit points again.
#[test]
fn a_creature_of_k2_comes_to_life_as_strong_as_the_player() {
    let mut play = play(Game::K2);
    play.add_rules();
    let player = play.player(20.0);
    let grown = |play: &mut Play, level: i8, set: u8| {
        play.world.globals.declare("G_PC_LEVEL", Global::Number(level));
        let mut part = Creature { sheet: testing::sheet(0, 4), ..Creature::default() };
        part.balance.set = set;
        let id = play.place(Kind::Creature(Box::new(part)), "guard", 0.0);
        let level = |play: &Play| by_rules(&play.world, &play.content, id, |it| it.level()).expect("rules");
        let before = level(play);
        play.step();
        let object = object(play, id);
        let part = object.creature().expect("a creature");
        (
            before,
            level(play),
            object.max_hit_points,
            object.hit_points,
            part.challenge_rating,
            part.balance.player_level,
        )
    };
    let (_, own_level, own, ..) = grown(&mut play, 10, 0);
    let (before, level, most, now, rating, noted) = grown(&mut play, 10, 1);
    assert_eq!((before, level), (own_level + 6, own_level + 6), "also before it comes to life");
    assert!(most > own && now == most, "{own} became {most}, and it has {now} of them");
    assert_eq!((rating, noted), (7.0, 10));
    play.world.globals.declare("G_PC_LEVEL", Global::Number(20));
    assert_eq!(by_rules(&play.world, &play.content, player, |it| it.level()), Some(0), "nobody of the party grows");
}
