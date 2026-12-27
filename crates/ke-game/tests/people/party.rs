//! Who can come along, who does, who leads, and who plays the player's character.

use crate::common;
use crate::common::goods::{MEDPAC, SWORD, VEIL};
use crate::common::{Code, Play, resref};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{Game, ResId, ResType, TwoDa};
use ke_frame::{
    ChoiceOfParty, Command, Gains, Lesson, ObjectId, PartyCommand, PlanetCommand, StepInput, VisitView, Words,
};
use ke_game::ai::Senses;
use ke_game::module::Stage;
use ke_game::movement::Order;
use ke_game::object::{Hook, Object};
use ke_game::party::summary::{self, News};
use ke_game::party::{lead_next_living, stealth};
use ke_game::task::Task;
use ke_game::{Happening, Level, party, step, view};
use ke_math::Vec3;
use ke_rules::Skill;
use ke_script::Action;

/// A template with this tag and these hit points.
fn add_template(play: &mut Play, name: &str, points: i16) {
    let mut fields = Struct::new(u32::MAX);
    fields.set("Tag", Value::String(name.as_bytes().to_vec()));
    for label in ["CurrentHitPoints", "HitPoints"] {
        fields.set(label, Value::I16(points));
    }
    play.content.add(ResId::new(resref(name), ResType::UTC), Gff::new(*b"UTC ", fields).write());
}

/// Runs an action with numbers on the player's character and gives back the number that it returns.
fn ask(play: &mut Play, action: Action, numbers: &[i32]) -> i32 {
    let code = numbers.iter().rev().fold(Code::new(), |code, number| code.int(*number));
    let caller = play.world.party.player;
    play.printed(caller, code.call(action).call(Action::PrintInteger))[0].parse().expect("a number")
}

/// Runs an action with numbers that returns nothing.
fn tell(play: &mut Play, action: Action, numbers: &[i32]) {
    let code = numbers.iter().rev().fold(Code::new(), |code, number| code.int(*number));
    let caller = play.world.party.player;
    play.printed(caller, code.call(action));
}

/// Lets a creature join as the companion with this number.
fn join(play: &mut Play, companion: i32, creature: ObjectId) -> i32 {
    let code = Code::new().object(0).int(companion).call(Action::AddPartyMember).call(Action::PrintInteger);
    play.printed(creature, code)[0].parse().expect("a number")
}

fn destroy(play: &mut Play, creature: ObjectId) {
    let code = Code::new().float(0.0).int(0).float(0.0).object(0).call(Action::DestroyObject);
    play.printed(creature, code);
}

/// Lets the companion with this number come into the area, five metres north of the player.
fn spawn(play: &mut Play, companion: i32) -> ObjectId {
    let caller = play.world.party.player;
    let place = Code::new().float(90.0).float(0.0).float(5.0).float(0.0).call(Action::Vector).call(Action::Location);
    let code = place.int(companion).call(Action::SpawnAvailableNPC).call(Action::PrintObject);
    let printed = play.printed(caller, code);
    ObjectId::new(u32::from_str_radix(&printed[0], 16).expect("an object"))
}

/// A world with a player whom these companions follow.
fn play_with(game: Game, companions: &[i32]) -> (Play, Vec<ObjectId>) {
    let mut play = Play::new(game);
    add_template(&mut play, "friend", 20);
    play.player(0.0);
    let creatures = companions.iter().map(|companion| {
        assert_eq!(add_from_template(&mut play, *companion, "friend"), 1);
        let creature = spawn(&mut play, *companion);
        assert_eq!(join(&mut play, *companion, creature), 1);
        creature
    });
    let creatures = creatures.collect();
    (play, creatures)
}

fn add_from_template(play: &mut Play, companion: i32, template: &str) -> i32 {
    let caller = play.world.party.player;
    let code = Code::new().string(template).int(companion).call(Action::AddAvailableNPCByTemplate);
    play.printed(caller, code.call(Action::PrintInteger))[0].parse().expect("a number")
}

fn object(play: &Play, id: ObjectId) -> &Object {
    play.world.objects.get(id).expect("it is there")
}

