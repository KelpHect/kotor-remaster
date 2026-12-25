//! Races and turrets on tracks that are made in code. One step is one metre of a track.

mod common;

use common::course::{Course, guns, names};
use common::figure::Figure;
use common::goods::fields;
use common::{Code, Play, ran, resref};
use ke_formats::Game;
use ke_formats::gff::Value;
use ke_frame::{MinigameButton, Place, SoundEvent};
use ke_game::snapshot;
use ke_math::{Vec2, Vec3};
use ke_script::Action;

const BOTH: [Game; 2] = [Game::K1, Game::K2];

/// A script that calls an action with a number.
fn with_number(number: f32, action: Action) -> Code {
    Code::new().float(number).call(action)
}

/// Lets a race begin. The next step is the first that moves anything.
fn begin(course: Course, game: Game) -> Play {
    let mut play = course.play(game);
    play.step();
    play
}

fn at(x: f32, y: f32) -> Vec3 {
    Vec3::new(x, y, 0.0)
}

#[test]
fn the_player_goes_along_the_track() {
    for game in BOTH {
        let mut play = begin(Course::race(), game);
        play.ride_on(60);
        assert!(play.ride().player.place.position.distance(at(0.0, 60.0)) < 1e-2, "{:?}", play.ride().player.place);
        assert!(play.ride().player.velocity.distance(at(0.0, 60.0)) < 0.1);
        // Without anything to gain speed with, a script has to do it.
        play.script("faster", with_number(200.0, Action::SWMG_SetPlayerSpeed).end());
        let player = play.ride().player.object;
        play.run("faster", player);
        play.ride_on(29);
        assert!(
            play.ride().player.place.position.distance(at(0.0, 120.0)) < 1e-2,
            "{game:?}: {:?}",
            play.ride().player
        );
    }
}

#[test]
fn the_speed_comes_nearer_to_its_goal() {
    let speeds = [("Minimum_Speed", 20.0), ("Maximum_Speed", 160.0), ("Accel_Secs", 2.0)];
    let mut play = begin(Course::race().numbers(&speeds), Game::K1);
    play.ride_on(29);
    assert!(
        (play.ride().speed - 135.0).abs() < 0.01,
        "from 100 by 70 in a second, since the start: {}",
        play.ride().speed
    );
    play.ride_on(60);
    assert_eq!(play.ride().speed, 160.0);
    let player = play.ride().player.object;
    play.script("slow", with_number(100.0, Action::SWMG_SetPlayerMaxSpeed).end());
    play.run("slow", player);
    play.ride_on(29);
    assert!((play.ride().speed - 125.0).abs() < 0.01, "{}", play.ride().speed);
}

#[test]
fn steering_stays_in_the_tunnel() {
    let course = || Course::race().set("LateralAccel", Value::F32(600.0));
    let mut play = begin(course(), Game::K1);
    let mut last = 0.0;
    for step in 0..60 {
        play.steer(Vec2::X, 1);
        let x = play.ride().offset.x;
        assert!(x > last || x == 10.0, "step {step}: {x}");
        last = x;
    }
    assert_eq!(play.ride().player.place.position.x, 10.0);
    play.steer(-Vec2::X, 120);
    assert_eq!(play.ride().offset, at(-10.0, 0.0));
    // Harder than with all of the stick it can't be.
    let far = |strength: f32| {
        let mut play = begin(course(), Game::K1);
        play.steer(Vec2::X * strength, 5);
        play.ride().offset.x
    };
    assert_eq!(far(5.0), far(1.0));
    assert!(far(0.5) < far(1.0));
}

#[test]
fn a_swoop_leans_into_its_curve() {
    let swoop = Figure::new("swoop").cube("hitbullet", Vec3::ZERO, 0.5);
    let swoop = ["Ready_01", "BankR_01", "BankR_02"].iter().fold(swoop, |swoop, clip| swoop.clip(clip, 1.0, &[]));
    let mut play = begin(Course::race().figure("swoop", swoop), Game::K1);
    play.steer(Vec2::X, 4);
    let clips = |play: &Play| -> Vec<String> {
        let picture = snapshot(&play.world, &play.content);
        let swoop = picture.instances.iter().find(|instance| instance.model == resref("swoop"));
        swoop.expect("it is seen").motions.iter().map(|motion| motion.clip.to_string()).collect()
    };
    assert_eq!(clips(&play).last().map(String::as_str), Some("bankr_02"));
    play.steer(Vec2::ZERO, 10);
    assert_eq!(clips(&play).last().map(String::as_str), Some("ready_01"));
}

