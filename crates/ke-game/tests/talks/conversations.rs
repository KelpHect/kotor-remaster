//! Conversations that are made up in code: who says what when, and which scripts run for it.

use crate::common::talks::{Scene, Shown, asks, dlg, line, only_if, says, to};
use crate::common::{Code, ran, resref};
use std::f32::consts::FRAC_PI_4;

use ke_formats::dlg::{Dlg, DlgLink, DlgNode};
use ke_formats::gff::LocString;
use ke_formats::{Game, ResId, ResType, TwoDa};
use ke_frame::{Command, ObjectId, PlayerAction, SoundEvent, StepInput};
use ke_game::object::{Hook, Kind, Object};
use ke_game::party::summary::{self, News};
use ke_game::{dialogue, step, view};
use ke_math::Vec2;
use ke_script::Action;

#[test]
fn a_guard_talks_with_the_player() {
    let entries = vec![
        DlgNode { links: vec![to(0), to(1)], ..line("Halt!") },
        DlgNode { links: vec![to(2)], ..line("Go on then.") },
        DlgNode { links: vec![to(2)], ..line("Your papers!") },
    ];
    let replies = vec![
        DlgNode { links: vec![to(1)], ..line("Friend.") },
        DlgNode { links: vec![to(2)], ..line("Foe.") },
        line("Bye."),
    ];
    for game in [Game::K1, Game::K2] {
        let mut scene = Scene::with(game, dlg(vec![to(0)], entries.clone(), replies.clone()));
        assert!(!scene.play.world.dialogue.is_active());
        let (guard, player) = (scene.guard, scene.player);
        assert_eq!(scene.start(), [ran("start", guard), ran("k_hen_dialogue01", player)]);
        assert_eq!(scene.shown(), says("Halt!"));
        let view = scene.view().expect("a conversation");
        assert_eq!((view.speaker, view.listener, view.entry), (guard, player, 0), "the guard speaks for itself");
        assert!(scene.play.world.dialogue.is_active() && scene.play.world.dialogue.has_part(player));

        assert_eq!(scene.wait(), 60, "five letters take 1.55 seconds to read, and only whole ones count");
        assert_eq!(scene.shown(), asks(&["Friend.", "Foe."]));
        scene.choose(7);
        assert_eq!(scene.shown(), asks(&["Friend.", "Foe."]), "there is no eighth reply");
        scene.choose(1);
        assert_eq!(scene.shown(), says("Your papers!"), "a reply is not spoken");
        scene.wait();
        assert_eq!(scene.shown(), asks(&["Bye."]));
        scene.choose(0);
        assert_eq!(scene.shown(), Shown::Nothing);
        scene.play.step();
        assert!(!scene.play.world.dialogue.is_active() && scene.play.world.dialogue.talk().is_none());
    }
}

#[test]
fn whoever_is_called_has_the_conversation() {
    let mut scene = Scene::with(
        Game::K1,
        dlg(vec![to(0)], vec![DlgNode { links: vec![to(0)], ..line("Yes?") }], vec![line("Hm.")]),
    );
    let guard = scene.play.world.objects.get_mut(scene.guard).expect("the guard");
    guard.talker.conversation = resref("talk");
    let runs = scene.command(Command::Act { action: PlayerAction::Talk, target: scene.guard });
    assert_eq!(
        runs,
        [ran("k_hen_dialogue01", scene.guard)],
        "without a script of its own it has that of the companions"
    );
    assert_eq!(scene.shown(), says("Yes?"));
    let talk = scene.play.world.dialogue.talk().expect("a conversation");
    assert_eq!((talk.owner(), talk.file()), (scene.guard, resref("talk")));
}

