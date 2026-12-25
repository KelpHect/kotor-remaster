//! Experience and levels, and what changes the sheet of a creature.

use crate::common::{Code, Play};
use ke_formats::gff::Value;
use ke_formats::{Game, TwoDa};
use ke_frame::{Command, Gains, Notice, ObjectId, PartyCommand, RisingText};
use ke_game::faction::Factions;
use ke_game::object::{Creature, Hook, Kind, Object};
use ke_game::{Global, combat, growth, module, view};
use ke_rules::testing::sheet;
use ke_rules::{Alignment, ClassId};
use ke_script::Action;

/// Runs an action with these arguments on an object, after which one number is left.
fn ask(play: &mut Play, on: ObjectId, arguments: Code, action: Action) -> i32 {
    play.printed(on, arguments.call(action).call(Action::PrintInteger))[0].parse().expect("a number")
}

/// Brings a companion with this template along.
fn companion(play: &mut Play, number: i32, template: &str) -> ObjectId {
    let caller = play.world.party.player;
    let known = Code::new().string(template).int(number).call(Action::AddAvailableNPCByTemplate);
    play.printed(caller, known);
    let id = spawn(play, number);
    assert_eq!(ask(play, id, Code::new().object(0).int(number), Action::AddPartyMember), 1);
    id
}

fn spawn(play: &mut Play, number: i32) -> ObjectId {
    let caller = play.world.party.player;
    let place = Code::new().float(0.0).float(0.0).float(5.0).float(0.0).call(Action::Vector).call(Action::Location);
    play.answer(caller, place.int(number).call(Action::SpawnAvailableNPC))
}

fn object(play: &Play, id: ObjectId) -> &Object {
    play.world.objects.get(id).expect("it is there")
}

fn experience(play: &Play, id: ObjectId) -> u32 {
    object(play, id).creature().expect("a creature").sheet.experience
}

fn level(play: &Play, id: ObjectId) -> u8 {
    object(play, id).creature().expect("a creature").sheet.level()
}

fn alignment(play: &Play, id: ObjectId) -> i32 {
    object(play, id).creature().expect("a creature").sheet.alignment.value()
}

fn give_experience(play: &mut Play, amount: i32) {
    let hero = play.world.party.player;
    play.printed(hero, Code::new().int(amount).object(0).call(Action::GiveXPToCreature));
}

/// What the player hears once it is free.
fn gains(play: &mut Play) -> Gains {
    let summary = |play: &Play| view(&play.world, &play.content, &play.output).summary;
    let before = summary(play).number;
    let shown = (0..30).find_map(|_| {
        play.step();
        Some(summary(play)).filter(|summary| summary.number != before)
    });
    shown.map(|summary| summary.gains).unwrap_or_default()
}

/// A world with a hero of level 3 and the template of a fighter called `friend`.
fn play_with_hero(game: Game) -> (Play, ObjectId) {
    let mut play = Play::with_rules(game);
    play.utc("friend", &[], &[], &[]);
    let hero = play.hero();
    (play, hero)
}

#[test]
fn everybody_in_the_party_gets_a_share() {
    let (mut play, hero) = play_with_hero(Game::K1);
    let friends = [companion(&mut play, 0, "friend"), companion(&mut play, 1, "friend")];
    give_experience(&mut play, 101);
    assert_eq!([hero, friends[0], friends[1]].map(|id| experience(&play, id)), [101, 81, 0], "80 percent, and nothing");
    assert_eq!(play.world.party.experience, 101);
    let stranger = play.creature("stranger", 3.0);
    play.printed(stranger, Code::new().int(10).object(0).call(Action::GiveXPToCreature));
    assert_eq!([experience(&play, stranger), experience(&play, hero)], [0, 111], "whoever is named, the party gets it");
    assert_eq!(gains(&mut play).experience, 101, "but the player hears nothing of that");
    give_experience(&mut play, -5);
    play.printed(hero, Code::new().int(50).object(0).call(Action::SetXP));
    assert_eq!(ask(&mut play, hero, Code::new().object(0), Action::GetXP), 111, "nobody loses any");
}

