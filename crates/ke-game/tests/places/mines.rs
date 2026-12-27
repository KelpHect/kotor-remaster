//! Mines: who sets them off, who notices them, and how they are laid and taken away.

use crate::common;
use crate::common::goods::property;
use crate::common::{Code, Play, begin, install, load, nothing, ran, resref};
use ke_formats::gff::Value;
use ke_formats::{Game, ResRef, TwoDa};
use ke_frame::{Command, ObjectId, PlayerAction, SoundEvent, StepInput};
use ke_game::ai::Senses;
use ke_game::animation::{self, Animation};
use ke_game::area::Destination;
use ke_game::door::{Door, Leaf};
use ke_game::faction::Factions;
use ke_game::object::{Hook, Kind, Object};
use ke_game::trap::{self, Trap};
use ke_game::trigger::{Around, Region, Trigger, jump, walk};
use ke_game::{Content, Happening, Output, Streams, World, combat, item, module, snapshot, step, view};
use ke_math::Vec3;
use ke_rules::{FeatId, SkillRanks, testing};
use ke_script::Action;

/// The enemies of the player, and his friends.
const HOSTILE: i32 = 1;
const FRIENDLY: i32 = 2;

/// The player at x = 0 with these ranks in demolitions and awareness, and the texts that he may read.
fn play(game: Game, demolitions: i8, awareness: i8) -> (Play, ObjectId) {
    let mut play = Play::new(game);
    play.add_rules();
    play.table("creaturespeed", "2DA V2.0\n\n2daname walkrate runrate\n0 PLAYER 2 4\n");
    let columns = "moverate perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk";
    play.table("appearance", &format!("2DA V2.0\n\n{columns}\n0 PLAYER 0.3 0.5 0.25 1.8 50 5 1.5\n"));
    let factions = "2DA V2.0\n\nlabel hostile friendly\n0 Player 0 100\n1 Hostile 100 0\n2 Friendly 0 100\n";
    play.world.factions = Factions::read(&TwoDa::read(factions.as_bytes()).expect("a table"));
    play.texts(&[
        (324, "Demolitions"),
        (1392, "Success"),
        (1393, "Failure"),
        (1408, "<CUSTOM1>: <CUSTOM2>, <CUSTOM4> <CUSTOM5> <CUSTOM6> <CUSTOM7> = <CUSTOM3> of <CUSTOM8>"),
        (1461, "Boom"),
        (1519, "Too hard"),
        (1529, "Disabling"),
        (1531, "Recovering"),
        (42_123, "<CUSTOM1> = <CUSTOM2> + <CUSTOM3>"),
        (42_132, "Mine: <CUSTOM2> of <CUSTOM3>"),
    ]);
    let player = play.player(0.0);
    learn(&mut play, player, demolitions, awareness);
    (play, player)
}

fn learn(play: &mut Play, id: ObjectId, demolitions: i8, awareness: i8) {
    let sheet = &mut play.object(id).creature_mut().expect("a creature").sheet;
    *sheet = testing::sheet(0, 1);
    sheet.skills = SkillRanks::new([0, demolitions, 0, awareness, 0, 0, 0, 0]);
}

/// A mine of the enemies, which is as hard to notice and to make harmless as it is told, and runs a script for everything
/// that it hears of.
fn mine(play: &mut Play, x: f32, detect_dc: i32, disarm_dc: i32) -> ObjectId {
    let trap = Trap {
        kind: Some(0),
        is_detectable: true,
        is_disarmable: true,
        is_one_shot: true,
        detect_dc,
        disarm_dc,
        ..Trap::default()
    };
    let part = Trigger { trap: Some(Box::new(trap)), ..Trigger::default() };
    let id = play.place(Kind::Trigger(Box::new(part)), "mine", x);
    play.object(id).faction = HOSTILE;
    for (hook, script) in [(Hook::MineTriggered, "bursts"), (Hook::Enter, "entered"), (Hook::Disarm, "harmless")] {
        play.script(script, nothing());
        play.hook(id, hook, script);
    }
    let corners = [(-2.0, 2.0), (-2.0, -2.0), (2.0, -2.0), (2.0, 2.0)];
    let outline = corners.map(|(across, up)| Vec3::new(x + across, up, 0.0)).to_vec();
    let around = Some(Around { center: Vec3::X * x, radius: 1.5 });
    play.world.area.regions.push(Region { around, ..Region::new(id, outline) });
    id
}

fn trap(play: &mut Play, mine: ObjectId) -> &mut Trap {
    play.object(mine).trigger_mut().expect("a trigger").trap.as_deref_mut().expect("a mine")
}

