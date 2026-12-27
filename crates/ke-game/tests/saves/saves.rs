//! Loading saves of the original.

use std::collections::BTreeMap;
use std::env;
use std::path::Path;

use crate::common::saved::{PLAYER, fields, gff, list, new_module, object, read, save_files, saves, text};
use crate::common::{Code, Play, resref};
use ke_formats::gff::{Gff, Value};
use ke_formats::{Game, Install};
use ke_frame::{Lesson, NoticeView, PazaakCard, QuestOrder, StepInput, TalkView};
use ke_game::area::Destination;
use ke_game::object::{Hook, Kind, Object, ObjectType};
use ke_game::save::{LoadError, OriginalSave};
use ke_game::{Content, Output, World, module, step, view};
use ke_math::Vec3;
use ke_script::{Action, Fault};

fn play(files: &BTreeMap<&str, Vec<u8>>) -> Play {
    let save = read(files).expect("a whole save");
    let content = new_module(save.module().as_str());
    let world = save.world(&content).expect("a whole world");
    let mut play = Play { world, content, output: Output::recording() };
    let print = Code::new().call(Action::GetEnteringObject).call(Action::GetTag).call(Action::PrintString);
    play.script("enter", print.call(Action::GetLoadFromSaveGame).call(Action::PrintInteger).end());
    play.script("spawn", Code::new().object(0).call(Action::GetTag).call(Action::PrintString).end());
    play
}

fn one(world: &World, tag: &str) -> Object {
    let [id] = *world.objects.by_tag(tag.as_bytes()) else { panic!("there isn't exactly one {tag}") };
    world.objects.get(id).expect("it is there").clone()
}

#[test]
fn a_save_becomes_a_world() {
    let mut play = play(&save_files());
    let world = &play.world;
    assert_eq!((world.module.name, world.clock.time_of_day().hour), (resref("first"), 3));
    let (guard, cook, gate) = (one(world, "guard"), one(world, "cook"), one(world, "gate"));
    let player = world.party.player;
    assert_eq!((guard.hit_points, guard.max_hit_points, guard.commandable), (7, 20, false));
    assert_eq!([0, 1, 95].map(|switch| guard.locals.switch(switch)), [1, 0, i32::MIN]);
    assert_eq!((guard.locals.number(1), guard.ears.patterns.clone()), (200, vec![(9, "help".into())]));
    let noticed = &guard.creature().expect("a creature").routine.senses;
    assert_eq!([cook.id(), player].map(|id| noticed.of(id)), [None; 2], "everybody looks around anew");
    assert_eq!(guard.tasks.waiting().len(), 2, "what nobody knows is left out");
    assert_eq!(gate.position(), Vec3::new(9.0, 0.0, 0.0));
    assert!(world.area.restricted && world.area.unescapable);
    assert_eq!(
        (world.factions.standing(0, 1), world.factions.standing(2, 1), world.factions.standing(1, 2)),
        (5, 60, 100)
    );
    assert_eq!(world.globals.get("done"), Some(&ke_game::Global::Boolean(true)));
    assert_eq!(world.globals.get("of_a_mod"), Some(&ke_game::Global::Number(-1)));

    let supplies = &world.supplies;
    let tags = supplies.items.items().iter().map(|id| world.objects.get(*id).expect("an item"));
    let tags: Vec<_> = tags.map(|item| (item.tag().to_string(), item.item().expect("an item").count)).collect();
    assert_eq!(tags, [("medpac".to_owned(), 3), ("armband".to_owned(), 1)], "in the order of the save");
    assert_eq!((supplies.purse.credits, supplies.cards[0], supplies.price_factors.len()), (250, 4, 1));
    assert_eq!(world.party.lessons, [0, 17].map(Lesson), "a bit for each lesson, eight in a byte");
    assert_eq!(one(world, "blaster").item().expect("an item").holder, guard.id());
    assert_eq!(world.campaign.played(), 77);

    // The guard was alive when the game was saved, the cook wasn't yet. Companions come to life every time.
    let mut printed = Vec::new();
    for _ in 0..5 {
        play.step();
        printed.append(&mut play.output.printed);
    }
    let expected = ["friend", "pilot", "cook", "", "1"];
    assert_eq!(printed, expected, "the player comes in once more, and scripts can tell why");
    let object = play.world.objects.get(player).expect("it is there");
    assert_eq!((object.position().x, object.orientation, object.hit_points), (5.0, Vec3::Y, 12));

    // The clock goes on where it was, so the event comes half a minute after loading, and the task after a minute.
    let mut late = Vec::new();
    for steps in 6..3700 {
        play.step();
        late.extend(play.output.printed.drain(..).map(|text| (steps / 60, text)));
    }
    assert_eq!(late, [(30, "late".into()), (30, "guard".into()), (60, "then".into()), (60, "blaster".into())]);
}

