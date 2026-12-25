//! Conversations that are made up in code: who says what when, and which scripts run for it.

mod common;

use common::{Code, Play, nothing, ran, resref};
use ke_formats::dlg::{Dlg, DlgLink, DlgNode};
use ke_formats::gff::{LocString, Struct};
use ke_formats::{CodePage, Game, ResId, ResType, TwoDa};
use ke_frame::{Command, ConversationView, ObjectId, PlayerAction, SoundEvent, StepInput};
use ke_game::object::{Hook, Kind, Object};
use ke_game::party::summary::{self, News};
use ke_game::{dialogue, step, view};
use ke_script::Action;

/// What the scripts of the games write for no object.
const NOBODY: u32 = 1;

/// What the player can read, and whether the line is spoken or the player is asked.
#[derive(Debug, PartialEq)]
enum Shown {
    Nothing,
    Line(String),
    Replies(Vec<String>),
}

fn line(text: &str) -> DlgNode {
    let text = LocString { strref: None, texts: vec![(0, text.as_bytes().to_vec())] };
    DlgNode { text, delay: None, ..DlgNode::read(&Struct::default(), CodePage::Western) }
}

fn to(node: usize) -> DlgLink {
    let empty = DlgNode::read(&Struct::default(), CodePage::Western).script;
    let condition = ke_formats::dlg::DlgCondition { action: empty, is_inverted: false };
    let second_condition = condition.clone();
    DlgLink { node, condition, second_condition, is_either: false, shows_inactive: false }
}

fn only_if(node: usize, script: &str) -> DlgLink {
    let mut link = to(node);
    link.condition.action.script = resref(script);
    link
}

/// A file that says that it is a conversation even when it has a single line.
fn dlg(starts: Vec<DlgLink>, entries: Vec<DlgNode>, replies: Vec<DlgNode>) -> Dlg {
    Dlg { kind: 2, starts, entries, replies, ..Dlg::read(&Struct::default(), CodePage::Western) }
}

/// A guard one metre from the player's character, who has a conversation with the player.
struct Scene {
    play: Play,
    player: ObjectId,
    guard: ObjectId,
}

impl Scene {
    fn new(game: Game) -> Self {
        let mut play = Play::new(game);
        let player = play.player(0.0);
        let guard = play.creature("guard", 1.0);
        let begin = Code::new().object(NOBODY).string("").call(Action::BeginConversation);
        play.script("k_hen_dialogue01", begin.end());
        for (script, answer) in [("yes", 1), ("no", 0)] {
            play.script(script, Code::new().int(answer).end());
        }
        for script in ["first", "second", "third", "on_end", "on_abort", "heard"] {
            play.script(script, nothing());
        }
        Self { play, player, guard }
    }

    fn with(game: Game, dlg: Dlg) -> Self {
        let mut scene = Self::new(game);
        scene.play.content.insert(ResId::new(resref("talk"), ResType::DLG), dlg);
        scene
    }

    /// Lets the guard start the conversation, and gives back which scripts ran in that step.
    fn start(&mut self) -> Vec<(String, ObjectId)> {
        let mut code = Code::new().int(0);
        for _ in 0..6 {
            code = code.string("");
        }
        let code = code.int(0).int(0).int(0).string("talk").call(Action::GetFirstPC);
        self.play.script("start", code.call(Action::ActionStartConversation).end());
        self.command(Command::RunScript { script: resref("start"), object: self.guard })
    }

    fn command(&mut self, command: Command) -> Vec<(String, ObjectId)> {
        self.play.obey(command)
    }

    fn choose(&mut self, index: u8) -> Vec<(String, ObjectId)> {
        self.command(Command::ChooseReply { index })
    }

    fn view(&self) -> Option<ConversationView> {
        view(&self.play.world, &self.play.content, &self.play.output).conversation
    }

    fn shown(&self) -> Shown {
        match self.view() {
            None => Shown::Nothing,
            Some(view) if view.is_spoken => Shown::Line(view.line),
            Some(view) => Shown::Replies(view.replies.into_iter().map(|reply| reply.text).collect()),
        }
    }

    /// Makes steps until the player reads something else, and gives back their number.
    fn wait(&mut self) -> u32 {
        let before = self.shown();
        for steps in 1..10_000 {
            self.play.step();
            if self.shown() != before {
                return steps;
            }
        }
        panic!("{before:?} for 10,000 steps");
    }
}

fn says(text: &str) -> Shown {
    Shown::Line(text.to_owned())
}

fn asks(replies: &[&str]) -> Shown {
    Shown::Replies(replies.iter().map(|reply| (*reply).to_owned()).collect())
}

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
    assert_eq!(scene.choose(0), [ran("on_end", scene.guard)]);
    assert_eq!(scene.play.step(), [ran("on_end", scene.guard)]);
    assert_eq!(scene.play.step(), []);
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
    let entry = DlgNode { links: vec![to(0)], ..line("<CUSTOM10>, <<b> <Sir/Madam> of level <Level> <foo>") };
    let mut scene = Scene::with(Game::K1, dlg(vec![to(0)], vec![entry], vec![line("Bye, <CUSTOM9>.")]));
    let table =
        "2DA V2.0\n\ntoken actioncode default strref1 strref2 strref3 strref4\n0 Level 10 x **** **** **** ****\n";
    scene
        .play
        .content
        .insert(ResId::new(resref("stringtokens"), ResType::TWO_DA), TwoDa::read(table.as_bytes()).expect("a table"));
    for number in [9, 10] {
        let set = Code::new().string("Hello").int(number).call(Action::SetCustomToken);
        scene.play.printed(scene.guard, set);
    }
    scene.start();
    assert_eq!(scene.shown(), says("Hello, <b> <UNRECOGNIZED TOKEN> of level 0 <UNRECOGNIZED TOKEN>"));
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