#[test]
fn somebody_who_is_met_can_be_chosen_and_brought_along() {
    let mut play = Play::new(Game::K1);
    add_template(&mut play, "friend", 20);
    let player = play.player(0.0);
    play.world.objects.get_mut(player).expect("it is there").faction = 7;
    assert_eq!(
        [ask(&mut play, Action::IsAvailableCreature, &[3]), ask(&mut play, Action::GetNPCSelectability, &[3])],
        [0, 255]
    );
    assert_eq!(add_from_template(&mut play, 3, "nobody"), 0, "there is no such template");
    assert_eq!(add_from_template(&mut play, 9, "friend"), 0, "K1 has nine companions");
    assert_eq!([add_from_template(&mut play, 3, "friend"), add_from_template(&mut play, 3, "friend")], [1, 0]);
    assert_eq!(
        [ask(&mut play, Action::IsAvailableCreature, &[3]), ask(&mut play, Action::GetNPCSelectability, &[3])],
        [1, 1]
    );
    tell(&mut play, Action::SetNPCSelectability, &[3, 0]);
    assert_eq!(ask(&mut play, Action::GetNPCSelectability, &[3]), 0);
    assert!(play.world.objects.by_tag(b"friend").is_empty(), "it is in no area yet");

    let friend = spawn(&mut play, 3);
    let there = object(&play, friend);
    assert_eq!((there.position(), there.faction, there.hit_points), (Vec3::Y * 5.0, 7, 20));
    assert_eq!(spawn(&mut play, 3), friend, "who is in the world comes there");
    assert_eq!(ask(&mut play, Action::IsNPCPartyMember, &[3]), 0);
    assert_eq!(join(&mut play, 3, friend), 1);
    assert_eq!(
        [ask(&mut play, Action::IsNPCPartyMember, &[3]), ask(&mut play, Action::GetPartyMemberCount, &[])],
        [1, 2]
    );
    assert_eq!(play.world.turns.level(friend), Some(Level::Party));
}

#[test]
fn two_companions_are_the_most() {
    let (mut play, friends) = play_with(Game::K1, &[0, 5]);
    assert_eq!(add_from_template(&mut play, 1, "friend"), 1);
    let third = spawn(&mut play, 1);
    assert_eq!(join(&mut play, 1, third), 0);
    assert_eq!(
        [ask(&mut play, Action::RemovePartyMember, &[1]), ask(&mut play, Action::RemovePartyMember, &[0])],
        [0, 1]
    );
    assert_eq!(play.world.turns.level(friends[0]), Some(Level::Alert), "it stays where it is");
    assert_eq!(join(&mut play, 1, friends[1]), 0, "that one is somebody else");
    assert_eq!(join(&mut play, 1, third), 1);
    assert_eq!(play.world.party.members(), [play.world.party.player, friends[1], third]);
}

#[test]
fn only_what_was_stored_comes_back() {
    let (mut play, friends) = play_with(Game::K1, &[2]);
    let friend = play.world.objects.get_mut(friends[0]).expect("it is there");
    friend.hit_points = 11;
    friend.locals.set_number(3, 4);
    tell(&mut play, Action::SaveNPCState, &[2]);
    let friend = play.world.objects.get_mut(friends[0]).expect("it is there");
    friend.hit_points = 0;
    tell(&mut play, Action::RemovePartyMember, &[2]);
    destroy(&mut play, friends[0]);
    assert!(!play.world.objects.contains(friends[0]));

    let again = spawn(&mut play, 2);
    assert_ne!(again, friends[0], "it is another object");
    assert_eq!((object(&play, again).hit_points, object(&play, again).locals.number(3)), (11, 4));
}

#[test]
fn a_companion_comes_back_with_what_it_wears() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("sword", SWORD, &[]);
    play.uti("medpac", MEDPAC, &[]);
    play.utc("friend", &[("sword", 1 << 4, false)], &[("medpac", false)], &[]);
    let hero = play.hero();
    assert_eq!(add_from_template(&mut play, 7, "friend"), 1);
    assert_eq!(play.inventory(hero), [("medpac".to_owned(), 1)], "what it carries belongs to the party now");
    let friend = spawn(&mut play, 7);
    assert_eq!(play.worn(friend, 4), "sword");
    let sword = play.world.objects.by_tag(b"sword").to_vec();
    destroy(&mut play, friend);
    assert!(play.world.objects.by_tag(b"sword").is_empty());

    let again = spawn(&mut play, 7);
    assert_eq!(play.worn(again, 4), "sword");
    let holder = |play: &Play, tag: &str| {
        let &[item] = play.world.objects.by_tag(tag.as_bytes()) else { panic!("there is one {tag}") };
        (item, object(play, item).item().expect("an item").holder)
    };
    assert!(holder(&play, "sword").0 != sword[0] && holder(&play, "sword").1 == again, "another object");
    assert_eq!(ask(&mut play, Action::SwitchPlayerCharacter, &[7]), 1);
    assert_eq!(holder(&play, "medpac").1, again, "the things of the party go to whoever plays the player's character");
}

