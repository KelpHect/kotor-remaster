//! Which side everybody is on, and how scripts change that.

use crate::common;
use crate::common::{Code, Play, ran};
use ke_formats::{Game, TwoDa};
use ke_frame::ObjectId;
use ke_game::ai::Senses;
use ke_game::faction::Factions;
use ke_game::object::{Hook, Kind};
use ke_rules::{ClassId, ClassLevels};
use ke_script::Action;

/// Three factions besides the player's. Every number says who is judged, the row, and who judges, the column.
fn play(game: Game) -> Play {
    let mut play = Play::new(game);
    let table = "2DA V2.0\n\nlabel a b c\n0 Player 1 2 3\n1 a 11 12 13\n2 b 21 22 23\n3 c 31 32 33\n";
    play.world.factions = Factions::read(&TwoDa::read(table.as_bytes()).expect("a table"));
    play
}

fn member(play: &mut Play, tag: &str, faction: i32) -> ObjectId {
    let id = play.creature(tag, 0.0);
    play.object(id).faction = faction;
    id
}

/// The object with a tag, for a script.
fn find(tag: &str) -> Code {
    Code::new().int(0).string(tag).call(Action::GetObjectByTag)
}

fn own_number(action: Action) -> Code {
    Code::new().object(0).call(action).call(Action::PrintInteger)
}

fn faction(play: &Play, id: ObjectId) -> i32 {
    play.world.objects.get(id).expect("it is there").faction
}

#[test]
fn a_script_sends_creatures_and_boxes_to_another_side_but_not_the_player() {
    let mut play = play(Game::K1);
    let creature = member(&mut play, "creature", 1);
    let player = play.player(3.0);
    let chest = play.place(Kind::Placeable(Box::default()), "chest", 1.0);
    let door = play.place(Kind::Door(Box::default()), "door", 1.0);
    let trigger = play.place(Kind::Trigger(Box::default()), "mine", 1.0);
    let go = |faction: i32| Code::new().int(faction).object(0).call(Action::ChangeToStandardFaction);
    for id in [creature, player, chest, door, trigger] {
        play.printed(id, go(3));
    }
    assert_eq!([creature, player, chest, door, trigger].map(|id| faction(&play, id)), [3, 0, 3, 0, 0]);
    for number in [0, 4, -1] {
        play.printed(creature, go(number));
        assert_eq!(faction(&play, creature), 3, "{number} is no side that one can take");
    }

    let mut play = self::play(Game::K2);
    let trigger = play.place(Kind::Trigger(Box::default()), "mine", 1.0);
    play.printed(trigger, go(3));
    assert_eq!(faction(&play, trigger), 3);
}

#[test]
fn a_creature_joins_the_faction_of_another() {
    let mut play = play(Game::K1);
    let (first, second) = (member(&mut play, "first", 1), member(&mut play, "second", 2));
    let equal = || find("second").object(0).call(Action::GetFactionEqual).call(Action::PrintInteger);
    assert_eq!(play.printed(first, equal()), ["0"]);
    play.printed(first, find("second").object(0).call(Action::ChangeFaction));
    assert_eq!((faction(&play, first), faction(&play, second)), (2, 2));
    assert_eq!(play.printed(first, equal()), ["1"]);
}

#[test]
fn a_whole_side_changes_and_looks_around_anew() {
    let mut play = play(Game::K1);
    let (first, second) = (member(&mut play, "first", 1), member(&mut play, "second", 1));
    let other = member(&mut play, "other", 2);
    for id in [first, second, other] {
        play.object(id).creature_mut().expect("a creature").routine.senses = Senses::new(10.0, 10.0);
        play.script("notice", common::nothing());
        play.hook(id, Hook::Notice, "notice");
    }
    for _ in 0..60 * 9 {
        play.step();
    }
    assert_eq!(play.step(), [], "they know each other by now");
    play.script("change", Code::new().int(3).int(1).call(Action::ChangeFactionByFaction).end());
    // Each hears and sees the two others.
    let runs = play.run("change", other);
    let again = |id: ObjectId| runs.iter().filter(|run| **run == ran("notice", id)).count();
    assert_eq!([first, second, other].map(again), [4, 4, 0]);
    assert_eq!([first, second, other].map(|id| faction(&play, id)), [3, 3, 2]);
}

