//! What damage, healing and death do to creatures and things.

mod common;

use common::{Play, nothing, ran, resref};
use ke_formats::{Game, ResId, ResType, TwoDa};
use ke_frame::{Alert, Command, Notice, ObjectId, RisingText, StepInput};
use ke_game::combat::{self, Cause, Hurt};
use ke_game::object::{Hook, Kind};
use ke_game::step;
use ke_rules::{Damage, DamageTypes};

const NOBODY: ObjectId = ObjectId::INVALID;

/// An empty module, a member of the party whom the player controls, and tables of the original's shape.
fn play() -> (Play, ObjectId) {
    let mut play = Play::new(Game::K1);
    let mut table = |name: &str, text: &str| {
        let table = TwoDa::read(format!("2DA V2.0\n\n{text}\n").as_bytes()).expect("a table");
        play.content.insert(ResId::new(resref(name), ResType::TWO_DA), table);
    };
    table("difficultyopt", "multiplier\n0 0.5\n1 1.0\n2 1.5");
    let leader = play.player(0.0);
    set_points(&mut play, leader, 20);
    (play, leader)
}

fn set_points(play: &mut Play, id: ObjectId, points: i32) {
    let object = play.world.objects.get_mut(id).expect("it is there");
    (object.hit_points, object.max_hit_points) = (points, points);
}

fn points(play: &Play, id: ObjectId) -> i32 {
    play.world.objects.get(id).expect("it is there").hit_points
}

fn strike(play: &mut Play, id: ObjectId, by: ObjectId, amount: i32) -> Vec<(String, ObjectId)> {
    let hurt = Hurt { damage: Damage::new(DamageTypes::FIRE, amount), cause: Cause::Blow };
    play.act(|ctx| combat::damage(ctx, id, by, &hurt))
}

#[test]
fn who_is_hurt_remembers_it_and_runs_its_script() {
    let (mut play, leader) = play();
    let foe = play.creature("foe", 3.0);
    set_points(&mut play, foe, 20);
    play.world.objects.get_mut(foe).expect("it is there").faction = 1;
    let friend = play.creature("friend", 4.0);
    set_points(&mut play, friend, 20);
    play.world.objects.get_mut(friend).expect("it is there").faction = 1;
    for id in [foe, leader] {
        play.hook(id, Hook::Damaged, "hurt");
    }
    play.script("hurt", nothing());
    assert_eq!(strike(&mut play, foe, leader, 7), [ran("hurt", foe)]);
    let harm = &play.world.objects.get(foe).expect("it is there").harm;
    assert_eq!((harm.damager, harm.hostile, harm.killer), (leader, leader, NOBODY));
    assert_eq!((harm.damage.total, harm.damage.of_kind(8), harm.damage.of_kind(3)), (7, 7, 0));
    assert_eq!(points(&play, foe), 13);
    strike(&mut play, foe, friend, 1);
    let harm = &play.world.objects.get(foe).expect("it is there").harm;
    assert_eq!((harm.damager, harm.hostile), (friend, leader), "nobody holds it against his own side");
    assert_eq!(strike(&mut play, leader, foe, 5), [], "the one whom the player controls has no script for it");
    assert_eq!(points(&play, leader), 15);
    assert_eq!(strike(&mut play, foe, leader, 0), [], "no damage is no event");
}

#[test]
fn the_story_protects_and_some_keep_their_last_hit_point() {
    let (mut play, leader) = play();
    let [hero, stubborn] = ["hero", "stubborn"].map(|tag| play.creature(tag, 3.0));
    play.script("hurt", nothing());
    for id in [hero, stubborn] {
        set_points(&mut play, id, 10);
        play.hook(id, Hook::Damaged, "hurt");
    }
    play.world.objects.get_mut(hero).expect("it is there").plot = true;
    play.world.objects.get_mut(stubborn).expect("it is there").immortal = true;
    assert_eq!(strike(&mut play, hero, leader, 50), [ran("hurt", hero)], "it still hears of the attack");
    assert_eq!(play.world.objects.get(hero).map(|hero| (hero.hit_points, hero.harm.hostile)), Some((10, NOBODY)));
    strike(&mut play, stubborn, leader, 50);
    assert_eq!(points(&play, stubborn), 1);
    play.act(|ctx| {
        combat::kill(ctx, stubborn, leader);
        combat::kill(ctx, hero, leader);
    });
    assert_eq!((points(&play, stubborn), points(&play, hero)), (1, 10), "not even death takes them");
}