#[test]
fn the_ring_turns_when_somebody_else_leads() {
    let (mut play, friends) = play_with(Game::K1, &[4, 6]);
    let player = play.world.party.player;
    play.script("k_hen_leadchng", Code::new().object(0).call(Action::PrintObject).end());
    let print = |id: ObjectId| format!("{:x}", id.raw());
    let lead = |play: &mut Play, number| {
        let code = Code::new().int(number).call(Action::SetPartyLeader).call(Action::PrintInteger);
        play.printed(player, code)
    };
    assert_eq!(lead(&mut play, 6), [print(friends[1]), "1".to_owned()], "its script runs before the action is over");
    assert_eq!(play.world.party.members(), [friends[1], player, friends[0]]);
    assert_eq!(ask_about_pc(&mut play, friends[1]), [1, 0], "in K1 the leader counts as the PC");
    assert_eq!(lead(&mut play, 3), ["0"], "that one isn't here");
    assert_eq!(lead(&mut play, 6), ["1"], "nothing changes");

    let send = |play: &mut Play, command| {
        let input = StepInput { commands: vec![command], ..StepInput::default() };
        step(&mut play.world, &play.content, &input, &mut play.output);
    };
    send(&mut play, Command::Lead { member: friends[0] });
    assert_eq!(play.world.party.members(), [friends[0], friends[1], player]);

    play.world.objects.get_mut(player).expect("it is there").hit_points = -3;
    assert_eq!(lead(&mut play, -1), [print(player), "1".to_owned()]);
    assert_eq!((object(&play, player).hit_points, play.world.party.leader()), (1, player), "it gets up for that");
    tell(&mut play, Action::RemovePartyMember, &[4]);
    assert_eq!(play.world.party.members(), [player, friends[1]]);
}

/// Whether a creature is the PC, and whether the player's character is.
fn ask_about_pc(play: &mut Play, creature: ObjectId) -> [i32; 2] {
    [creature, play.world.party.player].map(|id| {
        let code = Code::new().object(0).call(Action::GetIsPC).call(Action::PrintInteger);
        play.printed(id, code)[0].parse().expect("a number")
    })
}

#[test]
fn the_next_living_member_takes_over() {
    let (mut play, friends) = play_with(Game::K1, &[4, 6]);
    let player = play.world.party.player;
    for id in [player, friends[0]] {
        play.world.objects.get_mut(id).expect("it is there").hit_points = 0;
    }
    let mut machine = ke_script::Machine::new(Game::K1);
    let mut ctx = ke_game::script::Ctx::new(&mut play.world, &play.content, &mut play.output, &mut machine);
    lead_next_living(&mut ctx);
    assert_eq!(play.world.party.members(), [friends[1], player, friends[0]]);
}

#[test]
fn a_leader_notices_what_the_one_before_had_noticed() {
    let (mut play, friends) = play_with(Game::K1, &[4]);
    let player = play.world.party.player;
    let mut rows = "PrimaryRange SecondaryRange\n".to_owned();
    rows.extend((0..13).map(|row| format!("{row} {}.0 {}.0\n", row * 2, row)));
    let table = TwoDa::read(format!("2DA V2.0\n\n{rows}").as_bytes()).expect("a table");
    play.content.insert(ResId::new(resref("ranges"), ResType::TWO_DA), table);
    let far = play.creature("far", 23.0);
    let mut machine = ke_script::Machine::new(Game::K1);
    let mut ctx = ke_game::script::Ctx::new(&mut play.world, &play.content, &mut play.output, &mut machine);
    // Whoever has led once sees as far as a member of the party afterwards.
    party::lead(&mut ctx, friends[0]);
    party::lead(&mut ctx, player);
    let senses = |play: &Play, id: ObjectId| object(play, id).creature().expect("a creature").routine.senses.clone();
    let reach = |senses: Senses| (senses.sight, senses.hearing);
    assert_eq!([reach(senses(&play, player)), reach(senses(&play, friends[0]))], [(24.0, 12.0), (22.0, 11.0)]);

    for _ in 0..20 {
        play.step();
    }
    assert!(senses(&play, player).of(far).is_some() && senses(&play, friends[0]).of(far).is_none());
    let mut ctx = ke_game::script::Ctx::new(&mut play.world, &play.content, &mut play.output, &mut machine);
    party::lead(&mut ctx, friends[0]);
    assert!(senses(&play, friends[0]).of(far).is_some() && senses(&play, player).of(far).is_none());
}