#[test]
fn nobody_stops_the_time_while_people_talk() {
    let entry = DlgNode { links: vec![to(0)], ..line("One.") };
    let mut scene = Scene::with(Game::K1, dlg(vec![to(0)], vec![entry], vec![line("Hm.")]));
    scene.start();
    scene.command(Command::SetPaused(true));
    assert!(!scene.play.world.clock.is_paused(), "not the player");
    scene.play.printed(scene.guard, Code::new().int(1).call(Action::PauseGame));
    assert!(!scene.play.world.clock.is_paused(), "and no script");
    scene.wait();
    scene.choose(0);
    scene.play.step();
    scene.command(Command::SetPaused(true));
    assert!(scene.play.world.clock.is_paused());
}

#[test]
fn nobody_starts_a_second_conversation() {
    let mut scene = Scene::with(
        Game::K1,
        dlg(vec![to(0)], vec![DlgNode { links: vec![to(0)], ..line("One.") }], vec![line("Hm.")]),
    );
    scene.start();
    assert_eq!(scene.start(), [ran("start", scene.guard)]);
    assert_eq!(scene.shown(), says("One."));
}

#[test]
fn the_first_line_is_the_first_that_can_be_said() {
    let entries = ["zero", "one", "two", "three"].map(|text| DlgNode { links: vec![to(0)], ..line(text) });
    let mut entries = entries.to_vec();
    entries[1].speaker = "nobody".into();
    entries[2].speaker = "Sergeant".into();
    let starts = vec![only_if(0, "no"), only_if(1, "first"), only_if(2, "yes"), only_if(3, "third")];
    let mut scene = Scene::with(Game::K1, dlg(starts, entries, vec![line("Hm.")]));
    let sergeant = scene.play.creature("SERGEANT", 5.0);
    let runs = scene.start();
    assert_eq!(&runs[2..], [ran("no", scene.guard), ran("yes", scene.guard)], "nobody asks for whom isn't there");
    assert_eq!(scene.shown(), says("two"));
    assert_eq!(scene.view().map(|view| view.speaker), Some(sergeant));
}

#[test]
fn a_condition_that_is_missing_or_says_nothing_says_no() {
    let entries = ["zero", "one", "two"].map(|text| DlgNode { links: vec![to(0)], ..line(text) });
    let starts = vec![only_if(0, "missing"), only_if(1, "first"), to(2)];
    let mut scene = Scene::with(Game::K1, dlg(starts, entries.to_vec(), vec![line("Hm.")]));
    scene.start();
    assert_eq!(scene.shown(), says("two"));
}

#[test]
fn replies_that_cannot_be_chosen_come_last_in_reverse() {
    let shut = |node| DlgLink { shows_inactive: true, ..only_if(node, "no") };
    let entry = DlgNode { links: vec![shut(0), to(1), only_if(2, "no"), shut(3), only_if(4, "yes")], ..line("Well?") };
    let replies = ["a", "b", "c", "d", "e"].map(line).to_vec();
    let mut scene = Scene::with(Game::K1, dlg(vec![to(0)], vec![entry], replies));
    scene.start();
    scene.wait();
    assert_eq!(scene.shown(), asks(&["b", "e", "d", "a"]));
    let replies = scene.view().expect("a conversation").replies;
    assert_eq!(
        replies.iter().map(|reply| (reply.number, reply.is_open)).collect::<Vec<_>>(),
        [(1, true), (4, true), (3, false), (0, false)]
    );
    scene.choose(2);
    assert_eq!(scene.shown(), asks(&["b", "e", "d", "a"]), "it is only shown");
}

#[test]
fn a_reply_without_words_is_taken_by_itself() {
    let entries = vec![DlgNode { links: vec![to(0)], ..line("One.") }, DlgNode { links: vec![to(1)], ..line("Two.") }];
    let mut silent = DlgNode { links: vec![to(1)], ..line("") };
    silent.script.script = resref("first");
    let mut scene = Scene::with(Game::K1, dlg(vec![to(0)], entries, vec![silent, line("Hm.")]));
    scene.start();
    assert_eq!(scene.wait(), 60);
    assert_eq!(scene.shown(), says("Two."));
    let scripts: Vec<_> = scene.play.output.happenings().iter().map(|it| format!("{it:?}")).collect();
    assert!(scripts.iter().any(|it| it.contains("first")), "its script runs all the same: {scripts:?}");
}