#[test]
fn a_dead_creature_runs_its_script_and_disappears_after_three_seconds() {
    let (mut play, leader) = play();
    let foe = play.creature("foe", 3.0);
    set_points(&mut play, foe, 5);
    play.script("hurt", nothing());
    play.script("dies", nothing());
    play.hook(foe, Hook::Damaged, "hurt");
    play.hook(foe, Hook::Death, "dies");
    assert_eq!(strike(&mut play, foe, leader, 5), [ran("dies", foe)]);
    let body = play.world.objects.get(foe).expect("the body lies there");
    assert_eq!((body.hit_points, body.harm.killer, body.faction), (-11, leader, 5));
    assert_eq!(strike(&mut play, foe, leader, 5), [], "nobody dies twice");
    play.act(|ctx| combat::kill(ctx, foe, leader));
    let steps = (1..=300).find(|_| {
        play.step();
        !play.world.objects.contains(foe)
    });
    assert_eq!(steps, Some(180));
}

#[test]
fn a_companion_gets_up_when_it_has_been_quiet_for_five_seconds() {
    let (mut play, leader) = play();
    let friend = play.creature("friend", 1.0);
    play.world.party.join(friend);
    set_points(&mut play, friend, 5);
    play.script("fell", nothing());
    let module = play.world.module.object;
    play.hook(module, Hook::PlayerDeath, "fell");
    strike(&mut play, friend, NOBODY, 9);
    assert!(combat::is_down(&play.world, friend) && !combat::is_down(&play.world, leader));
    let mut heard = Vec::new();
    let steps = (1..=600).find(|_| {
        heard.extend(play.step().into_iter().filter(|(script, _)| script == "fell"));
        points(&play, friend) > 0
    });
    assert_eq!((steps, points(&play, friend)), (Some(302), 1));
    assert_eq!((heard, play.world.combat.fallen), (vec![ran("fell", module)], friend));
    assert!(!play.world.combat.is_lost);
}

#[test]
fn nobody_gets_up_while_an_enemy_watches() {
    let (mut play, _) = play();
    let friend = play.creature("friend", 1.0);
    play.world.party.join(friend);
    set_points(&mut play, friend, 5);
    let table = TwoDa::read(b"2DA V2.0\n\nlabel hostile\n0 Player 0\n1 Hostile 100\n").expect("a table");
    play.world.factions = ke_game::faction::Factions::read(&table);
    let foe = play.creature("foe", 3.0);
    let object = play.world.objects.get_mut(foe).expect("it is there");
    object.faction = 1;
    let creature = object.creature_mut().expect("a creature");
    creature.routine.senses = ke_game::ai::Senses::new(20.0, 20.0);
    strike(&mut play, friend, NOBODY, 9);
    for _ in 0..600 {
        play.step();
    }
    assert!(combat::is_down(&play.world, friend));
    play.act(|ctx| combat::kill(ctx, foe, NOBODY));
    for _ in 0..600 {
        play.step();
    }
    assert!(!combat::is_down(&play.world, friend));
}

#[test]
fn the_game_is_lost_when_all_lie_on_the_ground() {
    let (mut play, leader) = play();
    strike(&mut play, leader, NOBODY, 25);
    assert!(combat::is_down(&play.world, leader));
    play.step();
    assert!(play.world.combat.is_lost);
}