#[test]
fn nobody_hides_any_more_when_the_party_goes_on_together() {
    let (mut play, friends) = play_with(Game::K1, &[4]);
    play.script("k_sup_solo", Code::new().object(0).call(Action::PrintObject).end());
    let command = |play: &mut Play, solo| {
        let input = StepInput { commands: vec![Command::SetSolo { solo }], ..StepInput::default() };
        step(&mut play.world, &play.content, &input, &mut play.output);
        play.output.printed.clone()
    };
    let nobody = format!("{:x}", ObjectId::INVALID.raw());
    assert_eq!([command(&mut play, true), command(&mut play, true)], [vec![nobody], vec![]], "only a change counts");
    assert_eq!(ask(&mut play, Action::GetSoloMode, &[]), 1);
    let hide = |play: &mut Play, id: ObjectId| {
        let creature = play.world.objects.get_mut(id).and_then(Object::creature_mut).expect("a creature");
        creature.manner.sneaks = true;
    };
    hide(&mut play, friends[0]);
    tell(&mut play, Action::SetSoloMode, &[1]);
    assert!(stealth::is_hidden(&play.world, friends[0]));
    tell(&mut play, Action::SetSoloMode, &[0]);
    assert!(!stealth::is_hidden(&play.world, friends[0]) && !play.world.party.solo);

    // Somebody who joins a hidden player waits, and the last one who goes ends that.
    tell(&mut play, Action::RemovePartyMember, &[4]);
    let player = play.world.party.player;
    hide(&mut play, player);
    assert_eq!(join(&mut play, 4, friends[0]), 1);
    assert!(play.world.party.solo);
    tell(&mut play, Action::RemovePartyMember, &[4]);
    assert!(!play.world.party.solo && stealth::is_hidden(&play.world, player));
}

#[test]
fn another_character_can_be_played() {
    let (mut play, friends) = play_with(Game::K1, &[1, 2]);
    let player = play.world.party.player;
    play.world.objects.get_mut(player).expect("it is there").locals.set_number(0, 9);
    let play_as = |play: &mut Play, number| ask(play, Action::SwitchPlayerCharacter, &[number]);
    assert_eq!([play_as(&mut play, 7), play_as(&mut play, -1)], [0, 1], "nobody, and nothing to do");

    assert_eq!(play_as(&mut play, 1), 1);
    assert_eq!((play.world.party.player, play.world.party.members()), (friends[0], &friends[..1]));
    assert!(![player, friends[1]].iter().any(|gone| play.world.objects.contains(*gone)), "the others are gone");
    let again = spawn(&mut play, 2);
    assert_eq!(join(&mut play, 2, again), 0, "nobody comes along now");

    play.world.objects.set_position(friends[0], Vec3::X * 8.0);
    play.world.objects.get_mut(friends[0]).expect("it is there").hit_points = 3;
    assert_eq!(play_as(&mut play, -1), 1);
    let own = play.world.party.player;
    assert!(own != player && !play.world.objects.contains(friends[0]));
    assert_eq!((object(&play, own).position(), object(&play, own).locals.number(0)), (Vec3::X * 8.0, 9));
    let first = spawn(&mut play, 1);
    assert_eq!(object(&play, first).hit_points, 3, "it is as the player left it");
    assert_eq!(join(&mut play, 1, first), 1);
}

#[test]
fn the_second_game_counts_the_companions_after_the_pc() {
    let (mut play, friends) = play_with(Game::K2, &[11, 6]);
    let player = play.world.party.player;
    let next = |code: Code| code.call(Action::GetNextPC).call(Action::PrintObject);
    let code = (0..3).fold(Code::new().call(Action::GetFirstPC).call(Action::PrintObject), |code, _| next(code));
    let found = play.printed(player, code);
    assert_eq!(found, [player, friends[0], friends[1], ObjectId::INVALID].map(|id| format!("{:x}", id.raw())));
    tell(&mut play, Action::SetPartyLeader, &[6]);
    assert_eq!(ask_about_pc(&mut play, friends[1]), [0, 1], "the player's character stays the PC");
}