#[test]
fn nobody_sees_what_the_writers_of_the_second_game_noted() {
    let entries = vec![
        DlgNode { links: vec![to(0)], ..line("One.{She turns to the camera and waits for a while}") },
        DlgNode { links: vec![to(1), to(2)], ..line("{Slowly}Two {{x}.") },
    ];
    let replies = vec![DlgNode { links: vec![to(1)], ..line("{camera 24}") }, line("{Angry} Yes."), line("{Leaves}")];
    let mut scene = Scene::with(Game::K2, dlg(vec![to(0)], entries, replies));
    scene.start();
    assert_eq!(scene.shown(), says("One."));
    assert_eq!(scene.wait(), 60, "nobody has to read the note");
    assert_eq!(scene.shown(), says("Two {x}."), "a reply that is only a note is taken by itself");
    scene.wait();
    assert_eq!(scene.shown(), asks(&["Yes.", ""]));
}

#[test]
fn a_mix_of_words_and_silence_breaks_the_conversation_off() {
    let entry = DlgNode { links: vec![to(0), to(1)], ..line("Well?") };
    let file = Dlg {
        on_end: resref("on_end"),
        on_abort: resref("on_abort"),
        ..dlg(vec![to(0)], vec![entry], vec![line(""), line("Hm.")])
    };
    let mut scene = Scene::with(Game::K1, file);
    scene.start();
    scene.wait();
    assert_eq!(scene.shown(), Shown::Nothing);
    assert!(scene.play.runs().contains(&ran("on_abort", scene.guard)));
}

#[test]
fn a_recording_decides_how_long_a_line_stays() {
    let voiced =
        |links, voice: &str, delay| DlgNode { links, voice: resref(voice), delay, ..line("A line of some length.") };
    let entries = vec![
        voiced(vec![to(0)], "voice_a", None),
        voiced(vec![to(1)], "voice_b", Some(1)),
        voiced(vec![to(2)], "missing", None),
        DlgNode { links: vec![to(3)], ..line("") },
        DlgNode { links: vec![to(4)], ..line("End.") },
    ];
    let mut replies: Vec<DlgNode> = (1..5).map(|next| DlgNode { links: vec![to(next)], ..line("") }).collect();
    replies.push(line("Hm."));
    let mut scene = Scene::with(Game::K1, dlg(vec![to(0)], entries, replies));
    scene.play.content.insert_voice(resref("voice_a"), 2500);
    scene.play.content.insert_voice(resref("voice_b"), 9000);
    scene.start();
    assert!(scene.play.output.sounds.contains(&SoundEvent::Line(Some(resref("voice_a")))));
    let mut entries = Vec::new();
    for _ in 0..4 {
        let entry = scene.view().expect("a conversation").entry;
        let mut steps = 0;
        while scene.view().is_some_and(|view| view.entry == entry) {
            scene.play.step();
            steps += 1;
        }
        entries.push(steps);
    }
    assert_eq!(entries[0], 150, "until its voice is over");
    assert_eq!(entries[1], 60, "until the delay is over that the line names, although the voice goes on");
    assert_eq!(entries[2], 180, "as long as it takes to read, because there is no such voice");
    assert_eq!(entries[3], 1, "nothing is read at once, but every line stays for a step");
}

#[test]
fn the_lines_of_a_cutscene_follow_each_other_at_once() {
    let mut entries: Vec<DlgNode> = (0..3).map(|next| DlgNode { links: vec![to(next)], ..line("Silence.") }).collect();
    entries.push(DlgNode { links: vec![to(3)], ..line("End.") });
    let mut replies: Vec<DlgNode> = (1..4).map(|next| DlgNode { links: vec![to(next)], ..line("") }).collect();
    replies.push(line("Hm."));
    let file = Dlg { is_animated_cutscene: true, ..dlg(vec![to(0)], entries, replies) };
    let mut scene = Scene::with(Game::K1, file);
    scene.start();
    assert_eq!(scene.view().map(|view| view.entry), Some(3), "all within one step");
}