#[test]
fn a_companion_catches_up_on_what_it_missed() {
    let (mut play, _) = play_with_hero(Game::K1);
    play.utc("veteran", &[], &[], &[("Experience", Value::U32(300))]);
    let first = companion(&mut play, 0, "friend");
    play.printed(first, Code::new().int(0).call(Action::RemovePartyMember));
    give_experience(&mut play, 1000);
    assert_eq!(experience(&play, first), 0, "it only stands there");
    assert_eq!(spawn(&mut play, 0), first);
    assert_eq!(experience(&play, first), 800);
    let veteran = companion(&mut play, 2, "veteran");
    assert_eq!(experience(&play, veteran), 800, "500 more than it had");
}

#[test]
fn a_level_fills_up_the_hit_points_and_the_module_hears_of_it() {
    let (mut play, hero) = play_with_hero(Game::K1);
    let module = play.world.module.object;
    play.script(
        "level",
        Code::new().call(Action::GetPCLevellingUp).call(Action::GetTag).call(Action::PrintString).end(),
    );
    play.hook(module, Hook::PlayerLevelUp, "level");
    give_experience(&mut play, 5999);
    assert!(!growth::can_level_up(&play.world, &play.content, hero) && !gains(&mut play).level_up);
    give_experience(&mut play, 1);
    assert!(growth::can_level_up(&play.world, &play.content, hero) && gains(&mut play).level_up);
    play.object(hero).hit_points = 0;
    assert!(!growth::can_level_up(&play.world, &play.content, hero), "the fallen learn nothing");
    play.object(hero).hit_points = 1;
    play.step_with(vec![Command::Party(PartyCommand::LevelUp(hero))]);
    assert_eq!(play.output.printed, ["player"]);
    let hero = object(&play, hero);
    assert_eq!((hero.hit_points, hero.max_hit_points), (40, 40), "ten for each level");
    let hero = hero.id();
    assert_eq!(level(&play, hero), 4);
    play.step_with(vec![Command::Party(PartyCommand::LevelUp(hero))]);
    assert_eq!((level(&play, hero), play.output.printed.len()), (4, 0), "it needs more experience for that");
}

#[test]
fn companions_can_take_their_levels_by_themselves() {
    let (mut play, _) = play_with_hero(Game::K1);
    let friend = companion(&mut play, 0, "friend");
    give_experience(&mut play, 1250);
    assert_eq!((experience(&play, friend), level(&play, friend)), (1000, 1));
    play.step_with(vec![Command::Party(PartyCommand::SetAutoLevelUp(true))]);
    assert_eq!(level(&play, friend), 2, "the levels that wait come at once");
    give_experience(&mut play, 2500);
    assert_eq!(level(&play, friend), 3);
}

#[test]
fn a_kill_is_worth_something_only_when_it_was_an_enemy() {
    let (mut play, hero) = play_with_hero(Game::K1);
    let table = "2DA V2.0\n\nlabel a b\n0 Player 100 10\n1 a 100 50\n2 b 100 100\n";
    play.world.factions = Factions::read(&TwoDa::read(table.as_bytes()).expect("a table"));
    let kill = |play: &mut Play, faction| {
        let victim = play.fighter("victim", 3.0);
        play.object(victim).creature_mut().expect("a creature").challenge_rating = 1.5;
        play.object(victim).faction = faction;
        play.act(|ctx| combat::kill(ctx, victim, hero));
        let rises = |notice: &Notice| matches!(notice, Notice::Rising { text: RisingText::Experience(75), .. });
        (experience(play, hero), play.output.notices.iter().any(rises))
    };
    assert_eq!([kill(&mut play, 1), kill(&mut play, 2)], [(0, false), (75, true)]);
    let friend = companion(&mut play, 0, "friend");
    play.object(friend).faction = 2;
    play.act(|ctx| combat::kill(ctx, friend, hero));
    assert_eq!(experience(&play, hero), 75);
}

#[test]
fn a_plot_brings_its_part_rounded_up() {
    let (mut play, hero) = play_with_hero(Game::K1);
    play.table("plot", "2DA V2.0\n\nlabel xp\n0 none 0\n1 some 125\n");
    let give = |play: &mut Play, plot, percentage| {
        play.printed(hero, Code::new().int(percentage).string(plot).call(Action::GivePlotXP));
        experience(play, hero)
    };
    assert_eq!([give(&mut play, "1", 50), give(&mut play, "0", 100), give(&mut play, "nobody", 100)], [63, 63, 63]);
    assert_eq!(gains(&mut play).experience, 63);
}