#[test]
fn news_wait_until_the_player_is_free() {
    let (mut play, _) = play_with(Game::K1, &[]);
    tell(&mut play, Action::SuppressStatusSummaryEntry, &[5]);
    tell(&mut play, Action::SuppressStatusSummaryEntry, &[2]);
    for news in [News::Credits(5), News::Journal, News::Credits(30), News::Credits(-10), News::Alignment(-4)] {
        summary::note(&mut play.world, news);
    }
    summary::note(&mut play.world, News::Experience(50));
    let shown = |play: &Play| view(&play.world, &play.content, &play.output).summary;
    play.world.module.stage = Stage::Left;
    (0..30).for_each(|_| drop(play.step()));
    assert_eq!(shown(&play).number, 0);
    play.world.module.stage = Stage::Open;
    let steps = (1..60).find(|_| {
        play.step();
        shown(&play).number == 1
    });
    assert_eq!(steps, Some(16), "a quarter of a second after the first step in which it is free");
    let gains = Gains { credits: 20, credits_both_ways: true, dark: 4, experience: 50, ..Gains::default() };
    assert_eq!(shown(&play).gains, gains, "the first two are left out");
    (0..60).for_each(|_| drop(play.step()));
    assert_eq!(shown(&play).number, 1);
}

#[test]
fn scripts_of_k2_follow_the_news_once_the_player_has_seen_them() {
    let (mut play, _) = play_with(Game::K2, &[]);
    for script in ["k_align_movie", "k_level_dlg"] {
        play.script(script, common::nothing());
    }
    summary::note(&mut play.world, News::ItemReceived(Words::Own("belt".into())));
    summary::note(&mut play.world, News::BonusForcePoints(-3));
    let step = (1..60).find(|_| !play.step().is_empty()).expect("a script");
    let shown = view(&play.world, &play.content, &play.output).summary;
    assert_eq!((shown.gains.received, shown.gains.less_force), (vec![Words::Own("belt".into())], true));
    assert_eq!(play.runs(), [common::ran("k_align_movie", ObjectId::INVALID)], "nobody can take a level");
    assert!(step > 16, "after he was told");
    assert!((0..60).all(|_| play.step().is_empty()), "once is enough");
}

#[test]
fn companions_come_to_life_again_in_every_world_they_enter() {
    let (mut play, friends) = play_with(Game::K1, &[4]);
    play.script("spawn", common::nothing());
    play.hook(friends[0], Hook::Spawn, "spawn");
    tell(&mut play, Action::SaveNPCState, &[4]);
    tell(&mut play, Action::RemovePartyMember, &[4]);
    destroy(&mut play, friends[0]);
    let again = spawn(&mut play, 4);
    let started = |happening: &Happening| *happening == Happening::Script { script: resref("spawn"), object: again };
    assert!(play.output.happenings().iter().any(started), "its first turn comes in the same step");
}

#[test]
fn only_planets_that_are_known_and_open_can_be_chosen() {
    let (mut play, _) = play_with(Game::K1, &[]);
    let chosen = |play: &mut Play| ask(play, Action::GetSelectedPlanet, &[]);
    let map = |play: &Play| match view(&play.world, &play.content, &play.output).visit.as_deref() {
        Some(VisitView::GalaxyMap(map)) => Some(map.clone()),
        _ => None,
    };
    let order = |play: &mut Play, command| drop(play.step_with(vec![Command::Planet(command)]));
    assert_eq!((chosen(&mut play), map(&play)), (-1, None));
    for (planet, is_known, is_open) in [(1, 1, 0), (2, 0, 1), (4, 1, 1), (7, 1, 1), (16, 1, 1)] {
        tell(&mut play, Action::SetPlanetAvailable, &[planet, is_known]);
        tell(&mut play, Action::SetPlanetSelectable, &[planet, is_open]);
    }
    tell(&mut play, Action::ShowGalaxyMap, &[2]);
    let shown = map(&play).expect("the map is up");
    assert_eq!((shown.chosen, shown.planets.len()), (Some(4), 16), "the first one that is possible");
    let of = |planet: usize| (shown.planets[planet].is_known, shown.planets[planet].is_open);
    assert_eq!([of(1), of(2), of(4)], [(true, false), (false, true), (true, true)]);
    order(&mut play, PlanetCommand::Choose(1));
    order(&mut play, PlanetCommand::Choose(7));
    assert!(play.world.clock.is_paused());
    play.script("k_sup_galaxymap", Code::new().call(Action::GetSelectedPlanet).call(Action::PrintInteger).end());
    order(&mut play, PlanetCommand::Travel);
    assert_eq!((play.output.printed.as_slice(), map(&play)), (&["7".to_owned()][..], None));
    order(&mut play, PlanetCommand::Choose(4));
    assert_eq!(chosen(&mut play), 7, "the map is closed");
    tell(&mut play, Action::ShowGalaxyMap, &[-1]);
    order(&mut play, PlanetCommand::Close);
    assert!(play.output.printed.is_empty() && !play.world.clock.is_paused());
}