#[test]
fn a_turret_turns_around_without_end_but_not_all_the_way_up() {
    let mut play = begin(Course::turret().set("LateralAccel", Value::F32(6000.0)), Game::K1);
    let mut seen = (f32::MAX, f32::MIN);
    for _ in 0..600 {
        play.steer(Vec2::new(1.0, 1.0), 1);
        let offset = play.ride().offset;
        // The last degree of the circle also counts as the one before the first (K1 0x0066cb40).
        assert!((-1.0..=360.0).contains(&offset.z) && (-45.0..=45.0).contains(&offset.x), "{offset:?}");
        seen = (seen.0.min(offset.z), seen.1.max(offset.z));
    }
    assert!(seen.0 < 2.0 && seen.1 > 357.0, "all around: {seen:?}");
    assert_eq!(play.ride().offset.x, 45.0);
    // To the right is with the clock.
    let mut play = begin(Course::turret().set("LateralAccel", Value::F32(6000.0)), Game::K1);
    play.steer(Vec2::X, 30);
    let ahead = play.ride().player.place.turn * Vec3::Y;
    assert!(ahead.x > 0.1, "{ahead:?}");
}

/// The file says which axis each direction of the mouse turns (K1 0x00671020).
#[test]
fn the_mouse_turns_a_turret() {
    let mouse = |flips: u8| {
        let axes = [("AxisX", Value::U32(3)), ("AxisY", Value::U32(1)), ("FlipAxisX", Value::U8(flips))];
        Value::Struct(fields(&axes))
    };
    let turned = |flips: u8, counts: Vec2| {
        let mut play = begin(
            Course::turret()
                .set("Mouse", mouse(flips))
                .player("TunnelInfinite", Value::Vec3(Vec3::ZERO))
                .numbers(&[("TunnelZPos", 90.0), ("TunnelZNeg", -90.0)]),
            Game::K1,
        );
        for _ in 0..10 {
            let input = ke_frame::StepInput { mouse: counts, ..Default::default() };
            ke_game::step(&mut play.world, &play.content, &input, &mut play.output);
        }
        play.ride().offset
    };
    let close = |one: Vec3, other: Vec3| assert!(one.distance(other) < 1e-3, "{one:?} {other:?}");
    close(turned(0, Vec2::new(10.0, 0.0)), Vec3::new(0.0, 0.0, -5.0));
    close(turned(1, Vec2::new(10.0, 0.0)), Vec3::new(0.0, 0.0, 5.0));
    close(turned(0, Vec2::new(0.0, 5.0)), Vec3::new(2.5, 0.0, 0.0));
    // Twenty counts and more are as fast as a key.
    close(turned(0, Vec2::new(500.0, 0.0)), Vec3::new(0.0, 0.0, -10.0));
}

/// Scripts that print who has met whom.
fn meeting(play: &mut Play) {
    let said = |text: &str| Code::new().string(text).call(Action::PrintString).end();
    play.script("met", said("player"));
    play.script("taken", said("pad"));
    play.script("crashed", said("crash"));
}

#[test]
fn a_pad_is_ridden_over() {
    for game in BOTH {
        let pad = [("Trigger", Value::U8(1)), ("Scripts", names(&[("OnHitFollower", "taken")]))];
        let course = Course::race().player("Scripts", names(&[("OnHitFollower", "met")]));
        // Pads don't move: their track stands still.
        let course = course.enemy("pad", at(0.0, 50.0), &pad).still("pad");
        let mut play = course.enemy("far", at(5.0, 50.0), &pad).still("far").play(game);
        meeting(&mut play);
        play.step();
        let [pad, _] = [0, 1].map(|number| play.ride().others[number].object);
        let player = play.ride().player.object;
        play.ride_on(40);
        let first = (0..20).map(|_| play.step()).position(|runs| !runs.is_empty());
        // Both are as large as a ball with a radius of one metre. K1 looks at the whole way of a step, K2 at its ends, too.
        assert!(first.is_some_and(|first| (6..=8).contains(&first)), "{game:?}: {first:?}");
        assert_eq!(play.step()[..2], [ran("met", player), ran("taken", pad)]);
        assert_eq!(play.ride().offset, Vec3::ZERO, "it isn't in the way");
    }
}

