//! How effects come, last, work together and end.

mod common;

use common::{Code, Play, nothing, ran};
use ke_formats::Game;
use ke_frame::{EffectLook, EffectTarget, MemberMark, ObjectId, Place};
use ke_game::combat::{self, Cause, Hurt};
use ke_game::effect::{Effects, Kind, State};
use ke_game::object::{Creature, Hook, Object, by_rules};
use ke_game::{Clock, World, snapshot, view};
use ke_rules::testing::sheet;
use ke_rules::{Alignment, ClassId, Damage, DamageTypes, Growth, Sheet};
use ke_script::Action;

/// The constitution among the abilities.
const CONSTITUTION: i32 = 2;

/// How an effect is put on something.
#[derive(Clone, Copy)]
enum For {
    Once,
    Seconds(f32),
    Good,
}

/// A game with made-up rules in the afternoon, somebody of the fifth level, and the player's character near by.
fn play() -> (Play, ObjectId) {
    let mut play = Play::with_rules(Game::K1);
    play.world.clock = Clock::starting_at(13, 0);
    play.player(5.0);
    let hero = soldier(&mut play, "hero", 0.0);
    (play, hero)
}

/// A soldier of the fifth level with 50 hit points.
fn soldier(play: &mut Play, tag: &str, x: f32) -> ObjectId {
    let id = play.creature(tag, x);
    let object = object_mut(play, id);
    (object.hit_points, object.max_hit_points) = (50, 50);
    object.creature_mut().expect("a creature").sheet = sheet(0, 5);
    id
}

fn object(play: &Play, id: ObjectId) -> &Object {
    play.world.objects.get(id).expect("it is there")
}

fn object_mut(play: &mut Play, id: ObjectId) -> &mut Object {
    play.world.objects.get_mut(id).expect("it is there")
}

fn creature(play: &Play, id: ObjectId) -> &Creature {
    object(play, id).creature().expect("a creature")
}

/// The code for an action that makes an effect. The numbers are its arguments.
fn effect(action: Action, numbers: &[i32]) -> Code {
    numbers.iter().rev().fold(Code::new(), |code, number| code.int(*number)).call(action)
}

fn link(first: Code, second: Code) -> Code {
    second.with_call(first).call(Action::EffectLinkEffects)
}

/// Code that finds an object by its tag. A name that nobody has gives no object.
fn find(tag: &str) -> Code {
    Code::new().int(0).string(tag).call(Action::GetObjectByTag)
}

/// Code that puts an effect on an object.
fn put(effect: Code, how: For, on: &str) -> Code {
    let (kind, seconds) = match how {
        For::Once => (0, 0.0),
        For::Seconds(seconds) => (1, seconds),
        For::Good => (2, 0.0),
    };
    Code::new().float(seconds).with_call(find(on)).with_call(effect).int(kind).call(Action::ApplyEffectToObject)
}

/// Lets `by` put an effect on somebody in one step.
fn give(play: &mut Play, by: ObjectId, effect: Code, how: For, on: ObjectId) {
    let on = object(play, on).tag().to_string();
    play.printed(by, put(effect, how, &on));
}

fn kinds(effects: &Effects) -> Vec<Kind> {
    effects.iter().map(|effect| Kind::from_number(effect.kind).expect("a known kind")).collect()
}

fn hurt(play: &mut Play, id: ObjectId, types: DamageTypes, amount: i32) {
    let hurt = Hurt { damage: Damage::new(types, amount), cause: Cause::Other(types) };
    play.act(|ctx| combat::damage(ctx, id, ObjectId::INVALID, &hurt));
}

/// Makes steps until something is so, and gives back how many.
fn steps_until(play: &mut Play, is_so: impl Fn(&Play) -> bool) -> u32 {
    (1..=10_000)
        .find(|_| {
            play.step();
            is_so(play)
        })
        .expect("it happens some time")
}

#[test]
fn effects_are_ordered_by_kind_and_then_by_age() {
    let (mut play, hero) = play();
    give(&mut play, hero, effect(Action::EffectAttackIncrease, &[1, 0]), For::Good, hero);
    give(&mut play, hero, effect(Action::EffectDamageResistance, &[8, 5, 0]), For::Good, hero);
    give(&mut play, hero, effect(Action::EffectAttackIncrease, &[2, 0]), For::Good, hero);
    let list: Vec<_> = object(&play, hero).effects.iter().map(|effect| (effect.kind, effect.ints[0])).collect();
    assert_eq!(list, [(2, 8), (10, 1), (10, 2)]);
}