#[test]
fn k2_lets_the_player_look_at_planets_that_are_closed() {
    let (mut play, _) = play_with(Game::K2, &[]);
    let map = |play: &Play| match view(&play.world, &play.content, &play.output).visit.as_deref() {
        Some(VisitView::GalaxyMap(map)) => (map.chosen, map.start),
        _ => panic!("the map is up"),
    };
    let order = |play: &mut Play, command| drop(play.step_with(vec![Command::Planet(command)]));
    for (planet, is_known, is_open) in [(1, 1, 0), (2, 0, 1), (4, 1, 1)] {
        tell(&mut play, Action::SetPlanetAvailable, &[planet, is_known]);
        tell(&mut play, Action::SetPlanetSelectable, &[planet, is_open]);
    }
    tell(&mut play, Action::ShowGalaxyMap, &[-1]);
    assert_eq!(map(&play), (Some(4), None), "it comes up with the first one that is open");
    for (planet, chosen) in [(1, 1), (2, 1)] {
        order(&mut play, PlanetCommand::Choose(planet));
        assert_eq!(map(&play), (Some(chosen), None));
    }
    order(&mut play, PlanetCommand::Close);
    tell(&mut play, Action::ShowGalaxyMap, &[-1]);
    assert_eq!(map(&play), (Some(1), Some(1)));
}

/// Adds companions who are available without being in the world, and lets a script ask the player for his choice.
fn ask_for_choice(play: &mut Play, others: &[i32], required: i32, can_keep: bool) {
    for companion in others {
        assert_eq!(add_from_template(play, *companion, "friend"), 1);
    }
    play.script("done", Code::new().call(Action::GetRunScriptVar).call(Action::PrintInteger).end());
    let caller = play.world.party.player;
    let code = Code::new().int(can_keep.into()).int(-1).int(required).string("done");
    let count = if play.content.game() == Game::K1 { 3 } else { 4 };
    play.printed(caller, code.call_with(Action::ShowPartySelectionGUI, count));
}

/// The numbers of those who travel along, by what the screen for the choice shows.
fn chosen(play: &Play) -> Vec<usize> {
    let menu = view(&play.world, &play.content, &play.output).menu;
    let is_member = |number: &usize| menu.companions[*number].as_ref().is_some_and(|view| view.is_member);
    (0..menu.companions.len()).filter(is_member).collect()
}

#[test]
fn the_game_waits_until_the_player_has_chosen_his_companions() {
    let (mut play, friends) = play_with(Game::K1, &[0, 2]);
    let player = play.world.party.player;
    tell(&mut play, Action::SetPartyLeader, &[2]);
    ask_for_choice(&mut play, &[5, 7], 5, false);
    tell(&mut play, Action::SetNPCSelectability, &[7, 0]);
    let menu = view(&play.world, &play.content, &play.output).menu;
    assert_eq!(menu.choice, Some(ChoiceOfParty { required: vec![5], can_keep: false }));
    let is_selectable = |number: usize| menu.companions[number].as_ref().map(|view| view.is_selectable);
    assert_eq!((menu.companions.len(), chosen(&play)), (9, vec![0, 2]));
    assert_eq!([0, 1, 5, 7].map(is_selectable), [Some(true), None, Some(true), Some(false)]);

    play.step_with(vec![Command::Party(PartyCommand::Keep)]);
    assert!(play.world.clock.is_paused() && play.world.party.choice.is_some(), "he has to choose");
    let ran = play.step_with(vec![Command::Party(PartyCommand::Choose(vec![7, 0, 2]))]);
    assert!(ran.contains(&("done".to_owned(), ObjectId::INVALID)));
    assert!(!play.world.clock.is_paused() && play.world.party.choice.is_none());
    let new = play.world.party.companions[5].object;
    assert_eq!((chosen(&play), play.world.party.members()), (vec![0, 5], &[player, friends[0], new][..]));
    assert!(!play.world.objects.contains(friends[1]) && play.world.party.companions[2].stored.is_some());
    let away = object(&play, new).position().distance(object(&play, player).position());
    assert!((1.0..3.0).contains(&away), "it stands beside the player's character");
    assert!(object(&play, new).tasks.waiting().any(|task| *task == Task::Move(Order::FollowLeader)));
    let senses = &object(&play, player).creature().expect("a creature").routine.senses;
    assert!(senses.of(new).is_some_and(|noticed| noticed.seen));
}