fn is_there(play: &Play, id: ObjectId) -> bool {
    play.world.objects.contains(id)
}

fn lines(play: &Play) -> Vec<String> {
    play.world.messages.view().into_iter().map(|notice| notice.text).collect()
}

/// Lets a creature walk there within a step, and gives back which scripts ran.
fn go(play: &mut Play, id: ObjectId, x: f32) -> Vec<(String, ObjectId)> {
    walk(&mut play.world, id, Vec3::X * x);
    play.step()
}

/// Lets a tenth of a second go by, after which everybody who stands still looks for mines.
fn look(play: &mut Play) {
    (0..6).for_each(|_| drop(play.step()));
}

/// The player tells the leader to do something with a mine. Gives back after how many steps something runs, and what.
fn order(play: &mut Play, action: PlayerAction, mine: ObjectId) -> (u32, Vec<(String, ObjectId)>) {
    assert_eq!(play.obey(Command::Act { action, target: mine }), []);
    play.until_something_runs()
}

#[test]
fn a_mine_goes_off_once_for_its_enemies_and_for_nobody_else() {
    let (mut play, player) = play(Game::K1, 0, 0);
    let mine = mine(&mut play, 10.0, 100, 100);
    let guard = play.creature("guard", 20.0);
    play.object(guard).faction = HOSTILE;
    assert_eq!(go(&mut play, guard, 10.0), [], "its own side");
    assert_eq!(go(&mut play, player, 8.4), [], "inside of its outline, but not near enough");
    assert_eq!(go(&mut play, player, 8.6), [ran("bursts", mine), ran("entered", mine)]);
    assert!(!is_there(&play, mine) && play.world.area.region(mine).is_none());
    assert_eq!(lines(&play), ["Boom"]);
}

#[test]
fn a_mine_that_works_more_than_once_stays() {
    let (mut play, player) = play(Game::K1, 0, 0);
    let mine = mine(&mut play, 10.0, 100, 100);
    trap(&mut play, mine).is_one_shot = false;
    let bursts = [ran("bursts", mine), ran("entered", mine)];
    for (x, runs) in [(10.0, bursts.as_slice()), (5.0, &[]), (10.0, &bursts)] {
        assert_eq!(go(&mut play, player, x), runs);
    }
}

#[test]
fn whoever_laid_a_mine_knows_his_enemies() {
    let (mut play, player) = play(Game::K1, 0, 0);
    let mine = mine(&mut play, 10.0, 100, 100);
    let friend = play.creature("friend", 30.0);
    play.object(friend).faction = FRIENDLY;
    trap(&mut play, mine).creator = friend;
    assert_eq!(go(&mut play, player, 10.0), []);
    go(&mut play, player, 0.0);
    // When he is gone, the mine itself decides.
    trap(&mut play, mine).creator = ObjectId::new(0x1234);
    assert_eq!(go(&mut play, player, 10.0).len(), 2);
}

#[test]
fn a_mine_lets_the_one_with_its_key_pass() {
    let (mut play, player) = play(Game::K1, 0, 0);
    let mine = mine(&mut play, 10.0, 100, 100);
    (trap(&mut play, mine).key, trap(&mut play, mine).uses_up_key) = ("passkey".into(), true);
    let key = play.world.add(Object::new(Kind::Item(Box::default()), "passkey"));
    item::hand_over(&mut play.world, &play.content, key, ObjectId::INVALID, player, false).expect("he takes it");
    play.script(
        "harmless",
        Code::new().call(Action::GetLastDisarmed).call(Action::GetTag).call(Action::PrintString).end(),
    );
    assert_eq!(go(&mut play, player, 10.0), [ran("harmless", mine)]);
    assert_eq!(play.output.printed, ["player"]);
    assert!(!is_there(&play, mine) && !is_there(&play, key));
}

#[test]
fn what_one_of_the_party_notices_all_of_them_know() {
    let (mut play, player) = play(Game::K1, 0, 9);
    let companion = play.creature("companion", 0.0);
    play.world.party.join(companion);
    let stranger = play.creature("stranger", 0.0);
    learn(&mut play, stranger, 0, 9);
    // Somebody who stands still rolls 11 to 20, and sees 20 metres far.
    let (near, far) = (mine(&mut play, 21.4, 20, 100), mine(&mut play, 21.6, 20, 100));
    look(&mut play);
    assert_eq!(trap(&mut play, near).noticed_by, [player, companion, stranger]);
    assert_eq!(trap(&mut play, far).noticed_by, []);
    assert!(lines(&play)[0].starts_with("Mine: ") && lines(&play).len() == 2, "{:?}", lines(&play));
    play.step();
    let looks = [near, far].map(|mine| play.object(mine).animation.wanted());
    assert_eq!(looks, [Animation::MINE_FOUND, Animation::MINE_HIDDEN]);
    // Nobody hears of it twice.
    (0..60).for_each(|_| drop(play.step()));
    assert_eq!(lines(&play).len(), 2);
}