#[test]
fn a_script_sees_what_is_meant_for_it_and_starts_again_after_the_last() {
    let (mut play, hero) = play();
    give(&mut play, hero, effect(Action::EffectAttackIncrease, &[1, 0]), For::Good, hero);
    give(&mut play, hero, effect(Action::EffectHaste, &[]), For::Seconds(60.0), hero);
    let parts = [Kind::Haste, Kind::AttackIncrease, Kind::SpeedIncrease, Kind::Hastened, Kind::DefenceIncrease];
    assert_eq!(kinds(&object(&play, hero).effects), parts);
    let look = |action| Code::new().object(0).call(action).call(Action::GetEffectType).call(Action::PrintInteger);
    let code = [Action::GetFirstEffect, Action::GetNextEffect, Action::GetNextEffect, Action::GetNextEffect];
    let code = code.into_iter().fold(Code::new(), |code, action| code.with_call(look(action)));
    assert_eq!(play.printed(hero, code), ["36", "40", "0", "36"]);
}

#[test]
fn an_effect_ends_in_the_first_step_after_its_time() {
    let (mut play, hero) = play();
    give(&mut play, hero, effect(Action::EffectAttackIncrease, &[1, 0]), For::Seconds(1.0), hero);
    assert_eq!(steps_until(&mut play, |play| kinds(&object(play, hero).effects).is_empty()), 61);
    give(&mut play, hero, effect(Action::EffectAttackIncrease, &[1, 0]), For::Good, hero);
    for _ in 0..1000 {
        play.step();
    }
    assert!(object(&play, hero).effects.has(Kind::AttackIncrease));
}

#[test]
fn both_numbers_for_all_damage_give_defence_against_everything() {
    let (mut play, hero) = play();
    let defence = |play: &Play| by_rules(&play.world, &play.content, hero, |it| it.defence().total());
    let before = defence(&play).expect("a creature");
    for (all, more) in [(8199, 4), (16391, 8)] {
        give(&mut play, hero, effect(Action::EffectACIncrease, &[4, 0, all]), For::Good, hero);
        assert_eq!(defence(&play), Some(before + more));
    }
}

#[test]
fn the_parts_of_a_link_come_and_go_together() {
    let (mut play, hero) = play();
    let pair = link(effect(Action::EffectACIncrease, &[2, 0, 16391]), effect(Action::EffectAttackIncrease, &[1, 0]));
    give(&mut play, hero, pair, For::Good, hero);
    let list = &object(&play, hero).effects;
    assert_eq!(kinds(list), [Kind::AttackIncrease, Kind::DefenceIncrease]);
    let names: Vec<_> = list.iter().map(|effect| effect.id).collect();
    assert_eq!(names[0], names[1]);
    let first = Code::new().object(0).call(Action::GetFirstEffect).object(0).call(Action::RemoveEffect);
    play.printed(hero, first);
    assert!(kinds(&object(&play, hero).effects).is_empty());
}

#[test]
fn a_link_ends_when_only_its_picture_is_left() {
    let (mut play, hero) = play();
    play.rows("visualeffects", "type_fd\n1007 D\n5000 D");
    let strike = || effect(Action::EffectDamage, &[1, 8, 0]);
    let picture = |row| effect(Action::EffectVisualEffect, &[row, 0]);
    give(&mut play, hero, link(strike(), picture(1007)), For::Seconds(60.0), hero);
    assert_eq!((kinds(&object(&play, hero).effects), object(&play, hero).hit_points), (vec![], 49));
    give(&mut play, hero, link(strike(), picture(5000)), For::Seconds(60.0), hero);
    assert_eq!(kinds(&object(&play, hero).effects), [Kind::Visual], "this one counts as an effect of its own");
}

#[test]
fn what_a_script_takes_away_works_until_the_script_is_over() {
    let (mut play, hero) = play();
    give(&mut play, hero, effect(Action::EffectSleep, &[]), For::Good, hero);
    let first = || Code::new().object(0).call(Action::GetFirstEffect);
    let code = first()
        .object(0)
        .call(Action::RemoveEffect)
        .with_call(first().call(Action::GetIsEffectValid).call(Action::PrintInteger))
        .object(0)
        .call(Action::GetIsDebilitated)
        .call(Action::PrintInteger);
    assert_eq!(play.printed(hero, code), ["0", "1"]);
    assert_eq!((creature(&play, hero).condition.state, kinds(&object(&play, hero).effects)), (None, vec![]));
}