#[test]
fn a_conversation_that_goes_round_ends() {
    let entries = vec![DlgNode { links: vec![to(0)], ..line("Again.") }];
    let replies = vec![DlgNode { links: vec![to(0)], ..line("") }];
    let file = Dlg { is_animated_cutscene: true, ..dlg(vec![to(0)], entries, replies) };
    let mut scene = Scene::with(Game::K1, file);
    scene.start();
    scene.play.step();
    assert_eq!(scene.shown(), Shown::Nothing);
}

#[test]
fn the_player_can_skip_a_line_unless_the_file_forbids_it() {
    let entries = vec![DlgNode { links: vec![to(0)], unskippable: true, ..line("A long line that nobody reads.") }];
    let file = dlg(vec![to(0)], entries, vec![line("Hm.")]);
    let skip = |game, file: Dlg| {
        let mut scene = Scene::with(game, file);
        scene.start();
        scene.play.step();
        scene.command(Command::SkipLine);
        (scene.shown() == asks(&["Hm."]), scene.view().expect("a conversation").can_skip)
    };
    assert_eq!(skip(Game::K1, file.clone()), (true, true), "K1 doesn't know the mark at the line");
    assert_eq!(skip(Game::K2, file.clone()), (false, false));
    assert_eq!(skip(Game::K1, Dlg { skippable: false, ..file }), (false, false));
}

#[test]
fn a_script_holds_the_conversation_up_and_lets_it_go_on() {
    let mut first = DlgNode { links: vec![to(0)], ..line("Wait.") };
    first.script.script = resref("hold");
    let mut scene = Scene::with(Game::K1, dlg(vec![to(0)], vec![first], vec![line("Hm.")]));
    scene.play.script("hold", Code::new().call(Action::ActionPauseConversation).end());
    let resume = Code::new().float(5.0).call(Action::ActionWait).call(Action::ActionResumeConversation);
    scene.play.script("resume", resume.end());
    scene.start();
    for _ in 0..600 {
        scene.play.step();
    }
    assert_eq!(scene.shown(), says("Wait."));
    assert!(scene.view().is_some_and(|view| view.is_paused));
    scene.command(Command::RunScript { script: resref("resume"), object: scene.guard });
    assert_eq!(scene.wait(), 301, "it goes on in the turn of the one who held it up, and the next step shows it");
    assert_eq!(scene.shown(), asks(&["Hm."]));
}

#[test]
fn whoever_the_conversation_waits_for_gets_through_a_crowd() {
    let mut first = DlgNode { links: vec![to(0)], ..line("I go.") };
    first.script.script = resref("hold");
    let mut scene = Scene::with(Game::K1, dlg(vec![to(0)], vec![first], vec![line("Hm.")]));
    let goal = scene.play.creature("goal", 12.0);
    let guard = scene.play.world.objects.get(scene.guard).expect("the guard").position();
    for number in 0..8 {
        let place = guard + (Vec2::from_angle(number as f32 * FRAC_PI_4) * 0.9).extend(0.0);
        let bystander = scene.play.creature("bystander", 0.0);
        scene.play.world.objects.set_position(bystander, place);
    }
    let goal_by_tag = Code::new().int(0).string("goal").call(Action::GetObjectByTag);
    let hold = Code::new().call(Action::ActionPauseConversation).float(1.0).int(1).with_call(goal_by_tag);
    let hold = hold.call(Action::ActionMoveToObject).call(Action::ActionResumeConversation);
    scene.play.script("hold", hold.end());
    scene.start();
    for _ in 0..60 * 20 {
        scene.play.step();
    }
    assert_eq!(scene.shown(), asks(&["Hm."]));
    let place = |id: ObjectId| scene.play.world.objects.get(id).expect("somebody").position();
    assert!(place(scene.guard).distance(place(goal)) < 2.0);
}