#[test]
fn the_party_comes_back_as_it_was() {
    let mut play = play(&save_files());
    let world = &play.world;
    let party = &world.party;
    let (friend, pilot) = (one(world, "friend"), one(world, "pilot"));
    assert_eq!(party.members(), [friend.id(), pilot.id(), party.player], "whoever led goes on leading");
    assert_eq!((party.joined(), friend.position().x), (&[1, 4][..], 6.0));
    assert_eq!((friend.hit_points, friend.max_hit_points), (25, 40));
    assert_eq!((pilot.hit_points, pilot.remains.is_lying), (-3, true), "nobody gets up because a game is loaded");
    assert_eq!(world.objects.by_tag(b"smith"), [], "it waits somewhere");
    let can_come = |number: usize| (party.companions[number].available, party.companions[number].selectable);
    assert_eq!([0, 1, 2, 4].map(can_come), [(false, 1), (true, 1), (true, 0), (true, 1)]);
    let own = friend.creature().expect("a creature");
    let [blaster] = *own.goods.carried.items() else { panic!("it has one item") };
    assert_eq!(world.objects.get(blaster).expect("an item").tag().to_string(), "blaster_of_its_own");
    assert_eq!((party.experience, own.membership.brought_experience, party.style), (1500, 300, 2));
    let planets = [0, 1, 2].map(|number| (party.galaxy.planets[number].is_known, party.galaxy.planets[number].is_open));
    assert_eq!((planets, party.galaxy.chosen), ([(false, false), (true, false), (true, true)], Some(2)));

    assert_eq!(world.minigame.pazaak.side_deck[..2], [Some(PazaakCard::Minus(2)), None]);
    assert_eq!(world.messages.view(), [NoticeView { text: "a warning".into(), is_warning: true }]);
    let said = TalkView { speaker: "Cook".into(), line: "Soup is ready.".into() };
    assert_eq!(view(world, &play.content, &play.output).menu.talk, [said]);
    assert_eq!(["later", "first", "never"].map(|tag| world.journal.state(tag.as_bytes())), [30, 10, 0]);
    let since = world.journal.quests().map(|quest| (quest.number, quest.since.millis(), quest.is_new));
    assert_eq!(since.collect::<Vec<_>>(), [(1, 9000, false), (2, 500, false)]);
    assert_eq!(world.journal.open.order, QuestOrder::Name);

    for _ in 0..30 {
        play.step();
    }
    let friend = play.world.party.leader();
    assert_eq!(
        play.world.objects.get(friend).expect("it is there").position().x,
        6.0,
        "nobody gathers around the player"
    );
}

#[test]
fn both_modules_have_the_same_numbers_in_the_save_but_not_in_the_world() {
    let mut play = play(&save_files());
    for _ in 0..5 {
        play.step();
    }
    let first = one(&play.world, "guard").id();
    play.world.destination = Some(Destination::entry(resref("second")));
    play.content = new_module("second");
    play.script("spawn", Code::new().end());
    play.script("enter", Code::new().call(Action::GetLoadFromSaveGame).call(Action::PrintInteger).end());
    let destination = play.world.destination.clone().expect("it was just set");
    module::open(&mut play.world, &play.content, &destination).expect("the module opens");
    let guard = one(&play.world, "guard");
    assert!(guard.id() != first, "{first}");
    let mut printed = Vec::new();
    for _ in 0..5 {
        play.step();
        printed.append(&mut play.output.printed);
    }
    assert_eq!(printed, ["0"], "nobody loads a game by walking");
}