#[test]
fn the_story_and_immunity_keep_harm_away() {
    let (mut play, hero) = play();
    let foe = soldier(&mut play, "foe", 2.0);
    let weaker = || effect(Action::EffectAttackDecrease, &[2, 0]);
    object_mut(&mut play, hero).plot = true;
    give(&mut play, foe, weaker(), For::Good, hero);
    give(&mut play, foe, effect(Action::EffectAttackIncrease, &[2, 0]), For::Good, hero);
    assert_eq!(kinds(&object(&play, hero).effects), [Kind::AttackIncrease]);
    const ATTACK_DECREASE: i32 = 20;
    give(&mut play, foe, effect(Action::EffectImmunity, &[ATTACK_DECREASE]), For::Good, foe);
    give(&mut play, hero, weaker(), For::Good, foe);
    assert_eq!(kinds(&object(&play, foe).effects), [Kind::Immunity]);
}

#[test]
fn hit_points_move_along_with_the_constitution() {
    let (mut play, hero) = play();
    give(&mut play, hero, effect(Action::EffectAbilityIncrease, &[CONSTITUTION, 4]), For::Seconds(1.0), hero);
    let points = |play: &Play| (object(play, hero).hit_points, object(play, hero).max_hit_points);
    assert_eq!(points(&play), (60, 60), "two more for each of five levels");
    hurt(&mut play, hero, DamageTypes::UNIVERSAL, 55);
    assert_eq!(points(&play), (5, 60));
    play.script("dies", nothing());
    play.hook(hero, Hook::Death, "dies");
    for _ in 0..60 {
        assert_eq!(play.step(), []);
    }
    assert_eq!(play.step(), [ran("dies", hero)], "without them it has less than none");
    assert_eq!(points(&play), (-11, 50));
}

#[test]
fn the_strongest_state_rules_and_the_others_wait() {
    let (mut play, hero) = play();
    let state = |play: &Play| {
        let hero = object(play, hero);
        let condition = &hero.creature().expect("a creature").condition;
        (condition.state, hero.commandable, condition.faculties.can_move())
    };
    give(&mut play, hero, effect(Action::EffectStunned, &[]), For::Seconds(2.0), hero);
    assert_eq!(state(&play), (Some(State::Stunned), false, false));
    give(&mut play, hero, effect(Action::EffectSleep, &[]), For::Seconds(1.0), hero);
    give(&mut play, hero, effect(Action::EffectConfused, &[]), For::Seconds(3.0), hero);
    assert_eq!(state(&play), (Some(State::Asleep), false, false));
    steps_until(&mut play, |play| state(play).0 == Some(State::Stunned));
    assert_eq!(state(&play), (Some(State::Stunned), false, false));
    steps_until(&mut play, |play| state(play).0 == Some(State::Confused));
    assert_eq!(state(&play), (Some(State::Confused), false, true), "confusion leaves the legs");
    steps_until(&mut play, |play| state(play).0.is_none());
    assert_eq!((state(&play), kinds(&object(&play, hero).effects)), ((None, true, true), vec![]));
}

#[test]
fn a_state_lets_the_script_for_the_end_of_a_round_run_when_it_is_over() {
    let (mut play, hero) = play();
    play.script("round", nothing());
    play.hook(hero, Hook::EndRound, "round");
    play.step();
    give(&mut play, hero, effect(Action::EffectParalyze, &[]), For::Seconds(0.1), hero);
    let (_, runs) = play.until_something_runs();
    assert_eq!(runs, [ran("round", hero)]);
    give(&mut play, hero, effect(Action::EffectFrightened, &[]), For::Seconds(0.1), hero);
    for _ in 0..30 {
        assert_eq!(play.step(), [], "fear is none of them");
    }
}