#[test]
fn a_conversation_goes_on_when_a_state_takes_the_tasks_of_whoever_held_it_up() {
    let mut first = DlgNode { links: vec![to(0)], ..line("Argh!") };
    first.script.script = resref("hold");
    let mut scene = Scene::with(Game::K1, dlg(vec![to(0)], vec![first], vec![line("Hm.")]));
    let hold = Code::new().call(Action::ActionPauseConversation).float(60.0).call(Action::ActionWait);
    scene.play.script("hold", hold.call(Action::ActionResumeConversation).end());
    scene.start();
    (0..120).for_each(|_| drop(scene.play.step()));
    assert!(scene.view().is_some_and(|view| view.is_paused));
    let horror =
        Code::new().float(0.0).object(0).call(Action::EffectHorrified).int(2).call(Action::ApplyEffectToObject);
    scene.play.printed(scene.guard, horror);
    (0..2).for_each(|_| drop(scene.play.step()));
    assert_eq!(scene.shown(), asks(&["Hm."]));
}

#[test]
fn everybody_in_the_area_hears_of_a_good_end() {
    let file = Dlg {
        on_end: resref("on_end"),
        on_abort: resref("on_abort"),
        ..dlg(vec![to(0)], vec![DlgNode { links: vec![to(0)], ..line("Hm.") }], vec![line("Bye.")])
    };
    let mut scene = Scene::with(Game::K1, file);
    let chest = scene.play.place(Kind::Placeable(Box::default()), "chest", 3.0);
    let door = scene.play.place(Kind::Door(Box::default()), "door", 4.0);
    for id in [scene.guard, chest, door] {
        scene.play.hook(id, Hook::EndDialogue, "heard");
    }
    scene.start();
    scene.wait();
    let (guard, step) = (scene.guard, scene.choose(0));
    assert_eq!(step, [ran("on_end", guard), ran("heard", guard), ran("heard", chest)], "doors don't");
    assert_eq!(scene.play.step(), [], "the picture changed with the replies, so a voice counts as heard");
    assert!(scene.play.world.dialogue.talk().is_none());
}

/// After a line with a voice the original has asked for it since the last change of the picture.
#[test]
fn the_script_for_a_bad_end_runs_after_the_last_choice_too() {
    let entry = DlgNode { links: vec![to(0)], voice: resref("voice_a"), ..line("Hm.") };
    let file = Dlg {
        on_end: resref("on_end"),
        on_abort: resref("on_end"),
        ..dlg(vec![to(0)], vec![entry], vec![line("Bye.")])
    };
    let mut scene = Scene::with(Game::K1, file);
    scene.play.content.insert_voice(resref("voice_a"), 100);
    scene.start();
    scene.wait();
    scene.play.step();
    assert_eq!(scene.choose(0), [ran("on_end", scene.guard), ran("on_end", scene.guard)]);
    assert_eq!(scene.play.step(), []);
}

/// As with Kreia, who wakes up on Peragus (101kreia of K2).
#[test]
fn somebody_whom_the_last_reply_tells_to_talk_begins_at_once() {
    let mut bye = line("Bye.");
    bye.script.script = resref("next");
    let mut scene =
        Scene::with(Game::K1, dlg(vec![to(0)], vec![DlgNode { links: vec![to(0)], ..line("Hm.") }], vec![bye]));
    let other = dlg(vec![to(0)], vec![DlgNode { links: vec![to(0)], ..line("Now me.") }], vec![line("What?")]);
    scene.play.content.insert(ResId::new(resref("other"), ResType::DLG), other);
    scene.play.creature("friend", 2.0);
    let mut talk = Code::new().int(0);
    for _ in 0..6 {
        talk = talk.string("");
    }
    let talk = talk.int(0).int(0).int(0).string("other").call(Action::GetFirstPC);
    let friend = Code::new().int(0).string("friend").call(Action::GetObjectByTag);
    let next = Code::new().piece(talk.call(Action::ActionStartConversation)).with_call(friend);
    scene.play.script("next", next.call(Action::AssignCommand).end());
    scene.start();
    scene.wait();
    scene.choose(0);
    assert_eq!(scene.shown(), says("Now me."));
}

