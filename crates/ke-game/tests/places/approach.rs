//! What happens between the player's click on somebody and the first word: the leader walks up to them, and the player's
//! character steps in for a companion.

use crate::common::talks::{Scene, Shown, dlg, line, says, to};
use crate::common::{Code, resref};
use ke_formats::Game;
use ke_formats::dlg::{Dlg, DlgNode};
use ke_frame::{Command, ObjectId, PlayerAction, StepInput};
use ke_game::object::Object;
use ke_game::party::{self, stealth};
use ke_game::task::Task;
use ke_game::{step, view};
use ke_math::{Vec2, Vec3};
use ke_script::Action;

/// The guard says one line, and both answers of the player end the conversation.
fn scene(game: Game) -> Scene {
    scene_of_kind(game, 2)
}

/// The same with this kind of conversation: 1 for computers.
fn scene_of_kind(game: Game, kind: i32) -> Scene {
    let greeting = DlgNode { links: vec![to(0), to(1)], ..line("Halt.") };
    let replies = vec![line("Bye."), line("Why?")];
    let mut scene = Scene::with(game, Dlg { kind, ..dlg(vec![to(0)], vec![greeting], replies) });
    scene.play.table("creaturespeed", "2DA V2.0\n\n2daname walkrate runrate\n0 PLAYER 2 4\n");
    let columns = "moverate perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk";
    scene.play.table("appearance", &format!("2DA V2.0\n\n{columns}\n0 PLAYER 0.3 0.5 0.25 1.8 50 5 1.5\n"));
    scene.play.object(scene.guard).talker.conversation = resref("talk");
    scene
}

/// The same, but a companion leads the party. It stands halfway between the player's character and the guard.
fn scene_with_companion(game: Game) -> (Scene, ObjectId) {
    let mut scene = scene(game);
    let companion = scene.play.creature("companion", 5.0);
    scene.play.world.party.join(companion);
    scene.play.world.objects.set_position(scene.guard, Vec3::X * 6.0);
    scene.play.act(|ctx| party::lead(ctx, companion));
    (scene, companion)
}

fn talk_with(target: ObjectId) -> Command {
    Command::Act { action: PlayerAction::Talk, target }
}

/// Lets the leader talk with the guard, and makes steps until he hears the first line. Gives back their number.
fn until_words(scene: &mut Scene) -> u32 {
    scene.command(talk_with(scene.guard));
    for steps in 1..1000 {
        if scene.shown() != Shown::Nothing {
            assert_eq!(scene.shown(), says("Halt."));
            return steps;
        }
        scene.play.step();
    }
    panic!("nobody said a word");
}

fn x(scene: &Scene, id: ObjectId) -> f32 {
    scene.play.world.objects.get(id).map(Object::position).expect("it is there").x
}

/// How much of the picture the colour hides that lies over it.
fn darkness(scene: &Scene) -> f32 {
    view(&scene.play.world, &scene.play.content, &scene.play.output).fade.map_or(0.0, |fade| fade.opacity)
}

#[test]
fn the_leader_runs_up_to_whom_the_player_lets_it_talk_with() {
    let mut scene = scene(Game::K1);
    scene.play.world.objects.set_position(scene.guard, Vec3::X * 30.0);
    let steps = until_words(&mut scene);
    // The walk leads to the place in the middle, but follows whom it is about, up to a metre before he can be reached.
    let x = x(&scene, scene.player);
    assert!((26.0..=29.0).contains(&x), "{x}");
    assert!((390..500).contains(&steps), "at four metres a second: {steps}");
}

#[test]
fn from_a_few_metres_nobody_walks() {
    let mut scene = scene(Game::K1);
    scene.play.world.objects.set_position(scene.guard, Vec3::X * 4.0);
    assert!(until_words(&mut scene) < 10);
    assert_eq!(x(&scene, scene.player), 0.0);
}

#[test]
fn who_steers_away_talks_with_nobody() {
    let mut scene = scene(Game::K1);
    scene.play.world.objects.set_position(scene.guard, Vec3::X * 30.0);
    scene.command(talk_with(scene.guard));
    assert!(scene.play.world.dialogue.is_active(), "somebody is on the way to a conversation");
    let input = StepInput { movement: Vec2::Y, ..StepInput::default() };
    for _ in 0..60 {
        step(&mut scene.play.world, &scene.play.content, &input, &mut scene.play.output);
    }
    assert!(!scene.play.world.dialogue.is_active(), "the order was dropped");
    (0..600).for_each(|_| drop(scene.play.step()));
    assert_eq!(scene.shown(), Shown::Nothing);
}