#[test]
fn a_race_of_k2_pushes_the_player_away_from_others() {
    let numbers = [("Bump_Damage", Value::I32(15)), ("Invince_Period", Value::F32(0.5))];
    let other = [numbers[0].clone(), ("Invince_Period", Value::F32(2.0))];
    let course = numbers.iter().fold(Course::race(), |course, (label, value)| course.player(label, value.clone()));
    let course = course.set("DoBumping", Value::U8(1)).enemy("other", at(0.5, 30.0), &other).still("other");
    let mut play = begin(course, Game::K2);
    play.ride_on(26);
    assert_eq!(play.ride().offset.x, 0.0);
    play.ride_on(4);
    let ride = play.ride();
    assert!(ride.offset.x < -0.5, "{:?}", ride.offset);
    assert_eq!((ride.player.hit_points, ride.others[0].hit_points), (85, 85), "each takes something from the other");
    play.ride_on(60);
    let ride = play.ride();
    assert_eq!((ride.player.hit_points, ride.others[0].hit_points), (85, 85), "nobody is hurt again so soon");
}

#[test]
fn obstacles_end_a_race_of_k1_unless_a_script_does_something_else() {
    let course = || Course::race().obstacle("stone", at(0.0, 40.5), &[]);
    let mut play = begin(course(), Game::K1);
    play.ride_on(39);
    assert!(!play.output.sounds.iter().any(|sound| matches!(sound, SoundEvent::Play(_))));
    play.ride_on(1);
    let stopped = play.ride().player.place.position;
    play.ride_on(20);
    assert!(play.ride().player.place.position.distance(stopped) < 1e-3, "it goes no farther");
    play.ride_on(20);
    assert_eq!(play.ride().player.place, Place::default(), "nothing of it is left");
    // With a script it goes on.
    let mut play = course().player("Scripts", names(&[("OnHitObstacle", "crashed")])).play(Game::K1);
    meeting(&mut play);
    let runs = play.ride_on(80);
    let player = play.ride().player.object;
    assert_eq!(runs, [ran("crashed", player)]);
    assert!(play.ride().player.place.position.y > 78.0);
}

/// K2 0x008354c0. There the script of an obstacle takes the place of the player's, and a swoop only goes on.
#[test]
fn obstacles_of_k2_have_the_first_word() {
    let player = names(&[("OnHitObstacle", "crashed")]);
    let course = Course::race().player("Scripts", player);
    let course = course.obstacle("stone", at(0.0, 20.5), &[]);
    let course = course.obstacle("fan", at(0.0, 50.5), &[("OnHitFollower", "taken")]);
    let mut play = course.play(Game::K2);
    meeting(&mut play);
    let runs: Vec<String> = play.ride_on(80).into_iter().map(|(script, _)| script).collect();
    assert_eq!(runs, ["crashed", "taken"]);
    let mut play = Course::race().obstacle("stone", at(0.0, 20.5), &[]).play(Game::K2);
    play.ride_on(80);
    assert!(play.ride().player.place.position.y > 78.0);
}

#[test]
fn a_shot_leaves_the_gun_and_hurts_an_enemy() {
    for game in BOTH {
        let course = Course::turret().player("Gun_Banks", guns(2));
        let mut play = begin(course.enemy("ship", at(0.0, 50.0), &[]).still("ship"), game);
        play.press(MinigameButton::Fire);
        let sounds = |play: &Play| -> Vec<String> {
            let sounds = play.output.sounds.iter();
            sounds
                .filter_map(
                    |sound| if let SoundEvent::Play(sound) = sound { Some(sound.name.to_string()) } else { None },
                )
                .collect()
        };
        assert_eq!(sounds(&play), ["shot"]);
        assert!(play.ride().guns[0].cooldown > 0.4);
        play.press(MinigameButton::Fire);
        assert!(sounds(&play).is_empty(), "it has to cool down");
        let bullets = |play: &Play| {
            let picture = snapshot(&play.world, &play.content);
            picture.instances.iter().filter(|instance| instance.model == resref("bullet")).count()
        };
        assert_eq!(bullets(&play), 1);
        // The bullet starts at 2 metres and flies 2 metres a step, in K2 faster by the player's own speed. The enemy
        // begins at 49.
        let steps = if game == Game::K1 { 22 } else { 11 };
        play.ride_on(steps);
        assert_eq!(play.ride().others[0].hit_points, 100, "{game:?}");
        play.ride_on(3);
        assert_eq!(play.ride().others[0].hit_points, 60, "{game:?}");
        play.ride_on(27);
        assert_eq!(bullets(&play), 1, "it burns out in half a second");
        play.ride_on(5);
        assert_eq!(bullets(&play), 0);
    }
}