#[test]
fn a_line_that_nobody_can_answer_is_only_a_bubble() {
    let mut entry = line("Move along!");
    entry.script.script = resref("first");
    let file = dlg(vec![to(0)], vec![entry], Vec::new());
    let file = Dlg { kind: 0, on_end: resref("on_end"), on_abort: resref("on_abort"), ..file };
    let mut scene = Scene::with(Game::K1, file.clone());
    scene.play.hook(scene.guard, Hook::EndDialogue, "heard");
    let runs = scene.start();
    let scripts = ["on_end", "heard", "first", "on_abort"].map(|script| ran(script, scene.guard));
    assert_eq!(runs[2..], scripts);
    assert_eq!(scene.shown(), Shown::Nothing);
    let bark = |scene: &Scene| view(&scene.play.world, &scene.play.content, &scene.play.output).bark;
    assert_eq!(bark(&scene).map(|bark| (bark.speaker, bark.text)), Some((scene.guard, "Move along!".into())));
    let steps = (0..1000).take_while(|_| {
        scene.play.step();
        bark(&scene).is_some()
    });
    assert_eq!(steps.count(), 132, "2.21 seconds for eleven letters");
    assert!(!scene.play.world.dialogue.is_active());

    let mut scene = Scene::with(Game::K1, Dlg { kind: 2, ..file });
    scene.start();
    assert_eq!(scene.shown(), says("Move along!"), "unless the file says that it is a real conversation");
}

#[test]
fn a_bubble_is_read_close_by_and_only_without_a_conversation() {
    let mut scene = Scene::with(
        Game::K1,
        dlg(vec![to(0)], vec![DlgNode { links: vec![to(0)], ..line("Hm.") }], vec![line("Bye.")]),
    );
    let far = scene.play.creature("far", 7.0);
    let bark = |scene: &Scene| view(&scene.play.world, &scene.play.content, &scene.play.output).bark;
    let shout = Code::new().int(5).object(0).call(Action::BarkString);
    scene.play.printed(scene.guard, shout.clone());
    assert!(bark(&scene).is_some());
    scene.play.printed(far, shout.clone());
    scene.play.step();
    assert!(bark(&scene).is_none(), "it took the bubble, but it is too far away");
    scene.start();
    scene.play.printed(scene.guard, shout);
    assert!(bark(&scene).is_none());
}

#[test]
fn two_conditions_of_kotor_2_and_their_numbers() {
    // Says whether its first number is 7.
    let is_seven = Code::new().int(7).int(1).call(Action::GetScriptParameter).equal().end();
    let mut link = only_if(0, "seven");
    link.condition.action.parameters[0] = 7;
    link.second_condition.action.script = resref("seven");
    let opens = |link: DlgLink, game| {
        let entries =
            vec![DlgNode { links: vec![to(0)], ..line("Open.") }, DlgNode { links: vec![to(0)], ..line("Shut.") }];
        let mut scene = Scene::with(game, dlg(vec![link, to(1)], entries, vec![line("Hm.")]));
        scene.play.script("seven", is_seven.clone());
        let runs = scene.start();
        (scene.shown() == says("Open."), runs.len() - 2)
    };
    assert_eq!(opens(link.clone(), Game::K2), (false, 2), "the first says yes, the second no");
    assert_eq!(opens(DlgLink { is_either: true, ..link.clone() }, Game::K2), (true, 2), "one is enough");
    let mut both = link.clone();
    both.second_condition.is_inverted = true;
    assert_eq!(opens(both, Game::K2), (true, 2));
    let mut only_second = link.clone();
    only_second.condition.action.script = resref("");
    assert_eq!(opens(only_second, Game::K2), (false, 1));
}