#[test]
fn whoever_moves_sees_only_what_is_near_and_not_all_the_time() {
    let (mut play, player) = play(Game::K1, 0, 19);
    let (near, far) = (mine(&mut play, 4.4, 20, 100), mine(&mut play, 4.6, 20, 100));
    let mut steps = 0;
    while trap(&mut play, near).noticed_by.is_empty() {
        play.act(|ctx| animation::set(ctx.world, ctx.content, player, Animation::WALK, 1.0));
        play.step();
        steps += 1;
        assert!(steps < 1000);
    }
    assert_eq!(steps, 180, "every three seconds");
    assert!(trap(&mut play, far).noticed_by.is_empty());
}

#[test]
fn a_marked_mine_is_seen_by_everybody_and_one_that_hides_too_well_by_nobody() {
    let (mut play, player) = play(Game::K1, 0, 0);
    let [marked, hidden, own] = [3.0, 6.0, 9.0].map(|x| mine(&mut play, x, 100, 100));
    trap(&mut play, marked).is_flagged = true;
    trap(&mut play, hidden).detect_dc = 1;
    trap(&mut play, hidden).is_detectable = false;
    trap(&mut play, own).detect_dc = 1;
    play.object(own).faction = FRIENDLY;
    look(&mut play);
    play.step();
    assert_eq!([marked, hidden, own].map(|id| trap(&mut play, id).is_noticed_by(player)), [true, false, false]);
    let looks = [marked, hidden, own].map(|id| play.object(id).animation.wanted());
    assert_eq!(looks, [Animation::MINE_FOUND, Animation::MINE_HIDDEN, Animation::MINE_FOUND], "friends hide nothing");
    assert_eq!(lines(&play), Vec::<String>::new());
}

#[test]
fn the_leader_makes_a_mine_harmless() {
    let (mut play, _) = play(Game::K1, 5, 0);
    let mine = mine(&mut play, 2.0, 100, 25);
    let (steps, runs) = order(&mut play, PlayerAction::DisableMine, mine);
    assert_eq!(runs, [ran("harmless", mine)]);
    assert!((270..275).contains(&steps), "he kneels for four and a half seconds, not {steps} steps");
    assert!(!is_there(&play, mine));
    assert_eq!(lines(&play), ["Disabling: Success, 20 + Demolitions 5 = 25 of 25"]);
    // It is folded up, which is still to be seen for half a second, and then it is gone.
    let is_seen = |play: &Play| snapshot(&play.world, &play.content).instances.iter().any(|it| it.object == mine);
    assert!(is_seen(&play));
    (0..31).for_each(|_| drop(play.step()));
    assert!(!is_seen(&play));
}

#[test]
fn the_leader_goes_to_a_mine_first() {
    let (mut play, player) = play(Game::K1, 5, 0);
    let mine = mine(&mut play, 12.0, 100, 25);
    let (steps, runs) = order(&mut play, PlayerAction::DisableMine, mine);
    assert_eq!(runs, [ran("harmless", mine)]);
    let x = play.object(player).position().x;
    // Its edge is at 10.5. He stops within the reach of his arms.
    assert!((9.0..10.5).contains(&x) && steps > 270, "at {x} after {steps} steps");
}

/// Which scripts of a mine run while somebody with rank 5 works on it. Out of a fight he gets a 20, which makes 25 in all.
fn tried(game: Game, action: PlayerAction, difficulty: i32) -> (Play, Vec<String>) {
    let (mut play, _) = play(game, 5, 0);
    let mine = mine(&mut play, 2.0, 100, difficulty);
    play.obey(Command::Act { action, target: mine });
    let runs = (0..280).flat_map(|_| play.step()).map(|(script, _)| script).collect();
    (play, runs)
}

#[test]
fn a_mine_that_is_much_too_hard_goes_off() {
    let (bursts, nothing): (&[&str], &[&str]) = (&["bursts", "entered"], &[]);
    for (action, difficulty, expected) in [
        (PlayerAction::DisableMine, 26, nothing),
        (PlayerAction::DisableMine, 35, nothing),
        (PlayerAction::DisableMine, 36, bursts),
        // To take it along is harder by ten, and less has to go wrong.
        (PlayerAction::RecoverMine, 16, nothing),
        (PlayerAction::RecoverMine, 20, nothing),
        (PlayerAction::RecoverMine, 21, bursts),
    ] {
        let (play, runs) = tried(Game::K1, action, difficulty);
        assert_eq!(runs, expected, "{action:?} at {difficulty}");
        assert!(lines(&play)[0].contains("Failure"), "{action:?} at {difficulty}: {:?}", lines(&play));
    }
}