#[test]
fn an_enemy_without_hit_points_is_gone_after_its_last_clip() {
    let scripts = names(&[("OnDamage", "hurt"), ("OnDeath", "dead")]);
    let course = Course::turret().player("Gun_Banks", guns(2));
    let course =
        course.enemy("ship", at(0.0, 20.0), &[("Scripts", scripts)]).still("ship").enemy("other", at(9.0, 0.0), &[]);
    let mut play = course.play(Game::K1);
    let say = |text: &str| Code::new().string(text).call(Action::PrintString);
    play.script(
        "hurt",
        say("hurt")
            .call(Action::SWMG_GetLastHPChange)
            .call(Action::PrintInteger)
            .with_call(Code::new().call(Action::SWMG_OnDamage))
            .end(),
    );
    // A piece that is put off runs even when its enemy is gone, as the scripts of both turrets need it.
    let later = Code::new().piece(say("later")).float(2.0).call(Action::DelayCommand);
    play.script("dead", later.with_call(Code::new().call(Action::SWMG_OnDeath)).end());
    play.step();
    let ship = play.ride().others[0].object;
    let mut said = Vec::new();
    for step in 0..300 {
        if step % 40 == 0 && step < 120 {
            play.press(MinigameButton::Fire);
        } else {
            play.step();
        }
        said.extend(play.output.printed.iter().map(|text| (step, text.clone())));
    }
    let texts: Vec<&str> = said.iter().map(|(_, text)| text.as_str()).collect();
    assert_eq!(texts, ["hurt", "-40", "hurt", "-40", "hurt", "-40", "later"]);
    let [dead, later] = [5, 6].map(|place: usize| said[place].0);
    assert_eq!(later - dead, 120);
    assert_eq!(play.ride().others.len(), 1);
    assert_ne!(play.ride().others[0].object, ship);
    let picture = snapshot(&play.world, &play.content);
    assert!(picture.instances.iter().all(|instance| instance.model != resref("shipb")));
}

#[test]
fn an_enemy_aims_at_the_player() {
    for game in BOTH {
        let gun = [("Gun_Banks", guns(1))];
        let course = Course::turret().enemy("ship", at(20.0, 40.0), &gun).still("ship");
        let mut play = begin(course.enemy("far", at(0.0, 80.0), &gun).still("far"), game);
        let mut hits = Vec::new();
        for step in 0..100 {
            let before = play.ride().player.hit_points;
            play.step();
            if play.ride().player.hit_points < before {
                hits.push(step);
            }
        }
        // 44 metres are 22 steps, and it fires every 30. The other one is too far away.
        assert_eq!(hits, [23, 53, 83], "{game:?}");
        assert_eq!(play.ride().player.hit_points, -20);
    }
}

/// K2 0x0083a5b0.
#[test]
fn a_bullet_takes_an_obstacle_away_in_k2() {
    for (game, left, heard) in [(Game::K1, 1, 1), (Game::K2, 0, 2)] {
        let course = Course::turret().player("Gun_Banks", guns(2));
        let course = course.obstacle("stone", at(0.0, 20.5), &[("OnHitBullet", "taken")]);
        // K1 only finds the scripts of an obstacle when its model has the very same name.
        let mut play = course.figure("stone", Figure::new("stone").cube("hitbullet", Vec3::ZERO, 1.0)).play(game);
        meeting(&mut play);
        play.step();
        play.press(MinigameButton::Fire);
        let runs = play.ride_on(30);
        assert_eq!((play.ride().obstacles.len(), runs.len()), (left, heard), "{game:?}: {runs:?}");
    }
}