#[test]
fn texts_have_the_names_in_them() {
    let words = "<CUSTOM10>, <<b> <Sir/Madam> <FirstName> <FullName> of level <Level> <foo>";
    let entry = DlgNode { links: vec![to(0)], ..line(words) };
    let mut scene = Scene::with(Game::K1, dlg(vec![to(0)], vec![entry], vec![line("Bye, <CUSTOM9>.")]));
    scene.play.rows("stringtokens", "token actioncode\n0 Level 10\n1 FirstName 3\n2 FullName 2");
    let words = |text: &str| LocString { strref: None, texts: vec![(0, text.as_bytes().to_vec())] };
    let player = scene.play.object(scene.player);
    player.name = words("Ann");
    player.creature_mut().expect("a creature").last_name = words("Ost");
    for number in [9, 10] {
        let set = Code::new().string("Hello").int(number).call(Action::SetCustomToken);
        scene.play.printed(scene.guard, set);
    }
    scene.start();
    assert_eq!(scene.shown(), says("Hello, <b> <UNRECOGNIZED TOKEN> Ann Ann Ost of level 0 <UNRECOGNIZED TOKEN>"));
}

#[test]
fn whoever_fights_meanwhile_still_says_his_next_line() {
    let by_other = |text| DlgNode { speaker: "other".into(), ..line(text) };
    let entries = vec![DlgNode { links: vec![to(0)], ..by_other("One.") }, by_other("Two.")];
    let mut scene = Scene::with(Game::K1, dlg(vec![to(0)], entries, vec![DlgNode { links: vec![to(1)], ..line("") }]));
    let other = scene.play.creature("other", 2.0);
    scene.start();
    assert_eq!(scene.shown(), says("One."));
    let has_part = |scene: &Scene| scene.play.world.dialogue.has_part(other);
    assert!(has_part(&scene));
    scene.play.act(|ctx| dialogue::drop_out(ctx, other));
    assert!(!has_part(&scene));
    scene.wait();
    assert_eq!((scene.shown(), has_part(&scene)), (says("Two."), true));
}

#[test]
fn a_line_waits_a_little_for_somebody_who_isnt_there() {
    let mut entry = DlgNode { links: vec![to(0)], ..line("Hm.") };
    entry.animations.push(ke_formats::dlg::DlgAnimation { participant: "actor".into(), animation: 1 });
    let file = dlg(vec![to(0)], vec![entry], vec![line("Bye.")]);
    let mut scene = Scene::with(Game::K1, file.clone());
    scene.start();
    assert_eq!(scene.shown(), Shown::Nothing);
    assert_eq!(scene.wait(), 90, "a second and a half");
    let mut scene = Scene::with(Game::K1, file);
    scene.start();
    scene.play.step();
    scene.play.creature("Actor", 2.0);
    assert_eq!(scene.wait(), 1);
}

#[test]
fn the_player_is_told_of_gains_when_the_talk_is_over() {
    let mut scene = Scene::with(
        Game::K1,
        dlg(vec![to(0)], vec![DlgNode { links: vec![to(0)], ..line("Take this.") }], vec![line("Thanks.")]),
    );
    scene.start();
    scene.wait();
    summary::note(&mut scene.play.world, News::Credits(100));
    let told = |scene: &Scene| view(&scene.play.world, &scene.play.content, &scene.play.output).summary.number;
    for _ in 0..60 {
        scene.play.step();
    }
    assert_eq!((scene.shown(), told(&scene)), (asks(&["Thanks."]), 0));
    scene.choose(0);
    for _ in 0..20 {
        scene.play.step();
    }
    assert_eq!((scene.shown(), told(&scene)), (Shown::Nothing, 1));
}