#[test]
fn nobody_can_make_the_worst_mines_harmless() {
    for (game, difficulty, works) in
        [(Game::K1, 35, true), (Game::K1, 36, false), (Game::K2, 65, true), (Game::K2, 66, false)]
    {
        let (mut play, player) = play(game, 60, 0);
        let mine = mine(&mut play, 2.0, 100, difficulty);
        play.obey(Command::Act { action: PlayerAction::DisableMine, target: mine });
        (0..280).for_each(|_| drop(play.step()));
        assert_eq!(!is_there(&play, mine), works, "{game:?} at {difficulty}");
        assert!(is_there(&play, player));
    }
}

#[test]
fn whoever_takes_a_mine_along_can_lay_it_himself() {
    let (mut play, player) = play(Game::K1, 5, 0);
    play.uti("mine_kit", common::goods::MEDPAC, &[]);
    let mine = mine(&mut play, 2.0, 100, 15);
    play.obey(Command::Act { action: PlayerAction::RecoverMine, target: mine });
    let runs: Vec<_> = (0..280).flat_map(|_| play.step()).collect();
    assert_eq!(runs, [], "it doesn't hear of it");
    assert!(!is_there(&play, mine) && lines(&play)[0].starts_with("Recovering: Success"));
    assert_eq!(item::count_of(&play.world, player, resref("mine_kit")), 1);
}

#[test]
fn nobody_works_on_mines_who_knows_nothing_of_them() {
    let (mut play, player) = play(Game::K1, 0, 0);
    let mine = mine(&mut play, 2.0, 100, 1);
    let can = |play: &Play| {
        let (world, content) = (&play.world, &play.content);
        [trap::can_disable(world, content, player, mine), trap::can_recover(world, content, player, mine)]
    };
    assert_eq!(can(&play), [false; 2]);
    play.obey(Command::Act { action: PlayerAction::DisableMine, target: mine });
    (0..300).for_each(|_| drop(play.step()));
    assert!(is_there(&play, mine));
    learn(&mut play, player, 1, 0);
    assert_eq!(can(&play), [true; 2]);
    trap(&mut play, mine).is_disarmable = false;
    assert_eq!(can(&play), [false, true]);
}

#[test]
fn a_burst_is_seen_and_heard() {
    let (mut play, player) = play(Game::K1, 0, 0);
    let mine = mine(&mut play, 10.0, 100, 100);
    go(&mut play, player, 9.0);
    let is_burst = |event: &SoundEvent| matches!(event, SoundEvent::Play(sound) if sound.name == resref("mine_sound"));
    assert_eq!(play.output.sounds.iter().filter(|event| is_burst(event)).count(), 1);
    let instance =
        |play: &Play| snapshot(&play.world, &play.content).instances.into_iter().find(|it| it.object == mine);
    assert_eq!(instance(&play).expect("it bursts").model, resref("v_mine"));
    (0..31).for_each(|_| drop(play.step()));
    assert_eq!(instance(&play), None);
}

/// Runs a script on the player, and gives back what it printed.
fn say(play: &mut Play, code: Code) -> Vec<String> {
    let player = play.world.party.player;
    play.printed(player, code)
}

/// The code that finds the only mine.
fn the_mine() -> Code {
    Code::new().int(0).string("mine").call(Action::GetObjectByTag)
}