#[test]
fn fear_and_confusion_are_scripts_that_begin_at_once() {
    let (mut play, hero) = play();
    play.rows("statescripts", "scriptname\n0 ****\n1 ****\n2 flee\n3 stagger");
    for script in ["beats", "flee", "stagger"] {
        play.script(script, nothing());
    }
    play.hook(hero, Hook::Heartbeat, "beats");
    play.step();
    give(&mut play, hero, effect(Action::EffectFrightened, &[]), For::Seconds(1.0), hero);
    let runs = |play: &Play| -> Vec<_> { play.output.happenings().to_vec() };
    let scripts = |play: &Play| -> Vec<String> {
        let scripts = runs(play).into_iter().filter_map(|happening| match happening {
            ke_game::Happening::Script { script, .. } => Some(script.to_string()),
            _ => None,
        });
        scripts.collect()
    };
    assert_eq!(scripts(&play), ["printing", "beats", "flee"]);
    steps_until(&mut play, |play| creature(play, hero).condition.state.is_none());
    give(&mut play, hero, effect(Action::EffectConfused, &[]), For::Seconds(1.0), hero);
    assert_eq!(scripts(&play), ["printing", "beats", "stagger"]);
}

#[test]
fn haste_counts_once_however_often_it_comes() {
    let (mut play, hero) = play();
    let speed = |play: &Play| creature(play, hero).condition.speed.value();
    give(&mut play, hero, effect(Action::EffectHaste, &[]), For::Seconds(1.0), hero);
    give(&mut play, hero, effect(Action::EffectHaste, &[]), For::Seconds(2.0), hero);
    assert_eq!((speed(&play), object(&play, hero).effects.of(Kind::Hastened).count()), (1.5, 1));
    steps_until(&mut play, |play| object(play, hero).effects.of(Kind::Haste).count() == 1);
    assert_eq!(speed(&play), 1.5);
    steps_until(&mut play, |play| object(play, hero).effects.of(Kind::Haste).count() == 0);
    assert_eq!((speed(&play), kinds(&object(&play, hero).effects)), (1.0, vec![]));
}

#[test]
fn points_come_back_again_and_again_until_there_are_enough() {
    let (mut play, hero) = play();
    hurt(&mut play, hero, DamageTypes::UNIVERSAL, 5);
    let regenerate = Code::new().float(1.0).int(2).call(Action::EffectRegenerate);
    give(&mut play, hero, regenerate, For::Good, hero);
    let points = |play: &Play| object(play, hero).hit_points;
    assert_eq!(steps_until(&mut play, |play| points(play) == 47), 61);
    assert_eq!(steps_until(&mut play, |play| points(play) == 49), 61);
    assert_eq!(steps_until(&mut play, |play| points(play) == 50), 61);
}

/// Gives a creature all its abilities, classes and levels, and as many points as it can have.
fn become_(play: &mut Play, id: ObjectId, sheet: Sheet) {
    object_mut(play, id).creature_mut().expect("a creature").sheet = sheet;
    let (hits, force) = most(play, id);
    let object = object_mut(play, id);
    (object.hit_points, object.max_hit_points) = (hits, hits);
    object.creature_mut().expect("a creature").force_points = force;
}

/// The most hit points and Force points that somebody can have.
fn most(play: &Play, id: ObjectId) -> (i32, i32) {
    by_rules(&play.world, &play.content, id, |it| (it.max_hit_points(), it.max_force_points())).expect("a creature")
}

fn points(play: &Play, id: ObjectId) -> (i32, i32) {
    (object(play, id).hit_points, creature(play, id).force_points)
}

#[test]
fn points_come_back_by_themselves_to_the_party_alone() {
    let (mut play, stranger) = play();
    let player = play.world.party.player;
    for id in [stranger, player] {
        become_(&mut play, id, sheet(3, 5));
        object_mut(&mut play, id).creature_mut().expect("a creature").force_points = 0;
    }
    let force = most(&play, player).1;
    for _ in 0..606 {
        play.step();
    }
    assert_eq!(points(&play, player).1, force * 10 / 50, "2 percent in each second");
    assert_eq!(points(&play, stranger).1, 0);
}

#[test]
fn scripts_of_the_second_game_can_keep_hit_points_from_coming_back() {
    let mut play = Play::with_rules(Game::K2);
    let player = play.player(0.0);
    become_(&mut play, player, sheet(0, 5));
    let set_healing_off = |play: &mut Play, off: i32| {
        play.printed(player, Code::new().int(off).call(Action::DisableHealthRegen));
        object_mut(play, player).hit_points = 10;
        (0..500).for_each(|_| drop(play.step()));
        points(play, player).0
    };
    assert_eq!(set_healing_off(&mut play, 1), 10);
    assert_eq!(set_healing_off(&mut play, 0), 12, "one in every four seconds");
}