#[test]
fn a_second_class_comes_with_the_experience_for_it() {
    for (game, others) in [(Game::K1, 2400), (Game::K2, 0)] {
        let (mut play, hero) = play_with_hero(game);
        let friend = companion(&mut play, 0, "friend");
        play.object(hero).creature_mut().expect("a creature").membership.made_by_player = true;
        play.object(hero).creature_mut().expect("a creature").sheet.experience = 3000;
        let add = |play: &mut Play, id| play.printed(id, Code::new().object(0).int(3).call(Action::AddMultiClass));
        if game == Game::K1 {
            add(&mut play, hero);
            assert_eq!([experience(&play, hero), experience(&play, friend)], [6000, others], "3000 for the party");
            let sheet = &object(&play, hero).creature().expect("a creature").sheet;
            assert_eq!(sheet.classes.last().map(|entry| (entry.class, entry.level)), Some((ClassId(3), 0)));
        } else {
            add(&mut play, friend);
            assert_eq!(
                [experience(&play, hero), experience(&play, friend)],
                [3000, 1000],
                "it is for the companion alone"
            );
        }
    }
}

#[test]
fn an_alignment_goes_to_the_middle_and_no_farther() {
    let (mut play, hero) = play_with_hero(Game::K1);
    let mut shift = |from: i32, side: i32, amount: i32| {
        play.object(hero).creature_mut().expect("a creature").sheet.alignment = Alignment::new(from);
        play.printed(hero, Code::new().int(amount).int(side).object(0).call(Action::AdjustAlignment));
        alignment(&play, hero)
    };
    assert_eq!([shift(45, 1, 3), shift(45, 1, 9), shift(55, 1, 3), shift(55, 1, 9)], [48, 50, 52, 50]);
    assert_eq!([shift(95, 2, 9), shift(5, 3, 9), shift(50, 0, 9)], [100, 0, 50]);
    // All seven steps, those to the light and those to the dark on their own.
    let gains = gains(&mut play);
    assert_eq!((gains.light, gains.dark), (3 + 5 + 9, 3 + 5 + 9));
    let mut value = |value: i32| {
        play.printed(hero, Code::new().int(value).object(0).call(Action::SetGoodEvilValue));
        [Action::GetGoodEvilValue, Action::GetAlignmentGoodEvil]
            .map(|action| ask(&mut play, hero, Code::new().object(0), action))
    };
    assert_eq!([value(40), value(41), value(60), value(200)], [[40, 3], [41, 1], [60, 2], [100, 2]]);
    let module = play.world.module.object;
    assert_eq!(ask(&mut play, module, Code::new().object(0), Action::GetGoodEvilValue), -1);
}

#[test]
fn companions_of_the_second_game_follow_the_player() {
    let (mut play, hero) = play_with_hero(Game::K2);
    play.table("influence", "2DA V2.0\n\ntag BaseInfluence\n0 kreia 50\n1 atton 50\n");
    for name in ["G_PC_Align_Val", "G_PC_Light_Total", "G_PC_Dark_Total"] {
        play.world.globals.declare(name, Global::Number(if name == "G_PC_Align_Val" { 50 } else { 0 }));
    }
    for tag in ["atton", "kreia"] {
        play.utc(tag, &[], &[], &[("GoodEvil", Value::U8(30))]);
    }
    let (atton, kreia) = (companion(&mut play, 0, "atton"), companion(&mut play, 6, "kreia"));
    let maker = play.object(hero).creature_mut().expect("a creature");
    (maker.membership.made_by_player, maker.sheet.alignment) = (true, Alignment::NEUTRAL);
    let influence = |play: &mut Play| ask(play, hero, Code::new().int(0), Action::GetInfluence);
    let change = |play: &mut Play, action, value| {
        play.printed(hero, Code::new().int(value).int(0).call(action));
    };
    assert_eq!((influence(&mut play), alignment(&play, atton)), (50, 30), "the table says how it begins");
    change(&mut play, Action::ModifyInfluence, 60);
    assert_eq!((influence(&mut play), alignment(&play, atton)), (100, 30), "the player stands in the middle");
    let shift = |alone: i32| Code::new().int(alone).int(20).int(2).object(0).call_with(Action::AdjustAlignment, 4);
    play.printed(hero, shift(0));
    assert_eq!([hero, atton, kreia].map(|id| alignment(&play, id)), [70, 58, 30], "Kreia goes her own way");
    assert_eq!(play.world.globals.get("G_PC_Light_Total"), Some(&Global::Number(20)));
    play.printed(hero, shift(1));
    assert_eq!([hero, atton].map(|id| alignment(&play, id)), [90, 58], "nobody follows when the script says so");
    change(&mut play, Action::SetInfluence, -7);
    assert_eq!((influence(&mut play), alignment(&play, atton)), (0, 18), "it hates the player, who counts as 70");
    let gains = gains(&mut play);
    assert_eq!((gains.influence_gained, gains.influence_lost, gains.light), (vec![0], vec![0], 20));
}