#[test]
fn scripts_read_and_change_mines() {
    let (mut play, player) = play(Game::K1, 0, 0);
    let mine = mine(&mut play, 25.0, 17, 23);
    (trap(&mut play, mine).creator, trap(&mut play, mine).key) = (player, "passkey".into());
    for (action, answer) in [
        (Action::GetIsTrapped, 1),
        (Action::GetTrapDisarmable, 1),
        (Action::GetTrapDetectable, 1),
        (Action::GetTrapFlagged, 0),
        (Action::GetTrapOneShot, 1),
        (Action::GetTrapBaseType, 0),
        (Action::GetTrapDetectDC, 17),
        (Action::GetTrapDisarmDC, 23),
    ] {
        assert_eq!(
            say(&mut play, the_mine().call(action).call(Action::PrintInteger)),
            [answer.to_string()],
            "{action:?}"
        );
        let other = Code::new().object(0).call(action).call(Action::PrintInteger);
        let nothing = if action == Action::GetTrapBaseType { "-1" } else { "0" };
        assert_eq!(say(&mut play, other), [nothing], "{action:?} of a creature");
    }
    assert_eq!(say(&mut play, the_mine().call(Action::GetTrapKeyTag).call(Action::PrintString)), ["passkey"]);
    let creator = the_mine().call(Action::GetTrapCreator).call(Action::GetTag).call(Action::PrintString);
    assert_eq!(say(&mut play, creator), ["player"]);

    let nearest = |noticed: i32| {
        let code = Code::new().int(noticed).object(0).call(Action::GetNearestTrapToObject);
        code.call(Action::GetTag).call(Action::PrintString)
    };
    assert_eq!([0, 1].map(|noticed| say(&mut play, nearest(noticed))), [["mine"], [""]]);
    let notice = Code::new().object(0).with_call(the_mine()).call(Action::SetTrapDetectedBy).call(Action::PrintInteger);
    assert_eq!(say(&mut play, notice), ["1"]);
    let known = Code::new().object(0).with_call(the_mine()).call(Action::GetTrapDetectedBy).call(Action::PrintInteger);
    assert_eq!((say(&mut play, known), say(&mut play, nearest(1))), (vec!["1".to_owned()], vec!["mine".to_owned()]));

    play.script("disable", the_mine().call(Action::SetTrapDisabled).end());
    assert!(play.run("disable", player).contains(&ran("harmless", mine)));
    play.step();
    assert!(!is_there(&play, mine));
}

#[test]
fn a_laid_mine_is_as_good_as_its_maker_and_never_hurts_his_friends() {
    let (mut play, player) = play(Game::K1, 5, 0);
    play.script("goes_off", nothing());
    let mut lay = |x: f32| {
        let mut mine = None;
        play.act(|ctx| mine = trap::lay(ctx, 0, player, Vec3::X * x, 25));
        mine
    };
    let mine = lay(10.0).expect("there is room for it");
    let others = (1..15).map(|number| lay(10.0 + 10.0 * number as f32)).filter(Option::is_some).count();
    assert_eq!((others, lay(500.0)), (14, None), "fifteen are enough");

    let laid = trap::of(&play.world, mine).expect("a mine").clone();
    assert_eq!((laid.detect_dc, laid.disarm_dc, laid.creator), (45, 37, player), "the table adds 20 and 12");
    let outline = play.world.area.region(mine).expect("some ground").outline.clone();
    assert_eq!((outline[0], outline[2]), (Vec3::new(8.0, 2.0, 0.0), Vec3::new(12.0, -2.0, 0.0)));
    assert_eq!(go(&mut play, player, 10.0), []);
    let guard = play.creature("guard", 5.0);
    play.object(guard).faction = HOSTILE;
    assert_eq!(go(&mut play, guard, 10.0), [ran("goes_off", mine)]);
}

/// The player with this rank in demolitions lays the mine that he carries, in a fight or not. Gives back the mine, if it lies
/// then, whether he still carries one, and what the player reads.
fn laid(demolitions: i8, fights: bool, seed: u32) -> (Option<Trap>, bool, Vec<String>) {
    let (mut play, player) = play(Game::K1, demolitions, 0);
    play.texts(&[
        (324, "Demolitions"),
        (1392, "Success"),
        (1393, "Failure"),
        (1408, "<CUSTOM2> <CUSTOM3>"),
        (1530, ""),
    ]);
    play.world.random = Streams::new(seed);
    play.uti("kit", common::goods::MEDPAC, &[("PropertiesList", Value::List(vec![property(46, 0, 0, 0)]))]);
    let kit = play.give(player, "kit", 1);
    if fights {
        let foe = play.fighter("foe", 2.0);
        play.object(foe).faction = HOSTILE;
        for id in [player, foe] {
            play.object(id).hit_points = 500;
            play.object(id).creature_mut().expect("a creature").routine.senses = Senses::new(20.0, 20.0);
        }
        // They have to notice each other first.
        (0..300).for_each(|_| drop(play.step()));
        play.act(|ctx| combat::order_attack(ctx, player, combat::Assault::on(foe)));
        (0..3).for_each(|_| drop(play.step()));
    }
    play.obey(Command::Act { action: PlayerAction::Item(kit), target: player });
    let find =
        |play: &Play| play.world.area.regions.iter().find_map(|region| trap::of(&play.world, region.object).cloned());
    let told = |play: &Play| {
        let is_test = |line: &String| line.starts_with("Success") || line.starts_with("Failure");
        lines(play).into_iter().filter(is_test).collect::<Vec<_>>()
    };
    let steps = (1..600).find(|_| {
        play.step();
        !told(&play).is_empty()
    });
    let steps = steps.unwrap_or(600);
    assert!(
        steps >= 120 && (fights || steps < 125 || demolitions == 0),
        "he kneels for two seconds, not {steps} steps"
    );
    let lines = told(&play);
    (find(&play), is_there(&play, kit), lines)
}