#[test]
fn who_is_as_light_as_can_be_is_stronger_as_long_as_that_lasts() {
    let mut play = Play::with_rules(Game::K2);
    let player = play.player(0.0);
    let mut sentinel = sheet(3, 5);
    sentinel.classes[0].class = ClassId::JEDI_SENTINEL;
    sentinel.alignment = Alignment::new(99);
    become_(&mut play, player, sentinel);
    object_mut(&mut play, player).creature_mut().expect("a creature").membership.made_by_player = true;
    let before = most(&play, player).0;
    let shift = |play: &mut Play, side, amount| {
        let code = Code::new().int(0).int(amount).int(side).with_call(find("player"));
        play.printed(player, code.call(Action::AdjustAlignment));
    };
    shift(&mut play, 2, 1);
    assert_eq!(kinds(&object(&play, player).effects), [Kind::AbilityIncrease, Kind::Icon, Kind::PureLight]);
    let after = before + 5;
    assert_eq!(most(&play, player).0, after, "a constitution of 13 gives one more on each level");
    play.step();
    assert_eq!(object(&play, player).hit_points, after, "what is too much goes again");
    shift(&mut play, 3, 1);
    assert!(kinds(&object(&play, player).effects).is_empty());
    assert_eq!((most(&play, player).0, object(&play, player).hit_points), (before, before));
}

#[test]
fn the_dark_side_gives_the_player_force_points_at_once() {
    let mut play = Play::with_rules(Game::K2);
    let (player, friend) = (play.player(0.0), play.creature("friend", 3.0));
    let mut consular = sheet(3, 5);
    consular.classes[0].class = ClassId::JEDI_CONSULAR;
    consular.alignment = Alignment::new(1);
    become_(&mut play, player, consular.clone());
    object_mut(&mut play, player).creature_mut().expect("a creature").membership.made_by_player = true;
    consular.growth = Growth::Total { hit_points: 20, force_points: 20 };
    become_(&mut play, friend, consular);
    for id in [player, friend] {
        let (before, had) = (most(&play, id).1, points(&play, id).1 - 60);
        object_mut(&mut play, id).creature_mut().expect("a creature").force_points = had;
        let tag = object(&play, id).tag().to_string();
        let code = Code::new().int(0).int(1).int(3).with_call(find(&tag)).call(Action::AdjustAlignment);
        play.printed(id, code);
        assert!(object(&play, id).effects.has(Kind::PureDark), "{tag}");
        assert_eq!(most(&play, id).1, before + 50, "{tag}");
        let gain = if id == player { 50 } else { 0 };
        assert_eq!(points(&play, id).1, had + gain, "{tag}");
    }
}

#[test]
fn an_object_with_too_many_effects_loses_some() {
    let (mut play, hero) = play();
    let mut give_many = |count: usize, how| {
        let one = || put(effect(Action::EffectAttackIncrease, &[1, 0]), how, "hero");
        play.printed(hero, (0..count).fold(Code::new(), |code, _| code.with_call(one())));
        play.step();
        object(&play, hero).effects.iter().len()
    };
    assert_eq!(give_many(980, For::Good), 980);
    assert_eq!(give_many(20, For::Seconds(60.0)), 1000);
    assert_eq!(give_many(1, For::Good), 1001 - 20 - 21, "all that last for a time, and 21 of the others");
}

#[test]
fn somebody_changes_sides_for_a_time() {
    let mut play = Play::with_rules(Game::K2);
    play.rows("repute", "label friendly\n0 Player 50\n1 Hostile_1 0\n2 Friendly_1 100");
    let (player, beast) = (play.player(0.0), play.creature("beast", 3.0));
    let faction = |play: &Play, id| object(play, id).faction;
    become_(&mut play, player, sheet(0, 5));
    let own = [faction(&play, player), faction(&play, beast)];
    let side = |play: &mut Play, faction, on| {
        give(play, beast, effect(Action::EffectFactionModifier, &[faction]), For::Seconds(1.0), on);
    };
    side(&mut play, 2, beast);
    side(&mut play, 2, player);
    assert_eq!([faction(&play, player), faction(&play, beast)], [own[0], 2], "the player stays who he is");
    side(&mut play, 77, beast);
    assert_eq!(faction(&play, beast), 2, "there is no such faction");
    (0..70).for_each(|_| drop(play.step()));
    assert_eq!(faction(&play, beast), own[1]);
}