#[test]
fn the_players_character_steps_in_for_a_companion_and_gives_the_lead_back() {
    let (mut scene, companion) = scene_with_companion(Game::K1);
    scene.command(talk_with(scene.guard));
    // The picture turns dark first. Nobody can steer meanwhile.
    let input = StepInput { movement: Vec2::Y, ..StepInput::default() };
    for _ in 0..35 {
        step(&mut scene.play.world, &scene.play.content, &input, &mut scene.play.output);
    }
    assert!((0.9..1.0).contains(&darkness(&scene)), "{}", darkness(&scene));
    assert_eq!((x(&scene, scene.player), x(&scene, companion)), (0.0, 5.0));
    assert_eq!(scene.play.world.party.leader(), companion);
    scene.wait();
    assert_eq!(scene.shown(), says("Halt."));
    assert!(darkness(&scene) > 0.8, "the picture comes back with the first words");
    assert_eq!((x(&scene, scene.player), x(&scene, companion)), (5.0, 0.0), "they have changed places");
    assert_eq!(scene.play.object(scene.player).orientation, Vec3::X, "it looks at the guard");
    let talk = scene.play.world.dialogue.talk().expect("they talk");
    assert_eq!((talk.partner(), scene.play.world.party.leader()), (scene.player, scene.player));

    scene.wait();
    scene.choose(0);
    scene.play.step();
    assert_eq!((scene.shown(), scene.play.world.party.leader()), (Shown::Nothing, companion));
    assert_eq!(darkness(&scene), 0.0);
}

#[test]
fn a_script_can_let_the_players_character_keep_the_lead() {
    let (mut scene, _) = scene_with_companion(Game::K1);
    until_words(&mut scene);
    scene.play.script("keep", Code::new().call(Action::CancelPostDialogCharacterSwitch).end());
    scene.play.run("keep", scene.guard);
    scene.wait();
    scene.choose(0);
    scene.play.step();
    assert_eq!((scene.shown(), scene.play.world.party.leader()), (Shown::Nothing, scene.player));
}

#[test]
fn some_people_talk_with_companions_too() {
    let (mut scene, companion) = scene_with_companion(Game::K1);
    scene.play.object(scene.guard).talker.with_anybody = true;
    assert!(until_words(&mut scene) < 10);
    let talk = scene.play.world.dialogue.talk().expect("they talk");
    assert_eq!((talk.partner(), x(&scene, companion)), (companion, 5.0));
}

#[test]
fn everybody_is_near_and_on_his_feet_when_the_players_character_steps_in() {
    let (mut scene, _) = scene_with_companion(Game::K1);
    let straggler = scene.play.creature("straggler", 80.0);
    scene.play.world.party.join(straggler);
    let player = scene.play.object(scene.player);
    (player.hit_points, player.max_hit_points) = (-3, 10);
    until_words(&mut scene);
    assert_eq!(scene.play.object(scene.player).hit_points, 1);
    assert!((x(&scene, straggler) - 5.0).abs() <= 10.0, "{}", x(&scene, straggler));
}

#[test]
fn a_companion_of_the_second_game_looks_where_it_looked_before() {
    for (game, is_back) in [(Game::K1, false), (Game::K2, true)] {
        let (mut scene, companion) = scene_with_companion(game);
        scene.play.act(party::lead_own);
        scene.play.world.objects.set_position(companion, Vec3::X);
        let object = scene.play.object(companion);
        (object.orientation, object.talker.conversation) = (Vec3::Y, resref("talk"));
        if game == Game::K2 {
            // It would turn to the leader before anything else.
            scene.play.printed(companion, Code::new().int(0).object(0).call(Action::SetOrientOnClick));
        }
        scene.guard = companion;
        until_words(&mut scene);
        (0..30).for_each(|_| drop(scene.play.step()));
        assert!(scene.play.object(companion).orientation.distance(Vec3::NEG_X) < 1e-3, "it looks at the player");
        scene.wait();
        scene.choose(0);
        assert_eq!(scene.play.object(companion).orientation == Vec3::Y, is_back, "{game:?}");
    }
}

#[test]
fn who_is_clicked_stops_and_turns_to_the_leader_unless_a_script_forbids_it() {
    for (game, answer, turns) in [(Game::K1, None, true), (Game::K2, None, true), (Game::K2, Some(0), false)] {
        let mut scene = scene(game);
        scene.play.world.objects.set_position(scene.guard, Vec3::X * 30.0);
        let guard = scene.play.object(scene.guard);
        guard.orientation = Vec3::Y;
        guard.tasks.push(Task::Wait(60_000));
        if let Some(answer) = answer {
            scene.play.printed(scene.guard, Code::new().int(answer).object(0).call(Action::SetOrientOnClick));
        }
        scene.command(talk_with(scene.guard));
        let guard = scene.play.object(scene.guard);
        assert!(guard.tasks.is_empty(), "it waits no longer");
        assert_eq!(guard.orientation.distance(Vec3::NEG_X) < 1e-3, turns, "{game:?} {answer:?}");
    }
}

#[test]
fn nobody_hides_while_people_talk() {
    // At a computer only the one who uses it is seen, and scripts of K2 can let everybody hide on.
    for (game, kind, keeps, hidden) in
        [(Game::K1, 2, false, [false; 2]), (Game::K1, 1, false, [false, true]), (Game::K2, 2, true, [true; 2])]
    {
        let mut scene = scene_of_kind(game, kind);
        let companion = scene.play.creature("companion", 5.0);
        scene.play.world.party.join(companion);
        if keeps {
            scene.play.printed(scene.guard, Code::new().int(1).call(Action::SetKeepStealthInDialog));
        }
        let ids = [scene.player, companion];
        for id in ids {
            scene.play.object(id).creature_mut().expect("a creature").manner.sneaks = true;
        }
        scene.start();
        assert_eq!(scene.shown(), says("Halt."), "{game:?} {kind}");
        let hides = ids.map(|id| stealth::is_hidden(&scene.play.world, id));
        assert_eq!(hides, hidden, "{game:?} {kind}");
    }
}