#[test]
fn whoever_knows_mines_lays_the_one_that_he_carries() {
    // It takes 15. He gets a 20 when nobody troubles him, and is better by two from rank five on.
    let (mine, has_kit, lines) = laid(5, false, 1);
    let mine = mine.expect("it lies");
    assert_eq!((mine.detect_dc, mine.disarm_dc, mine.is_of_party, has_kit), (47, 39, true, false));
    assert_eq!(lines, ["Success 27"]);
    assert_eq!(laid(4, false, 1).0.expect("it lies").detect_dc, 44);
    let (mine, has_kit, lines) = laid(0, false, 1);
    assert_eq!((mine, has_kit, lines), (None, true, vec![]), "he knows nothing of mines");
}

#[test]
fn in_a_fight_a_mine_can_go_wrong() {
    let results: Vec<_> = (1..40).map(|seed| laid(1, true, seed)).collect();
    for (mine, has_kit, lines) in &results {
        let total: i32 = lines[0].rsplit(' ').next().expect("a number").parse().expect("a number");
        assert!((2..=21).contains(&total));
        // A very bad roll does it as well.
        let fails = (5..15).contains(&total);
        assert_eq!((mine.is_some(), *has_kit), (!fails, fails), "{lines:?}");
        assert_eq!(lines[0].starts_with("Success"), total >= 15);
    }
    let failed = results.iter().filter(|(mine, ..)| mine.is_none()).count();
    assert!((5..35).contains(&failed), "{failed} of 39 failed");
}

#[test]
fn in_k2_the_game_makes_mines_harder_to_lay_and_the_module_hears_of_it() {
    // It takes 15 on its own, and he gets a 20, but nothing on top of his rank.
    let laid = |rank: i8, difficulty: u8, others: usize| {
        let (mut play, player) = play(Game::K2, rank, 0);
        play.world.combat.difficulty = difficulty;
        play.uti("kit", common::goods::MEDPAC, &[("PropertiesList", Value::List(vec![property(46, 0, 0, 0)]))]);
        let kit = play.give(player, "kit", 2);
        for _ in 0..others {
            play.act(|ctx| {
                trap::lay(ctx, 0, player, Vec3::new(50.0, 0.0, 0.0), 30);
            });
        }
        play.obey(Command::Act { action: PlayerAction::Item(kit), target: player });
        let is_told = !play.output.notices.is_empty();
        (0..200).for_each(|_| drop(play.step()));
        let new = play.world.area.regions.iter().filter_map(|region| trap::of(&play.world, region.object)).nth(others);
        (new.map(|mine| mine.detect_dc), play.world.module.news.lost == kit, is_told)
    };
    assert_eq!(laid(5, 1, 0), (Some(45), true, false));
    assert_eq!(laid(1, 2, 0), (Some(41), true, false));
    assert!(!laid(5, 1, 14).2);
    assert_eq!(laid(5, 1, 15), (None, false, true), "a box says that there are too many");
}

#[test]
fn in_k2_a_mine_breaks_the_lock_of_a_door() {
    let opened = |difficulty: u8, is_blast_proof: bool| {
        let (mut play, player) = play(Game::K2, 6, 0);
        play.uti("kit", common::goods::GLOVES, &[("PropertiesList", Value::List(vec![property(46, 4, 0, 0)]))]);
        let kit = play.give(player, "kit", 1);
        let mut door = Door::default();
        // Nobody could pick it.
        (door.lock.locked, door.lock.key_required, door.lock.is_blast_proof) = (true, true, is_blast_proof);
        (door.lock.step, door.lock.open_dc) = (4, difficulty);
        let door = play.place(Kind::Door(Box::new(door)), "door", 2.0);
        play.object(door).plot = true;
        play.script("unlocked", nothing());
        play.hook(door, Hook::Unlock, "unlocked");
        play.step();
        let offers =
            view(&play.world, &play.content, &play.output).playing.target.map(|target| target.actions[2].len());
        play.obey(Command::Act { action: PlayerAction::Item(kit), target: door });
        let runs: Vec<_> = (0..8 * 60).flat_map(|_| play.step()).collect();
        assert_eq!((play.world.objects.contains(kit), mines_in(&play.world).len()), (false, 0));
        let is_open = play.object(door).door().expect("a door").goal() != Leaf::Closed;
        (offers, is_open, runs == [ran("unlocked", door)])
    };
    // 20, half of his rank, and 3 for the strength of the mine.
    assert_eq!(opened(26, false), (Some(1), true, true));
    assert_eq!(opened(27, false), (Some(1), false, false));
    assert_eq!(opened(27, true).0, Some(0));
}