#[test]
fn scripts_of_k2_know_the_player_from_the_start() {
    let mut play = Play::new(Game::K2);
    let names = ["G_PC_LEVEL", "G_PC_Align_Val"];
    names.iter().for_each(|name| play.world.globals.declare(name, Global::Number(0)));
    let mut hero = Creature { sheet: sheet(0, 4), ..Creature::default() };
    hero.sheet.alignment = Alignment::new(30);
    module::add_player(&mut play.world, Object::new(Kind::Creature(Box::new(hero)), "player"));
    assert_eq!(names.map(|name| play.world.globals.get(name)), [&Global::Number(4), &Global::Number(30)].map(Some));
}

#[test]
fn scripts_ask_about_a_sheet_and_change_it() {
    let (mut play, hero) = play_with_hero(Game::K2);
    let stranger = play.chest("chest", 4.0);
    let two = |first: i32| Code::new().object(0).int(first);
    let score =
        |play: &mut Play, id, ability| ask(play, id, Code::new().int(ability).object(0), Action::GetAbilityScore);
    assert_eq!([score(&mut play, hero, 2), score(&mut play, hero, 6), score(&mut play, stranger, 2)], [10, 0, 0]);
    let points = object(&play, hero).hit_points;
    play.printed(hero, Code::new().int(4).int(2).object(0).call(Action::AdjustCreatureAttributes));
    assert_eq!(ask(&mut play, hero, two(2), Action::GetAbilityModifier), 2);
    assert_eq!(object(&play, hero).hit_points, points + 6, "two more for each level");
    play.printed(hero, Code::new().int(5).int(6).object(0).call(Action::AdjustCreatureSkills));
    let skill = |play: &mut Play, id, skill| ask(play, id, Code::new().object(0).int(skill), Action::GetSkillRankBase);
    assert_eq!([skill(&mut play, hero, 6), skill(&mut play, hero, 9), skill(&mut play, stranger, 6)], [5, 0, -1]);
    assert_eq!(ask(&mut play, hero, two(6), Action::GetHasSkill), 1);
}

#[test]
fn the_player_reads_of_experience_levels_and_alignment() {
    let (mut play, hero) = play_with_hero(Game::K1);
    play.texts(&[
        (1438, "ready"),
        (1471, "<CUSTOM0> to <CUSTOM1>"),
        (41_921, "far"),
        (41_922, "on"),
        (41_923, "a bit"),
        (41_924, "the light"),
        (41_925, "the dark"),
        (42_438, "got <CUSTOM0>"),
    ]);
    give_experience(&mut play, 100);
    give_experience(&mut play, 6000);
    for (side, amount) in [(2, 12), (3, 5), (1, 3)] {
        play.printed(hero, Code::new().int(amount).int(side).object(0).call(Action::AdjustAlignment));
    }
    let menu = view(&play.world, &play.content, &play.output).menu;
    let lines: Vec<&str> = menu.notices.iter().map(|notice| notice.text.as_str()).collect();
    let expected = ["got 100", "ready", "got 6000", "far to the light", "on to the dark", "a bit to the dark"];
    assert_eq!(lines, expected, "the middle lies towards the dark here");
}