#[test]
fn the_force_throws_somebody_five_metres_away_from_whoever_uses_it() {
    let (mut play, hero) = play();
    let jedi = play.creature("jedi", 3.0);
    give(&mut play, jedi, Code::new().call(Action::EffectForcePushed), For::Seconds(0.1), hero);
    let position = |play: &Play| object(play, hero).position();
    assert_eq!(creature(&play, hero).condition.state, Some(State::Pushed));
    assert_eq!(object(&play, hero).orientation.x, 1.0, "he faces the Jedi");
    // Twelve strides of 25 metres in a second, of which the first two come at once.
    assert_eq!(steps_until(&mut play, |play| (position(play).x - -5.0).abs() < 0.001), 10);
    let state = |play: &Play| creature(play, hero).condition.clone();
    assert_eq!((state(&play).state, state(&play).faculties.can_move()), (None, false));
    let steps = steps_until(&mut play, |play| state(play).faculties.can_move());
    assert_eq!(steps, 150, "2.55 seconds, of which four steps are over");
    assert_eq!(position(&play).x, -5.0);
}

#[test]
fn somebody_behind_stops_who_is_thrown_unless_the_script_says_otherwise() {
    // The two keep 1.21 metres between them.
    for (ignores_walls, end) in [(0, -0.79), (1, -5.0)] {
        let mut play = Play::with_rules(Game::K1);
        let (hero, _) = (play.creature("hero", 0.0), play.creature("other", -2.0));
        let place = Code::new().int(ignores_walls).float(0.0).float(4.0).float(0.0).float(0.0).call(Action::Location);
        give(&mut play, hero, place.call(Action::EffectForcePushTargeted), For::Seconds(0.1), hero);
        (0..30).for_each(|_| drop(play.step()));
        let x = object(&play, hero).position().x;
        assert!((x - end).abs() < 0.01, "{x} instead of {end}");
    }
}

#[test]
fn the_blind_miss_half_of_the_time() {
    let mut play = Play::with_rules(Game::K2);
    play.rows("visualeffects", "type_fd\n5002 D");
    let hero = play.creature("hero", 0.0);
    give(&mut play, hero, effect(Action::EffectBlind, &[]), For::Seconds(5.0), hero);
    let effects = &object(&play, hero).effects;
    assert_eq!(kinds(effects), [Kind::Visual, Kind::Vision, Kind::Blindness, Kind::MissChance]);
    assert_eq!(effects.of(Kind::MissChance).next().map(|effect| effect.ints[0]), Some(50));
    assert_eq!(by_rules(&play.world, &play.content, hero, |it| it.is_blind), Some(true));
}

#[test]
fn lent_hit_points_go_first() {
    let (mut play, hero) = play();
    for amount in [5, 10] {
        give(&mut play, hero, effect(Action::EffectTemporaryHitpoints, &[amount]), For::Good, hero);
    }
    let points = |play: &Play| (object(play, hero).hit_points, object(play, hero).all_hit_points());
    assert_eq!(points(&play), (50, 65));
    hurt(&mut play, hero, DamageTypes::UNIVERSAL, 3);
    assert_eq!(points(&play), (50, 62));
    hurt(&mut play, hero, DamageTypes::UNIVERSAL, 8);
    assert_eq!(points(&play), (44, 44), "with the first effect used up, the points of the second are lost");
}

#[test]
fn who_lives_on_lent_points_dies_when_they_are_taken_back() {
    let (mut play, hero) = play();
    give(&mut play, hero, effect(Action::EffectTemporaryHitpoints, &[10]), For::Seconds(1.0), hero);
    object_mut(&mut play, hero).hit_points = -5;
    assert!(!play.world.is_dead(hero));
    let steps = steps_until(&mut play, |play| play.world.is_dead(hero));
    assert_eq!((steps, object(&play, hero).hit_points), (61, -11));
}