#[test]
fn enemies_do_nothing_meanwhile_and_whoever_fights_leaves() {
    let file = Dlg {
        on_abort: resref("on_abort"),
        ..dlg(vec![to(0)], vec![DlgNode { links: vec![to(0)], ..line("Hm.") }], vec![line("Bye.")])
    };
    let mut scene = Scene::with(Game::K1, file);
    let factions = "2DA V2.0\n\nlabel hostile friendly\n0 Player 0 100\n1 Hostile 100 0\n2 Friendly 0 100\n";
    scene.play.world.factions = ke_game::faction::Factions::read(&TwoDa::read(factions.as_bytes()).expect("a table"));
    let [foe, friend] = [("foe", 1), ("friend", 2)].map(|(tag, faction)| {
        let id = scene.play.creature(tag, 2.0);
        scene.play.world.objects.get_mut(id).expect("it is there").faction = faction;
        id
    });
    scene.start();
    let wait = Code::new().float(9.0).call(Action::ActionWait);
    let tasks =
        |scene: &Scene, id: ObjectId| scene.play.world.objects.get(id).map(|it: &Object| it.tasks.waiting().len());
    for id in [foe, friend] {
        scene.play.printed(id, wait.clone());
    }
    scene.play.step();
    assert_eq!((tasks(&scene, foe), tasks(&scene, friend)), (Some(0), Some(1)));

    let (guard, player) = (scene.guard, scene.player);
    assert_eq!(scene.play.act(|ctx| dialogue::drop_out(ctx, friend)), [], "it had no part in it");
    assert_eq!(scene.play.act(|ctx| dialogue::drop_out(ctx, player)), [ran("on_abort", guard)]);
    assert!(!scene.play.world.dialogue.is_active());
}

#[test]
fn listeners_hear_words_that_fit_their_pattern() {
    let mut scene = Scene::new(Game::K1);
    let near = scene.play.place(Kind::Placeable(Box::default()), "near", 2.0);
    let far = scene.play.place(Kind::Placeable(Box::default()), "far", 5.0);
    for id in [near, far] {
        let ears = &mut scene.play.world.objects.get_mut(id).expect("it is there").ears;
        ears.open = true;
        ears.listen_for("other".into(), 3);
        ears.listen_for("**help**".into(), 4);
        scene.play.hook(id, Hook::Dialogue, "heard");
    }
    let say = |volume: i32, words: &str| Code::new().int(volume).string(words).call(Action::SpeakString).end();
    let mut hear = |volume: i32, words: &str| {
        scene.play.script("say", say(volume, words));
        scene.play.obey(Command::RunScript { script: resref("say"), object: scene.guard })
    };
    let said = ran("say", scene.guard);
    assert_eq!(hear(0, "I need HELP now"), [said.clone(), ran("heard", near), ran("heard", far)]);
    assert_eq!(hear(1, "help"), [said.clone(), ran("heard", near)], "a whisper is heard within three metres");
    assert_eq!(hear(0, "hello"), [said]);
    let heard = &scene.play.world.objects.get(near).expect("it is there").talker.heard;
    assert_eq!((heard.speaker, heard.pattern), (scene.guard, 4));
}

#[test]
fn the_state_of_a_conversation_is_stored() {
    let entry = DlgNode { links: vec![to(0), to(1)], ..line("Hm.") };
    let mut scene = Scene::with(Game::K2, dlg(vec![to(0)], vec![entry], vec![line("a"), line("b")]));
    scene.start();
    scene.wait();
    let copy = ke_game::World::restore(&scene.play.world.store()).expect("it is whole");
    assert_eq!(copy, scene.play.world);
    let input = StepInput { commands: vec![Command::ChooseReply { index: 1 }], ..StepInput::default() };
    let mut worlds = [copy, scene.play.world];
    for world in &mut worlds {
        step(world, &scene.play.content, &input, &mut scene.play.output);
    }
    assert_eq!(worlds[0].hash(), worlds[1].hash());
}