#[test]
fn a_member_whom_the_player_couldnt_choose_again_stays() {
    let (mut play, friends) = play_with(Game::K1, &[1, 4]);
    tell(&mut play, Action::SetNPCSelectability, &[1, 0]);
    play.step_with(vec![Command::Party(PartyCommand::Choose(Vec::new()))]);
    assert_eq!((chosen(&play), play.world.party.members()), (vec![1], &[play.world.party.player, friends[0]][..]));
}

#[test]
fn the_second_game_can_let_the_player_keep_his_party() {
    let (mut play, _) = play_with(Game::K2, &[3]);
    for (command, answer) in [(PartyCommand::Keep, "0"), (PartyCommand::Choose(vec![3]), "1")] {
        ask_for_choice(&mut play, &[], -1, true);
        play.step_with(vec![Command::Party(command)]);
        assert_eq!((play.output.printed.as_slice(), chosen(&play)), (&[answer.to_owned()][..], vec![3]));
    }
    assert!(!play.world.clock.is_paused());
}

#[test]
fn a_puppet_comes_and_goes_with_its_companion() {
    let (mut play, friends) = play_with(Game::K2, &[1]);
    add_template(&mut play, "remote", 5);
    let player = play.world.party.player;
    let add = Code::new().string("remote").int(0).call(Action::AddAvailablePUPByTemplate);
    assert_eq!(play.printed(player, add.call(Action::PrintInteger)), ["1"]);
    assert_eq!([ask(&mut play, Action::AssignPUP, &[0, 2]), ask(&mut play, Action::AssignPUP, &[1, 1])], [0, 0]);
    assert_eq!(ask(&mut play, Action::AssignPUP, &[0, 1]), 1);
    assert!(!play.world.party.puppets[0].is_along, "it comes when its companion joins");

    tell(&mut play, Action::RemovePartyMember, &[1]);
    play.world.objects.set_position(friends[0], Vec3::X * 9.0);
    assert_eq!(join(&mut play, 1, friends[0]), 1);
    let remote = play.world.party.puppets[0].object;
    let ask_it = |play: &mut Play, action| {
        let printer = if action == Action::GetPUPOwner { Action::PrintObject } else { Action::PrintInteger };
        play.printed(remote, Code::new().object(0).call(action).call(printer)).remove(0)
    };
    assert!(object(&play, remote).position().distance(Vec3::X * 9.0) < 2.0, "it stands beside its companion");
    assert_eq!(object(&play, remote).faction, 23);
    assert_eq!(ask_it(&mut play, Action::GetIsPuppet), "1");
    assert_eq!(ask_it(&mut play, Action::GetPUPOwner), format!("{:x}", friends[0].raw()));
    assert_eq!(ask_it(&mut play, Action::IsObjectPartyMember), "0");
    assert_eq!(play.world.turns.level(remote), Some(Level::Party));

    play.printed(remote, Code::new().float(2.5).call(Action::ActionFollowOwner));
    // The companion stays there instead of going back to the leader.
    play.object(friends[0]).tasks.clear();
    play.world.objects.set_position(friends[0], Vec3::X * 20.0);
    (0..60 * 10).for_each(|_| drop(play.step()));
    let distance = object(&play, remote).position().distance(Vec3::X * 20.0);
    assert!(distance < 3.0, "it has come after its companion up to {distance} m");
    assert_eq!(ask_it(&mut play, Action::GetCurrentAction), "43");

    play.object(remote).hit_points = 3;
    assert_eq!([0; 2].map(|_| ask(&mut play, Action::RemoveNPCFromPartyToBase, &[1])), [1, 0]);
    assert!([friends[0], remote].iter().all(|gone| !play.world.objects.contains(*gone)));
    let back = spawn(&mut play, 1);
    assert_eq!(join(&mut play, 1, back), 1);
    let remote = play.world.party.puppets[0].object;
    assert_eq!(object(&play, remote).hit_points, 3, "it is as it was");
}