#[test]
fn poison_works_again_and_again_until_its_time_is_over() {
    let (mut play, hero) = play();
    play.rows(
        "poison",
        "dc_save duration period dam_hp dam_fp dam_str dam_dex dam_con dam_int dam_wis dam_chr\n\
         0 100 10 3 4 0 0 1 0 0 0 0\n1 0 10 3 4 0 0 1 0 0 0 0",
    );
    let poisoned = || Code::new().object(0).call(Action::GetIsPoisoned).call(Action::PrintInteger);
    give(&mut play, hero, effect(Action::EffectPoison, &[1]), For::Good, hero);
    assert_eq!(
        (play.printed(hero, poisoned()), object(&play, hero).hit_points),
        (vec!["0".to_owned()], 50),
        "withstood"
    );
    give(&mut play, hero, effect(Action::EffectPoison, &[0]), For::Good, hero);
    let loss = |play: &Play| {
        let loss = object(play, hero).effects.of(Kind::AbilityDecrease).next();
        (object(play, hero).hit_points, loss.map(|effect| effect.ints[1]))
    };
    assert_eq!(loss(&play), (46, Some(1)), "it works at once");
    assert_eq!(play.printed(hero, poisoned()), ["1"]);
    assert_eq!(steps_until(&mut play, |play| loss(play).0 == 42), 180);
    assert_eq!(loss(&play), (42, Some(2)), "the loss of dexterity grows");
    steps_until(&mut play, |play| loss(play).1.is_none());
    assert_eq!(object(&play, hero).hit_points, 34, "four times in ten seconds");
    assert_eq!(play.printed(hero, poisoned()), ["0"]);
}

#[test]
fn a_shield_takes_damage_until_it_is_used_up() {
    let (mut play, hero) = play();
    play.rows("visualeffects", "type_fd\n2040 D\n2032 D");
    play.rows(
        "forceshields",
        "visualeffectdef damageflags vulnerflags resistance amount appearance_01 visualeffect_01\n0 2040 256 128 300 20 7 2032",
    );
    give(&mut play, hero, effect(Action::EffectForceShield, &[0]), For::Seconds(60.0), hero);
    let picture = |play: &Play| -> Vec<_> {
        let pictures = snapshot(&play.world, &play.content).effects;
        pictures.into_iter().map(|picture| (picture.look, picture.on, picture.lasts)).collect()
    };
    assert_eq!(picture(&play), [(EffectLook::Row(2040), EffectTarget::Object(hero), true)]);
    hurt(&mut play, hero, DamageTypes::FIRE, 15);
    hurt(&mut play, hero, DamageTypes::ACID, 3);
    assert_eq!(object(&play, hero).hit_points, 47, "only fire is kept out");
    hurt(&mut play, hero, DamageTypes::FIRE, 9);
    assert_eq!(object(&play, hero).hit_points, 43, "the last 5 that it could take");
    assert_eq!((kinds(&object(&play, hero).effects), picture(&play)), (vec![], vec![]));
    object_mut(&mut play, hero).creature_mut().expect("a creature").appearance = 7;
    give(&mut play, hero, effect(Action::EffectForceShield, &[0]), For::Seconds(60.0), hero);
    give(&mut play, hero, effect(Action::EffectForceShield, &[0]), For::Seconds(60.0), hero);
    assert_eq!(picture(&play), [(EffectLook::Row(2032), EffectTarget::Object(hero), true)], "there is one at a time");
}

#[test]
fn a_picture_at_a_place_belongs_to_nobody() {
    let (mut play, hero) = play();
    let place = find("hero").call(Action::GetLocation);
    let picture = link(effect(Action::EffectVisualEffect, &[3003, 0]), effect(Action::EffectVisualEffect, &[1001, 0]));
    let code = Code::new().float(5.0).with_call(place).with_call(picture).int(1).call(Action::ApplyEffectAtLocation);
    play.printed(hero, code);
    let seen: Vec<_> =
        snapshot(&play.world, &play.content).effects.into_iter().map(|it| (it.look, it.on, it.lasts)).collect();
    let here = EffectTarget::Place(Place::default());
    assert_eq!(seen, [(EffectLook::Row(3003), here, false), (EffectLook::Row(1001), here, false)]);
}