/// The script changes what the second creature's faction thinks of the first one's. The original starts from the number for
/// the other direction.
#[test]
fn an_opinion_changes_from_where_the_opposite_one_stands() {
    let mut play = play(Game::K1);
    let (target, judge) = (member(&mut play, "target", 1), member(&mut play, "judge", 2));
    let player = play.player(9.0);
    let adjust =
        |amount: i32| Code::new().int(amount).with_call(find("judge")).object(0).call(Action::AdjustReputation);
    play.printed(target, adjust(5));
    let factions = &play.world.factions;
    assert_eq!((factions.standing(1, 2), factions.standing(2, 1)), (26, 21), "21 and 5");
    play.printed(player, adjust(-90));
    assert_eq!(play.world.factions.standing(0, 2), 0, "never less than nothing");
    play.object(judge).plot = true;
    play.printed(target, adjust(50));
    assert_eq!(play.world.factions.standing(1, 2), 26, "the story protects its opinion");
}

#[test]
fn members_come_in_the_order_in_which_they_joined() {
    let mut play = play(Game::K1);
    let [a, b, c] = ["a", "b", "c"].map(|tag| member(&mut play, tag, 1));
    let player = play.player(1.0);
    play.printed(a, Code::new().int(2).object(0).call(Action::ChangeToStandardFaction));
    play.printed(a, Code::new().int(1).object(0).call(Action::ChangeToStandardFaction));
    let next = |action: Action, players: i32| {
        Code::new().int(players).object(0).call(action).call(Action::GetTag).call(Action::PrintString)
    };
    let all = |players: i32| {
        let first = next(Action::GetFirstFactionMember, players);
        (0..3).fold(first, |code, _| code.with_call(next(Action::GetNextFactionMember, players)))
    };
    assert_eq!(play.printed(b, all(0)), ["b", "c", "a", ""]);
    assert_eq!(play.printed(b, all(1)), ["", "", "", ""], "none of them is a player's");
    assert_eq!(play.printed(player, all(1)), ["player", "", "", ""]);
    assert_eq!(play.world.objects.get(c).map(|object| object.faction), Some(1));
}

#[test]
fn the_sums_of_a_faction_have_the_errors_of_the_original() {
    let mut play = play(Game::K1);
    let [a, b] = ["a", "b"].map(|tag| member(&mut play, tag, 1));
    let other = member(&mut play, "other", 2);
    for (id, levels, rating, experience) in [(a, vec![(0, 3)], 2.5, 10), (b, vec![(3, 4), (5, 2)], 1.0, 21)] {
        let creature = play.object(id).creature_mut().expect("a creature");
        let class = |(class, level): (u8, u8)| ClassLevels { class: ClassId(class), level, drained: 0, powers: vec![] };
        creature.sheet.classes = levels.into_iter().map(class).collect();
        (creature.challenge_rating, creature.sheet.experience) = (rating, experience);
    }
    let ask = own_number(Action::GetFactionAverageLevel)
        .with_call(own_number(Action::GetFactionAverageXP))
        .with_call(own_number(Action::GetFactionGold))
        .with_call(own_number(Action::GetFactionAverageGoodEvilAlignment))
        .with_call(own_number(Action::GetFactionMostFrequentClass));
    assert_eq!(play.printed(a, ask.clone()), ["4", "15", "0", "2", "5"], "neutral ones count as light");
    let door = play.place(Kind::Door(Box::default()), "door", 1.0);
    assert_eq!(play.printed(door, ask), ["-1"; 5]);
    // What they think of the other: 21 each.
    let think = find("other").object(0).call(Action::GetFactionAverageReputation).call(Action::PrintInteger);
    assert_eq!(play.printed(a, think), ["21"]);

    let tag = |action: Action| Code::new().int(0).object(0).call(action).call(Action::GetTag).call(Action::PrintString);
    let ends = tag(Action::GetFactionWeakestMember).with_call(tag(Action::GetFactionStrongestMember));
    assert_eq!(play.printed(a, ends), ["a", "b"]);
    play.object(b).max_hit_points = 9;
    let hurt = tag(Action::GetFactionMostDamagedMember).with_call(tag(Action::GetFactionLeastDamagedMember));
    assert_eq!(play.printed(a, hurt), ["b", "a"]);
    let leader = Code::new().object(0).call(Action::GetFactionLeader).call(Action::GetTag).call(Action::PrintString);
    assert_eq!(play.printed(b, leader), ["a"], "the one that is hardest to beat");
    assert!(play.world.objects.contains(other));
}