#[test]
fn whoever_was_noticed_is_new_when_the_party_comes_back() {
    let mut play = play(&save_files());
    let guard = one(&play.world, "guard").id();
    play.object(guard).creature_mut().expect("a creature").routine.senses.sight = 20.0;
    let has_noticed = |play: &Play| {
        let (guard, cook) = (one(&play.world, "guard"), one(&play.world, "cook").id());
        guard.creature().expect("a creature").routine.senses.of(cook).is_some()
    };
    for _ in 0..1200 {
        play.step();
    }
    assert!(has_noticed(&play));
    for name in ["second", "first"] {
        play.content = new_module(name);
        let destination = Destination::entry(resref(name));
        module::open(&mut play.world, &play.content, &destination).expect("the module opens");
        assert!(!has_noticed(&play), "in {name}");
        for _ in 0..5 {
            play.step();
        }
    }
}

/// In a loaded game the player's character comes to life, takes the lead from the companions and only then arrives. Until then
/// scripts find nobody in the party, and nobody follows.
#[test]
fn the_player_takes_the_lead_of_a_loaded_party() {
    let mut files = save_files();
    let mut table = Gff::read(&files["PARTYTABLE.res"]).expect("a party table");
    let Some(Value::List(members)) = table.root.get_mut("PT_MEMBERS") else { panic!("it has members") };
    members.iter_mut().for_each(|member| member.set("PT_IS_LEADER", Value::U8(0)));
    files.insert("PARTYTABLE.res", table.write());
    let mut play = play(&files);
    let trigger =
        play.ground(Kind::Trigger(Box::default()), "trigger", &[(4.0, -1.0), (6.0, -1.0), (6.0, 1.0), (4.0, 1.0)]);
    play.hook(trigger, Hook::Enter, "trigger");
    play.hook(play.world.party.player, Hook::Spawn, "life");
    let tell = |what: &str| {
        let code = Code::new().string(what).call(Action::PrintString);
        let code = code.call(Action::GetPartyMemberCount).call(Action::PrintInteger);
        code.object(0).call(Action::GetCurrentAction).call(Action::PrintInteger)
    };
    play.script("life", tell("life").call(Action::ActionFollowLeader).end());
    for name in ["spawn", "k_hen_leadchng", "trigger", "enter"] {
        play.script(name, tell(name).end());
    }
    let mut printed = Vec::new();
    for _ in 0..5 {
        play.step();
        printed.append(&mut play.output.printed);
    }
    let said: Vec<_> = printed.chunks(3).map(|said| said.join(" ")).collect();
    // 38 is following the leader, 65534 is nothing. The fallen pilot and the cook come to life like the friend.
    let expected = [
        "spawn 0 65534",
        "life 0 65534",
        "spawn 0 65534",
        "spawn 0 65534",
        "k_hen_leadchng 0 38",
        "trigger 3 65534",
        "enter 3 65534",
    ];
    assert_eq!(said, expected);
    let friend = one(&play.world, "friend").id();
    let action = Code::new().object(0).call(Action::GetCurrentAction).call(Action::PrintInteger);
    assert_eq!(play.printed(friend, action.end()), ["38"], "now it follows");
}

#[test]
fn a_loaded_game_goes_on_with_the_time_of_each_module() {
    let mut play = play(&save_files());
    let hour = |world: &World| world.clock.time_of_day().hour;
    let mut open = |name: &str| {
        module::open(&mut play.world, &new_module(name), &Destination::entry(resref(name))).expect("the module opens");
        hour(&play.world)
    };
    assert_eq!(["third", "second", "first", "third"].map(&mut open), [0, 3, 3, 0]);
}

