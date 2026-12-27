//! What covers the picture or takes its place: fades, movies, the credits and the end of the game.

use crate::common::{Code, Play, install, load, resref};
use ke_formats::Game;
use ke_frame::{Command, InterfaceView, Lesson, Notice, SoundEvent, SoundMode, VideoEffect, Words};
use ke_game::{snapshot, view};
use ke_math::Vec3;
use ke_script::Action;

fn shown(play: &Play) -> InterfaceView {
    view(&play.world, &play.content, &play.output)
}

/// How much of the picture is hidden.
fn opacity(play: &Play) -> f32 {
    shown(play).fade.map_or(0.0, |fade| fade.opacity)
}

fn is_near(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

fn steps(play: &mut Play, count: u32) {
    (0..count).for_each(|_| drop(play.step()));
}

/// A red fade.
fn fade(action: Action, wait: f32, length: f32) -> Code {
    Code::new().float(0.0).float(0.0).float(1.0).float(length).float(wait).call(action)
}

fn run(play: &mut Play, code: Code) {
    let module = play.world.module.object;
    play.printed(module, code);
}

#[test]
fn scripts_show_the_picture_through_a_video_effect() {
    let mut play = Play::new(Game::K1);
    let columns = "enablesaturation modulationred modulationgreen modulationblue saturation enablescannoise";
    play.rows("videoeffects", &format!("{columns}\nCAMERA 1 1 1.4 2 0.15 1\nNOTHING 0 0 0 0 0 0"));
    let video = |play: &mut Play, code: Code| {
        run(play, code);
        snapshot(&play.world, &play.content).video
    };
    let enable = |row| Code::new().int(row).call(Action::EnableVideoEffect);
    let colours = Some((Vec3::new(1.0, 1.4, 2.0), 0.15));
    let camera = VideoEffect { colours, has_scan_lines: true, ..VideoEffect::default() };
    assert_eq!(video(&mut play, enable(0)), Some(camera));
    assert_eq!(video(&mut play, Code::new().call(Action::DisableVideoEffect)), None);
    video(&mut play, enable(0));
    assert_eq!(video(&mut play, enable(1)), None, "a row that changes nothing");
    video(&mut play, enable(0));
    assert_eq!(video(&mut play, enable(-1)), None, "no row at all");
}

#[test]
fn scripts_ask_for_lessons() {
    for (game, number, lesson) in [(Game::K1, 1, Some(40)), (Game::K1, 3, None), (Game::K2, 53, Some(53))] {
        let mut play = Play::new(game);
        run(&mut play, Code::new().int(number).call(Action::ShowTutorialWindow));
        let expected: Vec<Notice> = lesson.map(|row| Notice::Lesson(Lesson(row))).into_iter().collect();
        assert_eq!(play.output.notices, expected, "{game:?} {number}");
    }
}

#[test]
fn a_colour_waits_then_covers_the_picture_and_stays() {
    let mut play = Play::new(Game::K1);
    run(&mut play, fade(Action::SetGlobalFadeOut, 1.0, 2.0));
    // The original counts from a tenth of a second on, and this was the first step.
    steps(&mut play, 53);
    assert_eq!(opacity(&play), 0.0);
    steps(&mut play, 60);
    assert!(is_near(opacity(&play), 0.5), "{}", opacity(&play));
    steps(&mut play, 600);
    let fade_view = shown(&play).fade.expect("it stays");
    assert_eq!((fade_view.color, fade_view.opacity), (Vec3::X, 1.0));

    run(&mut play, fade(Action::SetGlobalFadeIn, 0.0, 1.0));
    steps(&mut play, 23);
    assert!(is_near(opacity(&play), 0.5), "{}", opacity(&play));
    steps(&mut play, 40);
    assert_eq!(shown(&play).fade, None);
}

#[test]
fn a_change_without_length_is_over_at_once() {
    let mut play = Play::new(Game::K1);
    run(&mut play, fade(Action::SetGlobalFadeOut, 0.0, 0.0));
    assert_eq!(opacity(&play), 1.0);
    run(&mut play, fade(Action::SetGlobalFadeIn, 0.0, 0.0));
    assert_eq!(opacity(&play), 0.0);
}

#[test]
fn a_script_of_the_second_game_holds_the_dark_until_one_gives_the_picture_back() {
    let mut play = Play::new(Game::K2);
    run(&mut play, fade(Action::SetGlobalFadeOut, 0.0, 0.0).call(Action::SetFadeUntilScript));
    run(&mut play, fade(Action::SetGlobalFadeOut, 5.0, 5.0));
    assert_eq!(opacity(&play), 1.0, "nothing else changes it");
    run(&mut play, fade(Action::SetGlobalFadeIn, 0.0, 0.0));
    assert_eq!(opacity(&play), 0.0);
}

/// A world with three movies of a second each.
fn with_movies(game: Game) -> Play {
    let mut play = Play::new(game);
    for name in ["one", "two", "three"] {
        play.content.insert_movie(resref(name), 1000);
    }
    play
}

fn movie(play: &Play) -> Option<String> {
    shown(play).movie.map(|movie| movie.name.to_string())
}

fn now(play: &Play) -> u64 {
    play.world.clock.now().millis()
}

#[test]
fn a_movie_takes_its_time_in_the_middle_of_the_script_and_then_the_world_waits() {
    let mut play = with_movies(Game::K1);
    let module = play.world.module.object;
    play.script("late", Code::new().string("late").call(Action::PrintString).end());
    let time = Code::new().call(Action::GetTimeSecond).call(Action::PrintInteger);
    let printed = play.printed(module, Code::new().string("one").call(Action::PlayMovie).with_call(time));
    assert_eq!(printed, ["1"], "the script goes on after the movie");
    assert_eq!(play.output.sounds, [SoundEvent::Mode(SoundMode::Movie)]);

    let world = play.world.clone();
    for _ in 0..59 {
        assert_eq!(movie(&play).as_deref(), Some("one"));
        assert_eq!(play.run("late", module), [], "nobody else has a turn");
    }
    play.step();
    assert_eq!((movie(&play), play.output.sounds.as_slice()), (None, &[SoundEvent::Mode(SoundMode::Playing)][..]));
    assert_eq!((play.world.clock.now(), &play.world.objects), (world.clock.now(), &world.objects));
    play.step();
    assert_eq!(now(&play), 1000 + 33, "two steps besides the movie");
}

#[test]
fn a_movie_that_is_not_there_changes_nothing() {
    let mut play = with_movies(Game::K1);
    run(&mut play, Code::new().string("nothing").call(Action::PlayMovie));
    assert_eq!((movie(&play), now(&play)), (None, 16));
    assert!(play.output.missing.contains(&resref("nothing")));
}

#[test]
fn movies_of_a_queue_follow_each_other_and_end_one_by_one() {
    let mut play = with_movies(Game::K1);
    let queue = |code: Code, name: &str, can_skip: i32| code.int(can_skip).string(name).call(Action::QueueMovie);
    let code =
        [("one", 1), ("two", 0), ("one", 1)].iter().fold(Code::new(), |code, (name, can)| queue(code, name, *can));
    run(&mut play, queue(code, "three", 1).int(1).call(Action::PlayMovieQueue));
    assert_eq!((movie(&play).as_deref(), now(&play)), (Some("one"), 3016), "each is in it once");
    play.obey(Command::SkipMovie);
    assert_eq!(movie(&play).as_deref(), Some("two"));
    play.obey(Command::SkipMovie);
    assert_eq!(movie(&play).as_deref(), Some("two"), "this one can't be skipped");
    steps(&mut play, 58);
    assert_eq!(movie(&play).as_deref(), Some("two"));
    play.step();
    assert_eq!(movie(&play).as_deref(), Some("three"));
    play.obey(Command::SkipMovie);
    assert_eq!((movie(&play), now(&play)), (None, 3016));

    run(&mut play, Code::new().int(1).call(Action::PlayMovieQueue));
    assert_eq!(movie(&play), None, "the queue is empty");
}

#[test]
fn movies_before_a_journey_are_shown_on_the_way() {
    let mut play = with_movies(Game::K1);
    let go =
        (0..4).fold(Code::new(), |code, _| code.string("")).string("three").string("two").string("").string("next");
    run(&mut play, Code::new().string("one").call(Action::PlayMovie).with_call(go.call(Action::StartNewModule)));
    let destination = play.world.destination.clone().expect("a script asked for it");
    assert_eq!(destination.movies, ["one", "two", "three"].map(resref));
    assert_eq!(movie(&play), None);
}

/// Credits with two cards and a last text of 58 lines.
fn with_credits() -> Play {
    let mut play = Play::new(Game::K1);
    let rolling = "somebody\n".repeat(57);
    play.texts(&[(1, "first"), (2, "second"), (3, &rolling)]);
    play.rows("credits", "name\n0 1\n1 2\n2 3");
    play
}

#[test]
fn credits_show_cards_and_then_a_long_text() {
    let mut play = with_credits();
    run(&mut play, Code::new().string("").int(1).call(Action::StartCreditSequence));
    let card = |play: &Play| shown(play).credits.map(|credits| (credits.text, credits.opacity, credits.rolled));
    steps(&mut play, 29);
    let (text, opacity, rolled) = card(&play).expect("the first card");
    assert!(text == Words::Number(1) && is_near(opacity, 0.5) && rolled.is_none(), "it comes: {opacity}");
    assert!(shown(&play).credits.is_some_and(|credits| credits.is_transparent));
    steps(&mut play, 60 * 2);
    assert_eq!(card(&play), Some((Words::Number(1), 1.0, None)));
    steps(&mut play, 60);
    let (text, opacity, _) = card(&play).expect("the first card");
    assert!(text == Words::Number(1) && is_near(opacity, 0.5), "it goes: {opacity}");
    steps(&mut play, 60 * 2);
    assert!(card(&play).is_some_and(|(text, opacity, _)| text == Words::Number(2) && is_near(opacity, 0.5)));

    // 100 lines of 19 units, of which the screen shows 400.
    let length = 305.0 * (1.0 - 400.0 / 1900.0);
    steps(&mut play, 60 * 10 - 330 + (length * 30.0) as u32);
    let (text, _, rolled) = card(&play).expect("the last text");
    assert!(text == Words::Number(3) && is_near(rolled.unwrap_or_default(), 0.5), "{rolled:?}");
    let is_running = Code::new().call(Action::IsCreditSequenceInProgress).call(Action::PrintInteger);
    assert_eq!(play.printed(play.world.module.object, is_running.clone()), ["1"]);
    steps(&mut play, (length * 30.0) as u32 + 2);
    assert_eq!((card(&play), play.printed(play.world.module.object, is_running)), (None, vec!["0".to_owned()]));
}

#[test]
fn the_player_can_end_the_credits() {
    let mut play = with_credits();
    run(&mut play, Code::new().string("").int(0).call(Action::StartCreditSequence));
    assert!(shown(&play).credits.is_some());
    play.obey(Command::SkipMovie);
    assert_eq!(shown(&play).credits, None);
}

#[test]
fn a_script_ends_the_game_at_once_or_after_the_picture_of_a_defeat() {
    for (game, seconds) in [(Game::K1, 5), (Game::K2, 60)] {
        let mut play = Play::new(game);
        run(&mut play, Code::new().int(1).call(Action::EndGame));
        let ending = shown(&play).ending.expect("the game ends");
        assert!(ending.is_defeat && !ending.is_over);
        // The game slows down, but the end comes as fast as ever.
        let mut time = 0.0;
        while !shown(&play).ending.is_some_and(|ending| ending.is_over) {
            time += 1.0 / 60.0 / shown(&play).ending.map_or(1.0, |ending| ending.speed);
            play.step();
        }
        assert!((time - seconds as f32).abs() < 0.2, "{time} seconds");

        let mut play = Play::new(game);
        run(&mut play, Code::new().int(0).call(Action::EndGame));
        assert!(shown(&play).ending.is_some_and(|ending| ending.is_over && !ending.is_defeat && ending.speed == 1.0));
    }
}

#[test]
fn the_game_is_over_when_the_picture_is_dark_after_a_defeat() {
    let mut play = Play::new(Game::K1);
    let player = play.player(0.0);
    steps(&mut play, 1);
    play.object(player).hit_points = 0;
    let mut time = 0.0;
    for _ in 0..10_000 {
        play.step();
        let Some(ending) = shown(&play).ending else { continue };
        if ending.is_over {
            break;
        }
        assert!((0.2..=1.0).contains(&ending.speed), "{}", ending.speed);
        time += 1.0 / 60.0 / ending.speed;
    }
    assert!((time - 12.9).abs() < 0.2, "{time} seconds");
    assert_eq!(opacity(&play), 1.0);
}

#[test]
fn a_defeat_can_be_cut_short() {
    let mut play = Play::new(Game::K1);
    let player = play.player(0.0);
    steps(&mut play, 1);
    play.object(player).hit_points = 0;
    steps(&mut play, 10);
    play.obey(Command::SkipMovie);
    steps(&mut play, 30);
    assert!(shown(&play).ending.is_some_and(|ending| ending.is_over));
}

#[test]
fn scripts_put_words_in_a_box_and_over_somebody() {
    let mut play = Play::new(Game::K2);
    play.texts(&[(3, "Resisted")]);
    play.rows("feedbacktext", "label strref\n0 Saved 2\n1 Resisted 3");
    play.rows("rumble", "label\n0 Weak\n1 Strong");
    let player = play.player(0.0);
    let says = Code::new().string("lbl_icon").int(9).call_with(Action::DisplayMessageBox, 2);
    play.printed(player, says);
    let icon = Some(resref("lbl_icon"));
    assert_eq!(play.output.notices, [Notice::Message { text: Words::Number(9), icon }]);
    play.printed(player, Code::new().int(1).object(0).call(Action::DisplayFeedBackText));
    assert_eq!(play.world.messages.remark(player), Some("Resisted"));
    let has = |row: i32| Code::new().int(row).call(Action::PlayRumblePattern).call(Action::PrintInteger);
    assert_eq!([1, 2, -1].map(|row| play.printed(player, has(row))), [["1"], ["0"], ["0"]]);
}

/// Movies that scripts of the games show.
fn check_lengths(variable: &str, module: &str, names: &[&str]) {
    let content = load(&install(variable), module);
    for name in names {
        let length = content.movie_length(resref(name)).unwrap_or_default();
        assert!((2_000..300_000).contains(&length), "{name}: {length} ms");
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_movies_of_the_first_game_have_a_length() {
    check_lengths("KOTOR_INSTALL", "end_m01aa", &["01a", "03", "05_8e", "0a", "0b", "0c", "0d", "26a", "26b", "55"]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_movies_of_the_second_game_have_a_length() {
    check_lengths(
        "KOTOR2_INSTALL",
        "001ebo",
        &["permov01", "telmov14", "hypmov01", "khomov05", "narmov07", "malmov11a"],
    );
}

/// K1 0x005f7500, 0x0068fcb0. Both motors go evenly from point to point, and the strongest pattern counts for each.
#[test]
fn scripts_shake_the_controller() {
    let mut play = Play::new(Game::K1);
    play.rows(
        "rumble",
        "looping lsamples rsamples lmagnitude1 ltime1 rmagnitude1 rtime1 lmagnitude2 ltime2 rmagnitude2 rtime2\n\
         0 0 2 0 1 0 **** **** 0 1 **** ****\n\
         1 1 0 2 **** **** 0.5 0 **** **** 0.5 1",
    );
    let player = play.player(0.0);
    let call = |play: &mut Play, action, row| {
        play.printed(player, Code::new().int(row).call(action).call(Action::PrintInteger))
    };
    let shaking = |play: &Play| shown(play).rumble;
    assert_eq!(call(&mut play, Action::PlayRumblePattern, 0), ["1"]);
    assert_eq!(call(&mut play, Action::PlayRumblePattern, 1), ["1"]);
    assert_eq!(call(&mut play, Action::PlayRumblePattern, 1), ["0"], "it goes on already");
    steps(&mut play, 30);
    let [left, right] = shaking(&play);
    assert!((left - 0.5).abs() < 0.1 && is_near(right, 0.5), "{left} {right}");
    play.world.clock.set_paused(true);
    assert_eq!(shaking(&play), [0.0; 2]);
    play.world.clock.set_paused(false);
    steps(&mut play, 200);
    let [left, right] = shaking(&play);
    assert!(is_near(left, 0.0) && is_near(right, 0.5), "{left} {right}");
    assert_eq!(call(&mut play, Action::StopRumblePattern, 1), ["1"]);
    assert_eq!(call(&mut play, Action::StopRumblePattern, 1), ["0"]);
    assert_eq!(shaking(&play), [0.0; 2]);
}