#[test]
fn the_leader_hides_only_while_the_others_stay_behind() {
    const BELT: i32 = 10;
    let mut play = Play::with_rules(Game::K1);
    let hero = play.hero();
    play.object(hero).creature_mut().expect("a creature").sheet.skills.set(Skill::Stealth, 1);
    play.uti("veil", VEIL, &[]);
    let veil = play.give(hero, "veil", 1);
    play.put_on(hero, veil, BELT);
    let friend = play.creature("friend", 3.0);
    play.world.party.join(friend);
    let hide = |play: &mut Play| {
        play.step_with(vec![Command::SetHiding(true)]);
        view(&play.world, &play.content, &play.output).playing.is_hiding
    };
    assert_eq!(hide(&mut play), Some(false));
    play.step_with(vec![Command::SetSolo { solo: true }]);
    assert_eq!(hide(&mut play), Some(true));
    assert!(!stealth::is_hidden(&play.world, friend));
    tell(&mut play, Action::SetPlayerRestrictMode, &[1]);
    assert!(!stealth::is_hidden(&play.world, hero), "nobody hides where the player can't do as he wants");
}

#[test]
fn a_lesson_is_had_once() {
    let mut play = Play::new(Game::K1);
    play.player(0.0);
    play.step_with([3, 40, 3].map(|lesson| Command::EndLesson(Lesson(lesson))).to_vec());
    assert_eq!(play.world.party.lessons, [Lesson(3), Lesson(40)]);
    assert_eq!(view(&play.world, &play.content, &play.output).playing.lessons, 1 << 3 | 1 << 40);
}

#[test]
fn the_map_offers_the_way_home_as_scripts_say() {
    let (mut play, friends) = play_with(Game::K1, &[1]);
    let seen = |play: &Play| {
        let view = view(&play.world, &play.content, &play.output);
        let map = view.map.expect("the map");
        ([map.way_home, map.way_home_question], [map.choice_refusal, view.menu.choice_refusal])
    };
    assert_eq!(seen(&play), ([None; 2], [None; 2]));
    tell(&mut play, Action::SetReturnStrref, &[0, 500, 501]);
    assert_eq!(seen(&play), ([Some(500), None], [None; 2]), "it is closed");
    tell(&mut play, Action::SetReturnStrref, &[1, 500, 501]);
    assert_eq!(seen(&play).0, [Some(500), Some(501)]);
    play.world.objects.set_position(friends[0], Vec3::X * 31.0);
    assert_eq!(seen(&play), ([Some(500), None], [Some(38452); 2]), "somebody is too far away");
    tell(&mut play, Action::SetAreaUnescapable, &[1]);
    assert_eq!(seen(&play).1, [Some(38451); 2]);
    play.step_with(vec![Command::Party(PartyCommand::Choose(Vec::new()))]);
    assert!(play.world.party.contains(friends[0]), "nobody can be sent away now");
}

#[test]
fn the_second_game_bars_the_way_home_and_the_choice_for_reasons_of_their_own() {
    let (mut play, friends) = play_with(Game::K2, &[1]);
    let refusals = |play: &Play| {
        let view = view(&play.world, &play.content, &play.output);
        [view.map.expect("the map").choice_refusal, view.menu.choice_refusal]
    };
    play.world.objects.set_position(friends[0], Vec3::X * 31.0);
    assert_eq!(refusals(&play), [None; 2]);
    tell(&mut play, Action::SetDisableTransit, &[1]);
    assert_eq!(refusals(&play), [Some(38451), None]);
    tell(&mut play, Action::SetDisableTransit, &[0]);
    tell(&mut play, Action::SetAreaUnescapable, &[1]);
    assert_eq!(refusals(&play), [None, Some(108426)]);
    tell(&mut play, Action::SetAreaUnescapable, &[0]);
    play.object(friends[0]).hit_points = 0;
    assert_eq!(refusals(&play), [Some(38452), Some(126693)]);
}