#[test]
fn an_automatic_save_goes_on_with_the_journey() {
    let mut files = save_files();
    let journey = [
        ("STARTWAYPOINT", text("gate")),
        ("TIME_YEAR", Value::U32(0)),
        ("TIME_MONTH", Value::U8(1)),
        ("TIME_DAY", Value::U8(2)),
        ("TIME_HOUR", Value::U8(4)),
    ];
    let information = [
        ("LASTMODULE", text("second")),
        ("PCAUTOSAVE", Value::U8(1)),
        ("AUTOSAVEPARAMS", Value::Struct(fields(0, &journey))),
    ];
    let player = object(48_813, PLAYER, "", 5.0, &[("CurrentHitPoints", Value::I16(12))]);
    files.insert("savenfo.res", gff(&information));
    files.insert("pifo.ifo", gff(&[("Mod_PlayerList", list([player]))]));
    let mut play = play(&files);
    assert_eq!((play.world.module.name, play.world.clock.time_of_day().hour), (resref("second"), 4));
    let mut printed = Vec::new();
    for _ in 0..5 {
        play.step();
        printed.append(&mut play.output.printed);
    }
    assert_eq!(printed.last().map(String::as_str), Some("0"), "the party arrives as it would without the save");
    let player = play.world.objects.get(play.world.party.player).expect("it is there");
    assert_eq!(player.position(), Vec3::ZERO, "the entry of the module, not the place where it left the last one");
}

#[test]
fn a_damaged_save_is_an_error() {
    let files = save_files();
    for name in ["savenfo.res", "PARTYTABLE.res", "GLOBALVARS.res", "SAVEGAME.sav"] {
        let mut missing = files.clone();
        missing.remove(name);
        assert!(matches!(read(&missing), Err(LoadError::File(_))), "{name}");
    }
    let nameless = BTreeMap::from([("savenfo.res", gff(&[]))]);
    assert!(matches!(read(&nameless), Err(LoadError::Lacks("module"))));

    let whole = &files["SAVEGAME.sav"];
    for length in (0..whole.len()).step_by(211) {
        let mut cut = files.clone();
        cut.insert("SAVEGAME.sav", whole[..length].to_vec());
        assert!(read(&cut).is_err(), "{length} bytes");
    }
    // Wrong bytes give another world or an error, but never a panic.
    let content = new_module("first");
    for place in (0..whole.len()).step_by(37) {
        let mut wrong = files.clone();
        let mut bytes = whole.clone();
        bytes[place] ^= 0x55;
        wrong.insert("SAVEGAME.sav", bytes);
        if let Ok(save) = read(&wrong) {
            let _ = save.world(&content);
        }
    }
}

/// KOTOR_SAVES names a folder with saves of the first game. Every one becomes a world that goes on for some seconds.
#[test]
#[ignore = "needs KOTOR_INSTALL and KOTOR_SAVES"]
fn the_player_s_own_saves_go_on() {
    let (Some(folder), Some(install)) = (env::var_os("KOTOR_SAVES"), env::var_os("KOTOR_INSTALL")) else {
        eprintln!("KOTOR_SAVES or KOTOR_INSTALL isn't set, no saves were read");
        return;
    };
    let install = Install::open(install).expect("the game");
    let texts = std::sync::Arc::new(install.talk_table().expect("the texts"));
    let mut folders = Vec::new();
    saves(Path::new(&folder), &mut folders);
    assert!(!folders.is_empty(), "there are no saves");
    // A folder can hold hundreds, and those next to each other are much alike.
    let few = folders.len().div_ceil(40);
    for folder in folders.iter().step_by(few) {
        let save = OriginalSave::read(folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
        let mut resources = install.resources().clone();
        resources.mount_module(save.module(), None).expect("the module");
        let content = Content::read(Game::K1, std::sync::Arc::clone(&texts), &resources).expect("readable files");
        let mut world = save.world(&content).unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
        let creatures = world.objects.of_type(ObjectType::Creature).count();
        assert!(creatures > 0 && world.objects.placed().len() > creatures, "{}", folder.display());
        let mut output = Output::default();
        for _ in 0..600 {
            step(&mut world, &content, &StepInput::default(), &mut output);
            for error in &output.failed {
                assert!(matches!(error.fault, Fault::Refused(_)), "{}: {error}", folder.display());
            }
            if world.destination.is_some() {
                break;
            }
        }
        let same = World::restore(&world.store()).expect("a whole file");
        assert_eq!(same.hash(), world.hash());
    }
    println!("{} of {} saves went on", folders.len().div_ceil(few), folders.len());
}