#[test]
fn the_party_takes_its_own_mines_away_without_a_roll() {
    let (mut play, player) = play(Game::K1, 1, 0);
    let mine = mine(&mut play, 2.0, 100, 100);
    trap(&mut play, mine).creator = player;
    let (_, runs) = order(&mut play, PlayerAction::DisableMine, mine);
    assert_eq!(runs, [ran("harmless", mine)]);
    assert!(lines(&play)[0].contains("Success"));
}

#[test]
fn in_k2_a_hard_game_makes_mines_harder() {
    let (mut play, _) = play(Game::K2, 0, 0);
    mine(&mut play, 25.0, 3, 23);
    let mut difficulties = |game: u8| {
        play.world.combat.difficulty = game;
        [Action::GetTrapDetectDC, Action::GetTrapDisarmDC]
            .map(|action| say(&mut play, the_mine().call(action).call(Action::PrintInteger))[0].clone())
    };
    assert_eq!([0, 1, 2].map(&mut difficulties), [["1", "18"], ["3", "23"], ["8", "28"]]);
}

#[test]
fn some_of_k2_step_over_mines() {
    let (mine_immunity, point_guard) = (FeatId(238), FeatId(239));
    for (feats, who, goes_off) in [
        ([None, None], "player", true),
        ([Some(mine_immunity), None], "player", false),
        ([Some(mine_immunity), None], "companion", true),
        ([Some(point_guard), None], "companion", false),
        ([None, Some(point_guard)], "player", true),
        ([None, Some(mine_immunity)], "companion", false),
    ] {
        let (mut play, player) = play(Game::K2, 0, 0);
        let companion = play.creature("companion", 0.0);
        learn(&mut play, companion, 0, 0);
        play.world.party.join(companion);
        for (id, feat) in [player, companion].into_iter().zip(feats) {
            play.object(id).creature_mut().expect("a creature").sheet.feats.extend(feat);
        }
        let mine = mine(&mut play, 10.0, 100, 100);
        let walker = if who == "player" { player } else { companion };
        assert_eq!(!go(&mut play, walker, 10.0).is_empty(), goes_off, "{feats:?}, {who}");
        assert_eq!(!is_there(&play, mine), goes_off);
    }
}

#[test]
fn scripts_of_k2_lay_mines_and_let_them_burst() {
    let (mut play, player) = play(Game::K2, 7, 0);
    play.script("goes_off", nothing());
    let place = Code::new().float(0.0).float(0.0).float(0.0).float(30.0).call(Action::Vector).call(Action::Location);
    let code = Code::new().object(1).int(5).int(6).with_call(place).int(0).call(Action::SpawnMine);
    say(&mut play, code);
    let mine = play.world.area.regions[0].object;
    let laid = trap::of(&play.world, mine).expect("a mine").clone();
    assert_eq!((laid.detect_dc, laid.disarm_dc, laid.creator_skill), (26, 17, 0));
    assert_eq!(play.object(mine).faction, HOSTILE, "nobody's mine is an enemy");
    let nearest = || Code::new().int(0).object(0).call(Action::GetNearestTrapToObject);
    let skill = nearest().call(Action::GetOwnerDemolitionsSkill).call(Action::PrintInteger);
    assert_eq!(say(&mut play, skill), ["0"]);
    say(&mut play, nearest().call(Action::DetonateMine));
    assert!(!is_there(&play, mine) && is_there(&play, player));
    let is_burst = |event: &SoundEvent| matches!(event, SoundEvent::Play(sound) if sound.name == resref("mine_sound"));
    assert!(play.output.sounds.iter().any(is_burst));
}