#[test]
fn a_picture_that_shows_once_stays_listed_for_a_second() {
    let (mut play, hero) = play();
    play.rows("visualeffects", "type_fd\n1001 F\n2026 D");
    let listed = |play: &Play| -> Vec<u32> {
        snapshot(&play.world, &play.content).effects.iter().map(|picture| picture.id).collect()
    };
    give(&mut play, hero, effect(Action::EffectVisualEffect, &[1001, 0]), For::Good, hero);
    assert_eq!((listed(&play), kinds(&object(&play, hero).effects)), (vec![1], vec![]));
    assert_eq!(steps_until(&mut play, |play| listed(play).is_empty()), 60);
    let beam = |source| Code::new().int(0).int(0).with_call(find(source)).int(2026).call(Action::EffectBeam);
    give(&mut play, hero, beam("hero"), For::Seconds(1.0), hero);
    assert_eq!((listed(&play), steps_until(&mut play, |play| listed(play).is_empty())), (vec![2], 61));
    give(&mut play, hero, beam("nobody"), For::Once, hero);
    let pictures = snapshot(&play.world, &play.content).effects;
    assert_eq!((listed(&play), pictures[0].source), (vec![3], Some(hero)), "it comes from whoever made it");
}

#[test]
fn death_ends_effects_but_not_those_in_the_table() {
    let (mut play, hero) = play();
    play.rows("removefxondeath", "effecttype\n0 22");
    give(&mut play, hero, effect(Action::EffectHaste, &[]), For::Good, hero);
    give(&mut play, hero, effect(Action::EffectImmunity, &[2]), For::Good, hero);
    give(&mut play, hero, effect(Action::EffectDeath, &[0, 1]), For::Once, hero);
    assert!(play.world.is_dead(hero));
    assert_eq!(kinds(&object(&play, hero).effects), [Kind::Immunity]);
    assert_eq!(creature(&play, hero).condition.speed.value(), 1.0);
}

#[test]
fn only_powers_are_kept_from_killing_by_immunity() {
    const DEATH: i32 = 32;
    let (mut play, hero) = play();
    give(&mut play, hero, effect(Action::EffectImmunity, &[DEATH]), For::Good, hero);
    let asked = find("nobody").int(DEATH).object(0).call(Action::GetIsImmune);
    assert_eq!(play.printed(hero, asked.call(Action::PrintInteger)), ["1"]);
    give(&mut play, hero, effect(Action::EffectDeath, &[0, 1]), For::Once, hero);
    assert!(play.world.is_dead(hero), "no power is behind it");
}

#[test]
fn a_portrait_shows_what_is_special_about_a_member_of_the_party() {
    let (mut play, hero) = play();
    play.world.party.join(hero);
    play.rows(
        "effecticon",
        "iconresref good priority\n0 **** 1 1\n1 slow 0 64\n2 speed 1 20\n3 heal 1 30\n4 odd **** 9",
    );
    let portrait =
        |play: &Play| view(&play.world, &play.content, &play.output).party.pop().expect("the hero joined last");
    assert_eq!(portrait(&play).mark, MemberMark::Effects { helping: 0, hindering: 0 });

    let with_icon = |row| {
        let helped = effect(Action::EffectAttackIncrease, &[1, 0]);
        Code::new().int(row).with_call(helped).call(Action::SetEffectIcon)
    };
    for row in [1, 2, 1, 3, 0, 4] {
        give(&mut play, hero, with_icon(row), For::Good, hero);
    }
    assert_eq!(portrait(&play).mark, MemberMark::Effects { helping: 2, hindering: 1 });
    assert_eq!(object(&play, hero).effects.of(Kind::AttackIncrease).count(), 6);

    assert!(!portrait(&play).is_poisoned);
    give(&mut play, hero, effect(Action::EffectStunned, &[]), For::Seconds(60.0), hero);
    assert_eq!(portrait(&play).mark, MemberMark::Debilitated);
    object_mut(&mut play, hero).creature_mut().expect("a creature").sheet.experience = 1_000_000;
    assert_eq!(portrait(&play).mark, MemberMark::LevelUp);
    hurt(&mut play, hero, DamageTypes::ACID, 60);
    assert_eq!(portrait(&play).mark, MemberMark::Fallen);
}

#[test]
fn a_world_with_effects_goes_on_after_loading() {
    let (mut play, hero) = play();
    let pair = link(effect(Action::EffectStunned, &[]), effect(Action::EffectTemporaryHitpoints, &[7]));
    give(&mut play, hero, pair, For::Seconds(1.0), hero);
    let mut other =
        Play { world: World::restore(&play.world.store()).expect("a whole file"), ..Play::with_rules(Game::K1) };
    for _ in 0..100 {
        play.step();
        other.step();
    }
    assert!(!object(&play, hero).effects.has(Kind::State));
    assert_eq!(play.world, other.world);
}
