//! The order in which objects have their turns and events happen, as in the server loop of the original
//! (K1 0x004b0b70).

mod common;

use common::{Code, Play, nothing, ran};
use ke_formats::Game;
use ke_game::object::{Creature, Hook, Kind};
use ke_script::Action;

#[test]
fn the_area_hears_of_every_creature_before_the_first_turn() {
    let mut play = Play::new(Game::K1);
    let area = play.world.area.object;
    for name in ["enter", "spawn"] {
        play.script(name, nothing());
    }
    play.hook(area, Hook::Enter, "enter");
    let creatures = ["a", "b", "c"].map(|tag| play.creature(tag, 0.0));
    for creature in creatures {
        play.hook(creature, Hook::Spawn, "spawn");
    }
    // The first turn goes to the second object, because a level always goes on from the one before.
    let [a, b, c] = creatures;
    let expected =
        [ran("enter", area), ran("enter", area), ran("enter", area), ran("spawn", b), ran("spawn", c), ran("spawn", a)];
    assert_eq!(play.step(), expected);
    assert_eq!(play.step(), [], "a creature spawns once");
}

#[test]
fn an_object_that_causes_something_ends_the_round_of_its_level() {
    let mut play = Play::new(Game::K1);
    play.script("spawn", Code::new().int(1).call(Action::EventUserDefined).object(0).call(Action::SignalEvent).end());
    play.script("event", nothing());
    let [a, b, c] = ["a", "b", "c"].map(|tag| play.creature(tag, 0.0));
    for creature in [a, b, c] {
        play.hook(creature, Hook::Spawn, "spawn");
        play.hook(creature, Hook::UserDefined, "event");
    }
    // Nobody is behind the lowest level, so what it causes waits for the next step.
    assert_eq!(play.step(), [ran("spawn", b)]);
    assert_eq!(play.step(), [ran("event", b), ran("spawn", c)]);
    assert_eq!(play.step(), [ran("event", c), ran("spawn", a)]);
    assert_eq!(play.step(), [ran("event", a)]);
}

#[test]
fn levels_go_from_the_party_down() {
    let mut play = Play::new(Game::K1);
    play.script("spawn", nothing());
    let stranger = play.creature("stranger", 5.0);
    let player = play.player(0.0);
    play.hook(stranger, Hook::Spawn, "spawn");
    play.hook(player, Hook::Spawn, "spawn");
    let runs = play.step();
    // The player starts among the others, whom its arrival woke, and is in the level of the party from its first turn.
    assert_eq!(runs.len(), 2);
    let (door, item) = (play.place(Kind::Door(Box::default()), "door", 1.0), play.world.turns.level(player));
    assert_eq!(item, Some(ke_game::Level::Party));
    assert_eq!(play.world.turns.level(stranger), Some(ke_game::Level::Awake));
    assert_eq!(play.world.turns.level(door), Some(ke_game::Level::Idle), "it came after the player");
}

#[test]
fn creatures_beat_every_three_to_four_seconds_and_things_every_six() {
    let mut play = Play::new(Game::K1);
    play.script("beat", nothing());
    let creature = play.creature("creature", 0.0);
    let door = play.place(Kind::Door(Box::default()), "door", 0.0);
    let _player = play.player(9.0);
    for id in [creature, door] {
        play.hook(id, Hook::Heartbeat, "beat");
    }
    let mut beats = [vec![], vec![]];
    for _ in 0..60 * 60 {
        for (_, object) in play.step() {
            beats[usize::from(object == door)].push(play.world.clock.now().millis());
        }
    }
    let gaps = |times: &[u64]| times.windows(2).map(|pair| pair[1] - pair[0]).collect::<Vec<_>>();
    let creature_gaps = gaps(&beats[0]);
    assert!(
        creature_gaps.len() > 12 && creature_gaps.iter().all(|gap| (3000..4217).contains(gap)),
        "{creature_gaps:?}"
    );
    assert!(creature_gaps.iter().any(|gap| *gap != creature_gaps[0]), "every gap is drawn again");
    assert!(gaps(&beats[1]).iter().all(|gap| (6000..6017).contains(gap)), "{:?}", beats[1]);
    assert!((12_000..12_040).contains(&beats[1][0]), "the first one only starts the clock");
}

#[test]
fn creatures_of_encounters_beat_as_soon_as_they_spawn() {
    let mut play = Play::new(Game::K1);
    play.script("spawn", nothing());
    play.script("beat", nothing());
    let encounter = play.place(Kind::Encounter(Box::default()), "encounter", 0.0);
    let creature = play.place(Kind::Creature(Box::new(Creature { encounter, ..Creature::default() })), "c", 0.0);
    play.hook(creature, Hook::Spawn, "spawn");
    play.hook(creature, Hook::Heartbeat, "beat");
    assert_eq!(play.step(), [ran("spawn", creature), ran("beat", creature)]);
}

#[test]
fn an_event_brings_a_new_creature_to_life_first() {
    let mut play = Play::new(Game::K1);
    let area = play.world.area.object;
    // The area greets whoever comes in with a command, before the creature has had a turn.
    let greet = Code::new().call(Action::PrintInteger);
    play.script(
        "enter",
        Code::new()
            .piece(Code::new().int(7).with_call(greet))
            .call(Action::GetEnteringObject)
            .call(Action::AssignCommand)
            .end(),
    );
    play.script("spawn", nothing());
    play.hook(area, Hook::Enter, "enter");
    let creature = play.creature("creature", 0.0);
    play.hook(creature, Hook::Spawn, "spawn");
    assert_eq!(play.step(), [ran("enter", area), ran("spawn", creature), ran("piece of enter", creature)]);
    assert_eq!(play.output.printed, ["7"]);
}

#[test]
fn a_script_that_adds_itself_again_and_again_leaves_the_others_their_turns() {
    let mut play = Play::new(Game::K1);
    let again = Code::new().int(-1).object(0).string("again").call(Action::ExecuteScript);
    play.script("again", Code::new().piece(again).call(Action::ActionDoCommand).end());
    play.script("spawn", nothing());
    let [restless, other] = ["restless", "other"].map(|tag| play.creature(tag, 0.0));
    play.hook(other, Hook::Spawn, "spawn");
    play.run("again", restless);
    for _ in 0..3 {
        let runs = play.step();
        assert!(runs.iter().any(|(_, object)| *object == restless), "it goes on in every step");
        assert!(runs.len() < 100, "{} runs in one step", runs.len());
    }
    assert!(play.world.objects.get(other).is_some_and(|other| other.creature().is_some_and(|it| it.routine.spawned)));
}