#[test]
fn in_k2_the_party_learns_from_the_mines_that_it_takes_away() {
    let experience = |action: PlayerAction, difficulty: i32, is_own: bool| {
        let (mut play, player) = play(Game::K2, 9, 0);
        play.uti("mine_kit", common::goods::MEDPAC, &[]);
        let mine = mine(&mut play, 2.0, 100, difficulty);
        if is_own {
            trap(&mut play, mine).creator = player;
        }
        play.obey(Command::Act { action, target: mine });
        (0..280).for_each(|_| drop(play.step()));
        assert!(!is_there(&play, mine));
        play.object(player).creature_mut().expect("a creature").sheet.experience
    };
    // Ten points for each level, and half as many more from a difficulty of 20 above the level on.
    assert_eq!([20, 21].map(|difficulty| experience(PlayerAction::DisableMine, difficulty, false)), [10, 15]);
    assert_eq!([10, 11].map(|difficulty| experience(PlayerAction::RecoverMine, difficulty, false)), [10, 15]);
    assert_eq!(experience(PlayerAction::DisableMine, 25, true), 10, "an oversight of the original");
    assert_eq!(experience(PlayerAction::RecoverMine, 25, true), 0);
}

/// Makes steps until the player has arrived in the module.
fn arrive(world: &mut World, content: &Content, output: &mut Output) {
    for _ in 0..200 {
        step(world, content, &StepInput::default(), output);
        if world.objects.placed().contains(&world.party.player) {
            return;
        }
    }
    panic!("nobody arrives");
}

fn mines_in(world: &World) -> Vec<ObjectId> {
    let ground = world.area.regions.iter().map(|region| region.object);
    ground.filter(|id| trap::of(world, *id).is_some()).collect()
}

#[test]
#[ignore = "needs KOTOR_INSTALL and KOTOR2_INSTALL"]
fn the_mines_of_the_games_go_off() {
    for (variable, modules) in [
        ("KOTOR_INSTALL", &[("tar_m05aa", 6), ("tar_m10aa", 4), ("korr_m38aa", 7), ("unk_m41ab", 6)][..]),
        ("KOTOR2_INSTALL", &[("103per", 3), ("232tel", 36), ("410dxn", 10), ("901mal", 56)]),
    ] {
        let install = install(variable);
        for (name, count) in modules {
            let content = load(&install, name);
            let (mut world, mut output) = (begin(&content, name), Output::recording());
            arrive(&mut world, &content, &mut output);
            let (mines, player) = (mines_in(&world), world.party.player);
            assert_eq!(mines.len(), *count, "{name}");
            for mine in mines {
                // One mine can take others with it.
                let Some(place) = world.objects.get(mine).map(Object::position) else { continue };
                world.objects.get_mut(player).expect("the player").hit_points = 1000;
                walk(&mut world, player, place);
                step(&mut world, &content, &StepInput::default(), &mut output);
                assert!(!world.objects.contains(mine), "{name}: the mine at {place:?}");
            }
        }
    }
}

/// What the C++ engine's test `kotor_mine_checkpoint` looked at: a mine in the sewers below Taris.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_harmless_mine_is_gone_when_the_party_comes_back() {
    let install = install("KOTOR_INSTALL");
    let (sewers, above) = (load(&install, "tar_m05aa"), load(&install, "tar_m04aa"));
    let (mut world, mut output) = (begin(&sewers, "tar_m05aa"), Output::recording());
    arrive(&mut world, &sewers, &mut output);
    let (mine, player) = (world.objects.by_tag(b"g_t_trap004")[0], world.party.player);
    let place = world.objects.get(mine).expect("the mine").position();
    let count = mines_in(&world).len();
    let sheet = &mut world.objects.get_mut(player).and_then(Object::creature_mut).expect("the player").sheet;
    *sheet = testing::sheet(0, 1);
    sheet.skills = SkillRanks::new([0, 20, 0, 0, 0, 0, 0, 0]);
    jump(&mut world, player, place + Vec3::Y * 5.0);
    let command = Command::Act { action: PlayerAction::DisableMine, target: mine };
    step(&mut world, &sewers, &StepInput { commands: vec![command], ..StepInput::default() }, &mut output);
    for _ in 0..600 {
        step(&mut world, &sewers, &StepInput::default(), &mut output);
    }
    assert!(!world.objects.contains(mine), "it takes less than ten seconds");

    for (module, content) in [("tar_m04aa", &above), ("tar_m05aa", &sewers)] {
        module::open(&mut world, content, &Destination::entry(resref(module))).expect("the module opens");
        arrive(&mut world, content, &mut output);
    }
    assert_eq!(mines_in(&world).len(), count - 1);
    let player = world.party.player;
    walk(&mut world, player, place);
    step(&mut world, &sewers, &StepInput::default(), &mut output);
    let is_burst = |script: &ResRef| *script == resref("k_trp_generic");
    let bursts = |happening: &Happening| matches!(happening, Happening::Script { script, .. } if is_burst(script));
    assert!(!output.happenings().iter().any(bursts));
}