#[test]
fn difficulty_changes_only_what_the_party_loses() {
    for (difficulty, lost) in [(0, 5), (1, 10), (2, 15)] {
        let (mut play, leader) = play();
        let foe = play.creature("foe", 3.0);
        set_points(&mut play, foe, 20);
        let input = StepInput { commands: vec![Command::SetDifficulty(difficulty)], ..StepInput::default() };
        step(&mut play.world, &play.content, &input, &mut play.output);
        strike(&mut play, leader, foe, 10);
        strike(&mut play, foe, leader, 10);
        assert_eq!((points(&play, leader), points(&play, foe)), (20 - lost, 10), "difficulty {difficulty}");
    }
}

#[test]
fn healing_stops_at_the_most_and_passes_over_the_dead() {
    let (mut play, leader) = play();
    strike(&mut play, leader, NOBODY, 12);
    let heal = |play: &mut Play, amount| {
        let mut healed = 0;
        play.act(|ctx| healed = combat::heal(ctx, leader, amount));
        healed
    };
    assert_eq!((heal(&mut play, 5), points(&play, leader)), (5, 13));
    assert_eq!(play.output.notices, [Notice::Rising { object: leader, text: RisingText::Healing(5) }]);
    assert_eq!((heal(&mut play, 50), points(&play, leader)), (7, 20));
    strike(&mut play, leader, NOBODY, 50);
    assert_eq!(heal(&mut play, 5), 0);
    combat::resurrect(&mut play.world, leader, 25);
    assert_eq!(points(&play, leader), 5, "a quarter of 20");
}

#[test]
fn a_broken_thing_hears_of_it_and_is_gone_two_seconds_later() {
    let (mut play, leader) = play();
    let crate_ = play.place(Kind::Placeable(Box::default()), "crate", 2.0);
    set_points(&mut play, crate_, 5);
    for (hook, script) in [(Hook::Damaged, "hurt"), (Hook::Death, "breaks")] {
        play.script(script, nothing());
        play.hook(crate_, hook, script);
    }
    assert_eq!(strike(&mut play, crate_, leader, 3), [], "things hear of it as an event");
    assert_eq!(play.step(), [ran("hurt", crate_)]);
    strike(&mut play, crate_, leader, 3);
    assert_eq!(play.step(), [ran("hurt", crate_), ran("breaks", crate_)]);
    let steps = (1..=300).find(|_| {
        play.step();
        !play.world.objects.contains(crate_)
    });
    assert_eq!(steps, Some(119));
}

#[test]
fn the_player_reads_what_his_character_does_and_suffers() {
    let (mut play, leader) = play();
    let (foe, friend) = (play.creature("foe", 3.0), play.creature("friend", 1.0));
    play.world.party.join(friend);
    for id in [foe, friend] {
        set_points(&mut play, id, 20);
    }
    let rising = |object, text| vec![Notice::Rising { object, text }];
    strike(&mut play, foe, leader, 7);
    assert_eq!(play.output.notices, rising(foe, RisingText::Harm(7)));
    strike(&mut play, leader, foe, 5);
    assert_eq!(play.output.notices, rising(leader, RisingText::Harm(5)));
    strike(&mut play, foe, friend, 3);
    assert_eq!(play.output.notices, [], "what the others do isn't told");
    strike(&mut play, friend, foe, 30);
    assert_eq!(play.output.notices, [Notice::Alert(Alert::MemberFallen)]);
}

#[test]
fn another_member_leads_when_the_leader_falls() {
    let (mut play, leader) = play();
    let friends = ["first", "second"].map(|tag| play.creature(tag, 1.0));
    for friend in friends {
        play.world.party.join(friend);
        set_points(&mut play, friend, 20);
    }
    strike(&mut play, friends[0], NOBODY, 30);
    assert_eq!(play.world.party.leader(), leader);
    strike(&mut play, leader, NOBODY, 30);
    assert_eq!(play.world.party.leader(), friends[1], "the first one lies on the ground, too");
}
