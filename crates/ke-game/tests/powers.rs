//! Casting powers: what it takes, how long it lasts, and what the target hears of it.

mod common;

use common::{Code, Play, ran, resref};
use ke_formats::{Game, ResId, ResType};
use ke_frame::ObjectId;
use ke_game::ai::Senses;
use ke_game::effect::Kind;
use ke_game::faction::Factions;
use ke_game::object::{self, Creature, Hook, Object};
use ke_game::power::{self, Ability, Cast};
use ke_math::Vec3;
use ke_rules::testing::{sheet, table};
use ke_rules::{FeatId, PowerId};
use ke_script::Action;

/// Rows of the made-up `spells.2da`. Each takes half a second to prepare and one to cast, except for the third.
const HEAL: i32 = 1;
const PUSH: i32 = 3;
const STANCE: i32 = 4;
/// It flies, and reaches 10 metres.
const FEAR: i32 = 5;

/// The impact scripts of all of them.
const SCRIPTS: [&str; 4] = ["sp_hea", "sp_psh", "sp_sta", "sp_fea"];

/// A game with made-up rules, somebody with 30 Force points who is on the fifth level of a class that uses the Force, and
/// somebody else so many metres away. Every power tells what it is, whom it hits and on which level.
fn play(game: Game, distance: f32) -> (Play, ObjectId, ObjectId) {
    let mut play = Play::with_rules(game);
    let mut add = |name: &str, text: &str| play.content.insert(ResId::new(resref(name), ResType::TWO_DA), table(text));
    add(
        "appearance",
        "label moverate modeltype sizecategory race perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk
0 Person PLAYER F 3 P_Person 0.35 0.4 0.25 1.6 50 5.4 1.7",
    );
    add("creaturespeed", "2daname walkrate runrate\n0 PLAYER 3.2 5.4");
    play.player(-30.0);
    let jedi = person(&mut play, "jedi", 0.0);
    let foe = person(&mut play, "foe", distance);
    play.object(foe).faction = 1;
    play.world.factions = Factions::read(&table("label hostile friendly\n0 Player 0 100\n1 Hostile 100 0"));
    let told = print(Code::new().call(Action::GetSpellId))
        .with_call(Code::new().call(Action::GetSpellTargetObject).call(Action::GetTag).call(Action::PrintString))
        .with_call(print(Code::new().object(0).call(Action::GetCasterLevel)));
    for script in SCRIPTS {
        play.script(script, told.clone().end());
    }
    // They have to come to themselves and see each other first.
    for _ in 0..600 {
        play.step();
    }
    (play, jedi, foe)
}

fn person(play: &mut Play, tag: &str, x: f32) -> ObjectId {
    let id = play.creature(tag, x);
    let object = play.object(id);
    (object.hit_points, object.max_hit_points) = (50, 50);
    let creature = object.creature_mut().expect("a creature");
    (creature.sheet, creature.force_points) = (sheet(3, 5), 30);
    creature.routine.senses = Senses::new(40.0, 40.0);
    id
}

fn object(play: &Play, id: ObjectId) -> &Object {
    play.world.objects.get(id).expect("it is there")
}

fn creature(play: &Play, id: ObjectId) -> &Creature {
    object(play, id).creature().expect("a creature")
}

fn find(tag: &str) -> Code {
    Code::new().int(0).string(tag).call(Action::GetObjectByTag)
}

/// Code that prints the number that another piece of code gives.
fn print(number: Code) -> Code {
    number.call(Action::PrintInteger)
}

/// Code that casts a power on somebody.
fn cast(power: i32, target: &str) -> Code {
    (0..5)
        .fold(Code::new(), |code, _| code.int(0))
        .with_call(find(target))
        .int(power)
        .call(Action::ActionCastSpellAtObject)
}

/// Code that puts an effect on somebody for good.
fn put(effect: Code, on: &str) -> Code {
    Code::new().float(0.0).with_call(find(on)).with_call(effect).int(2).call(Action::ApplyEffectToObject)
}

/// Makes steps until something is printed, and gives back how many and what. Nothing within ten seconds is `None`.
fn until_told(play: &mut Play) -> Option<(u32, Vec<String>)> {
    (1..=600).find_map(|steps| {
        play.step();
        (!play.output.printed.is_empty()).then(|| (steps, play.output.printed.clone()))
    })
}

#[test]
fn a_power_arrives_when_it_is_prepared_and_has_cost_force_points() {
    let (mut play, jedi, _) = play(Game::K1, 5.0);
    play.printed(jedi, cast(HEAL, "jedi"));
    assert_eq!(creature(&play, jedi).force_points, 30, "it isn't cast yet");
    assert_eq!(until_told(&mut play), Some((30, vec!["1".into(), "jedi".into(), "5".into()])));
    assert_eq!(creature(&play, jedi).force_points, 20);
    assert_eq!(until_told(&mut play), None, "it happens once");
    assert!(object(&play, jedi).tasks.is_empty());
}

#[test]
fn a_power_that_flies_hits_the_target_where_it_is_by_then() {
    let (mut play, jedi, foe) = play(Game::K1, 8.0);
    let place = Code::new().call(Action::GetSpellTargetLocation).call(Action::GetPositionFromLocation);
    let distance = Code::new().int(9).int(18).with_call(place.call(Action::VectorMagnitude));
    play.script("sp_fea", distance.call(Action::PrintFloat).end());
    play.printed(jedi, cast(FEAR, "foe"));
    for _ in 0..40 {
        play.step();
    }
    play.world.objects.set_position(foe, Vec3::new(3.0, 4.0, 0.0));
    // Half a second and 971 milliseconds after the beginning, of which 40 steps are over.
    let (steps, told) = until_told(&mut play).expect("it arrives");
    assert_eq!(steps, 89 - 40);
    assert_eq!(told.iter().map(|told| told.trim().parse()).collect::<Vec<_>>(), [Ok(5.0_f32)]);
}

#[test]
fn a_caster_who_is_too_far_away_runs_until_the_target_is_in_range() {
    let (mut play, jedi, _) = play(Game::K1, 20.0);
    play.printed(jedi, cast(FEAR, "foe"));
    let (steps, _) = until_told(&mut play).expect("it arrives");
    assert!(steps > 150, "he has to run about 10 metres first, not {steps} steps");
    let distance = 20.0 - object(&play, jedi).position().x;
    // The range of the power, and the space that both bodies need, a little less.
    assert!((10.5..=10.7).contains(&distance), "he stands {distance} m away");
}

#[test]
fn nobody_casts_at_a_stranger_whom_he_has_not_noticed() {
    let (mut play, jedi, foe) = play(Game::K1, 5.0);
    play.object(jedi).creature_mut().expect("a creature").routine.senses = Senses::default();
    play.printed(jedi, cast(FEAR, "foe"));
    assert_eq!((until_told(&mut play), object(&play, jedi).tasks.is_empty()), (None, true));
    assert!(object(&play, foe).powers.last.is_none());
}

#[test]
fn whoever_lacks_force_points_casts_nothing_unless_it_is_an_ability_of_his_own() {
    let (mut play, jedi, _) = play(Game::K1, 5.0);
    play.object(jedi).creature_mut().expect("a creature").force_points = 9;
    play.printed(jedi, cast(HEAL, "jedi"));
    assert_eq!(until_told(&mut play), None);
    let ability = Ability { power: PowerId(HEAL as u16), is_ready: true, level: 7 };
    play.object(jedi).creature_mut().expect("a creature").abilities.push(ability);
    play.printed(jedi, cast(HEAL, "jedi"));
    let told = until_told(&mut play).map(|(_, told)| told);
    assert_eq!(told, Some(vec!["1".into(), "jedi".into(), "7".into()]), "it has a level of its own");
    assert_eq!(creature(&play, jedi).force_points, 9);
}

#[test]
fn what_effects_have_lent_is_spent_first() {
    let (mut play, jedi, _) = play(Game::K1, 5.0);
    play.printed(jedi, put(Code::new().int(4).call(Action::EffectTemporaryForcePoints), "jedi"));
    play.printed(jedi, cast(HEAL, "jedi"));
    until_told(&mut play).expect("it arrives");
    let jedi = creature(&play, jedi);
    assert_eq!((jedi.force_points, jedi.condition.lent_force_points), (24, 0));
}

#[test]
fn with_force_body_a_power_takes_hit_points_too() {
    let (mut play, jedi, _) = play(Game::K2, 5.0);
    play.script("sp_hea", print(Code::new().call(Action::GetSpellForcePointCost)).end());
    play.printed(jedi, cast(HEAL, "jedi"));
    assert_eq!(until_told(&mut play).map(|(_, told)| told), Some(vec!["10".into()]));
    play.printed(jedi, put(Code::new().int(0).call(Action::EffectForceBody), "jedi"));
    play.printed(jedi, cast(HEAL, "jedi"));
    assert_eq!(until_told(&mut play).map(|(_, told)| told), Some(vec!["5".into()]));
    assert_eq!((creature(&play, jedi).force_points, object(&play, jedi).hit_points), (15, 45));
}

#[test]
fn scripts_of_the_second_game_teach_powers_and_feats() {
    let (mut play, jedi, _) = play(Game::K2, 5.0);
    let about = |number, action| find("jedi").int(number).call(action);
    let ask = |play: &mut Play, number, action| play.printed(jedi, print(about(number, action)));
    for (teach, ask_for) in [(Action::GrantSpell, Action::GetSpellAcquired), (Action::GrantFeat, Action::GetHasFeat)] {
        assert_eq!(ask(&mut play, 1, ask_for), ["0"], "{ask_for:?}");
        play.printed(jedi, about(1, teach).with_call(about(1, teach)));
        assert_eq!(ask(&mut play, 1, ask_for), ["1"], "{ask_for:?}");
    }
    let sheet = &creature(&play, jedi).sheet;
    assert_eq!((&sheet.classes[0].powers[..], &sheet.feats[..]), (&[PowerId(1)][..], &[FeatId(1)][..]), "once each");
    assert_eq!(play.printed(jedi, print(Code::new().int(HEAL).call(Action::GetSpellBaseForcePointCost))), ["10"]);
}

#[test]
fn a_form_for_lightsabers_does_nothing_without_one() {
    /// Rows of `spells.2da` of the second game.
    const SORESU: i32 = 260;
    const FORCE_FOCUS: i32 = 265;
    let (mut play, jedi, _) = play(Game::K2, 5.0);
    let form = |number, action| Code::new().int(number).with_call(find("jedi")).call(action);
    let is_active = |play: &mut Play, number| play.printed(jedi, print(form(number, Action::IsFormActive)));
    play.printed(jedi, form(FORCE_FOCUS, Action::SetCurrentForm));
    assert_eq!(is_active(&mut play, FORCE_FOCUS), ["0"], "nobody takes on a form that he hasn't learned");
    let powers = &mut play.object(jedi).creature_mut().expect("a creature").sheet.classes[0].powers;
    powers.extend([SORESU, FORCE_FOCUS].map(|form| PowerId(form as u16)));
    for (number, works) in [(FORCE_FOCUS, "1"), (SORESU, "0")] {
        play.printed(jedi, form(number, Action::SetCurrentForm));
        assert_eq!(is_active(&mut play, number), [works]);
        assert_eq!(object(&play, jedi).powers.form, Some(PowerId(number as u16)));
    }
}

#[test]
fn a_power_that_needs_a_lightsaber_fails_without_one() {
    let (mut play, jedi, _) = play(Game::K1, 5.0);
    play.printed(jedi, cast(PUSH, "foe"));
    assert_eq!((until_told(&mut play), creature(&play, jedi).force_points), (None, 30));
}

#[test]
fn a_net_stops_a_power_after_it_was_paid_for() {
    let (mut play, jedi, _) = play(Game::K1, 5.0);
    play.printed(jedi, put(Code::new().call(Action::EffectEntangle), "jedi"));
    assert!(object(&play, jedi).effects.has(Kind::Entangled));
    play.printed(jedi, cast(HEAL, "jedi"));
    assert_eq!((until_told(&mut play), creature(&play, jedi).force_points), (None, 20));
}

#[test]
fn a_power_on_somebody_who_falls_meanwhile_is_given_up() {
    let (mut play, jedi, foe) = play(Game::K1, 5.0);
    play.printed(jedi, cast(FEAR, "foe"));
    for _ in 0..10 {
        play.step();
    }
    play.act(|ctx| ke_game::combat::kill(ctx, foe, jedi));
    assert_eq!((until_told(&mut play), creature(&play, jedi).force_points), (None, 30));
}

#[test]
fn a_power_for_show_does_nothing() {
    let (mut play, jedi, _) = play(Game::K1, 5.0);
    let fake = Code::new().int(0).with_call(find("foe")).int(FEAR).call(Action::ActionCastFakeSpellAtObject);
    play.printed(jedi, fake);
    assert_eq!((until_told(&mut play), creature(&play, jedi).force_points), (None, 30));
    assert_eq!(play.printed(jedi, print(Code::new().call(Action::GetSpellId))), ["5"], "but he remembers it");
}

#[test]
fn a_thing_casts_at_once_and_for_nothing() {
    let (mut play, ..) = play(Game::K1, 5.0);
    let chest = play.place(object::Kind::Placeable(Box::default()), "chest", 6.0);
    let told = play.printed(chest, cast(HEAL, "foe"));
    assert_eq!(told, [] as [&str; 0], "it knows no power, and it isn't its turn yet");
    let told = until_told(&mut play).map(|(_, told)| told);
    assert_eq!(told, Some(vec!["-1".into(), "foe".into(), "10".into()]), "only creatures say which power it is");
}

#[test]
fn an_item_works_on_the_level_of_whoever_uses_it() {
    let (mut play, jedi, foe) = play(Game::K1, 5.0);
    let by = Code::new().call(Action::GetSpellCastItem).call(Action::GetTag).call(Action::PrintString);
    play.script("sp_hea", by.with_call(print(Code::new().object(0).call(Action::GetCasterLevel))).end());
    let item = play.place(object::Kind::Waypoint(Box::default()), "medpac", 0.0);
    let what = Cast { power: PowerId(HEAL as u16), target: foe, place: Vec3::ZERO, item };
    play.act(|ctx| power::release(ctx, jedi, &what));
    assert_eq!(until_told(&mut play), Some((1, vec!["medpac".into(), "5".into()])));
    assert_eq!(object(&play, jedi).powers.last.map(|last| last.place), Some(object(&play, foe).position()));
}

#[test]
fn the_effects_of_the_impact_script_belong_to_the_power_and_later_ones_do_not() {
    let (mut play, jedi, _) = play(Game::K1, 5.0);
    let bonus = |amount| Code::new().int(0).int(amount).call(Action::EffectAttackIncrease);
    let later = Code::new().piece(put(bonus(2), "jedi")).float(0.1).call(Action::DelayCommand);
    play.script("sp_hea", put(bonus(1), "jedi").with_call(later).end());
    play.printed(jedi, cast(HEAL, "jedi"));
    for _ in 0..60 {
        play.step();
    }
    let effects = object(&play, jedi).effects.of(Kind::AttackIncrease);
    let spells: Vec<(i32, i32)> = effects.map(|effect| (effect.ints[0], effect.spell)).collect();
    assert_eq!(spells, [(1, HEAL), (2, -1)]);
}

#[test]
fn a_target_hears_who_casts_at_it_and_holds_harm_against_him() {
    let (mut play, jedi, foe) = play(Game::K1, 5.0);
    let heard = Code::new().call(Action::GetLastSpellCaster).call(Action::GetTag).call(Action::PrintString);
    let heard = heard.with_call(print(Code::new().call(Action::GetLastSpell)));
    play.script("heard", heard.with_call(print(Code::new().call(Action::GetLastSpellHarmful))).end());
    play.hook(foe, Hook::SpellCastAt, "heard");
    let tell = |is_harmful| {
        let event = Code::new().int(is_harmful).int(77).object(0).call(Action::EventSpellCastAt);
        event.with_call(find("foe")).call(Action::SignalEvent)
    };
    play.printed(jedi, put(Code::new().int(1).call(Action::EffectInvisibility), "jedi"));
    assert_eq!(play.printed(jedi, tell(0)), ["jedi", "77", "0"]);
    assert!(!object(&play, foe).harm.hostile.is_valid() && object(&play, jedi).effects.has(Kind::Invisibility));
    assert_eq!(play.printed(jedi, tell(1)), ["jedi", "77", "1"]);
    assert_eq!(object(&play, foe).harm.hostile, jedi);
    assert!(!object(&play, jedi).effects.has(Kind::Invisibility), "whoever does harm shows himself");
}

#[test]
fn powers_are_resisted_by_the_dice_and_by_effects() {
    for (game, of_a_stance) in [(Game::K1, "-1"), (Game::K2, "0")] {
        let (mut play, jedi, _) = play(game, 5.0);
        let resist = || print(find("foe").object(0).call(Action::ResistForce));
        let release = |play: &mut Play, power: i32| {
            let what = Cast {
                power: PowerId(power as u16),
                target: ObjectId::INVALID,
                place: Vec3::ZERO,
                item: ObjectId::INVALID,
            };
            play.act(|ctx| power::release(ctx, jedi, &what));
            play.step();
        };
        release(&mut play, STANCE);
        assert_eq!(play.printed(jedi, resist()), [of_a_stance], "it is no power of the Force");
        release(&mut play, FEAR);
        assert_eq!(play.printed(jedi, resist()), ["0"]);
        play.printed(jedi, put(Code::new().int(100).call(Action::EffectForceResistanceIncrease), "foe"));
        assert_eq!(play.printed(jedi, resist()), ["1"], "no die is so high");
        play.printed(jedi, put(Code::new().int(FEAR).call(Action::EffectSpellImmunity), "foe"));
        assert_eq!(play.printed(jedi, resist()), ["2"]);
    }
}

/// The groups of the made-up powers and feats that help, that harm and that are feats.
const HELPS: i32 = 0x1808;
const HARMS: i32 = 0xF1FF;
const FEATS: i32 = 0x1104;

/// Code that chooses something for the creature that runs it: the strongest, or anything.
fn best(group: i32, strength: i32, without: (i32, i32)) -> Code {
    let arguments = Code::new().int(without.1).int(without.0).int(0).object(0).int(strength).int(group);
    arguments.call(Action::GetCreatureTalentBest)
}

/// What a creature chooses in many tries, each thing once, by kind and number.
fn choices(play: &mut Play, id: ObjectId, talent: &Code) -> Vec<(i32, i32)> {
    let part = |action| print(talent.clone().call(action));
    let mut found: Vec<(i32, i32)> = (0..40)
        .map(|_| {
            // The same talent is asked for its two parts, so chance has to choose alike both times.
            let before = play.world.random.effects.clone();
            let kind = play.printed(id, part(Action::GetTypeFromTalent))[0].parse().expect("a number");
            let after = std::mem::replace(&mut play.world.random.effects, before);
            let number = play.printed(id, part(Action::GetIdFromTalent))[0].parse().expect("a number");
            assert_eq!(play.world.random.effects, after);
            (kind, number)
        })
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

/// Somebody who has learned four powers and two feats. He may wear what forbids nothing.
fn learned(play: &mut Play, id: ObjectId) {
    let creature = play.object(id).creature_mut().expect("a creature");
    creature.sheet.classes[0].powers = [HEAL, 2, PUSH, FEAR].map(|power| PowerId(power as u16)).to_vec();
    creature.sheet.feats = vec![FeatId(2), FeatId(3)];
    creature.force_points = 200;
}

#[test]
fn a_creature_chooses_among_what_it_can_do_and_afford() {
    let (mut play, jedi, _) = play(Game::K1, 5.0);
    assert_eq!(choices(&mut play, jedi, &best(-1, -1, (-1, -1))), [(-1, -1)], "it has learned nothing");
    learned(&mut play, jedi);
    assert_eq!(choices(&mut play, jedi, &best(HELPS, -1, (-1, -1))), [(0, HEAL), (0, 2)]);
    assert_eq!(choices(&mut play, jedi, &best(HARMS, -1, (-1, -1))), [(0, FEAR), (1, 2), (1, 3)]);
    assert_eq!(choices(&mut play, jedi, &best(HELPS, -1, (0, HEAL))), [(0, 2)], "it has just done that");
    play.object(jedi).creature_mut().expect("a creature").force_points = 10;
    assert_eq!(choices(&mut play, jedi, &best(HELPS, -1, (-1, -1))), [(0, HEAL)], "the other one costs 25");
    play.act(|ctx| ke_game::combat::kill(ctx, jedi, jedi));
    assert_eq!(choices(&mut play, jedi, &best(HELPS, -1, (-1, -1))), [(-1, -1)]);
}

#[test]
fn the_strongest_feat_wins_but_of_the_powers_the_last_one() {
    let (mut play, jedi, _) = play(Game::K1, 5.0);
    learned(&mut play, jedi);
    assert_eq!(choices(&mut play, jedi, &best(FEATS, 1, (-1, -1))), [(1, 3)]);
    // The original forgets how strong the others were.
    play.object(jedi).creature_mut().expect("a creature").sheet.classes[0].powers.reverse();
    assert_eq!(choices(&mut play, jedi, &best(HELPS, 1, (-1, -1))), [(0, HEAL)], "although the other is stronger");
}

#[test]
fn abilities_count_only_beside_a_class_without_the_force() {
    let (mut play, jedi, _) = play(Game::K1, 5.0);
    let ability = |power: i32| Ability { power: PowerId(power as u16), is_ready: true, level: 7 };
    play.object(jedi).creature_mut().expect("a creature").abilities = vec![ability(HEAL), ability(STANCE)];
    assert_eq!(choices(&mut play, jedi, &best(-1, -1, (-1, -1))), [(-1, -1)]);
    play.object(jedi).creature_mut().expect("a creature").sheet = sheet(0, 5);
    assert_eq!(choices(&mut play, jedi, &best(-1, -1, (-1, -1))), [(0, HEAL)], "nobody chooses the stance by itself");
    let level = print(Code::new().object(0).call(Action::GetCasterLevel));
    play.script("sp_hea", level.end());
    let used = Code::new().object(0).with_call(best(-1, -1, (-1, -1))).call(Action::ActionUseTalentOnObject);
    play.printed(jedi, used);
    assert_eq!(until_told(&mut play).map(|(_, told)| told), Some(vec!["7".into()]));
}

#[test]
fn a_talent_for_a_feat_becomes_an_attack() {
    let (mut play, jedi, foe) = play(Game::K1, 2.0);
    learned(&mut play, jedi);
    let used = find("foe").with_call(best(FEATS, 1, (-1, -1))).call(Action::ActionUseTalentOnObject);
    play.printed(jedi, used);
    assert_eq!(creature(&play, jedi).combat.targets.chosen, foe);
}

#[test]
fn the_objects_in_a_shape_come_from_west_to_east() {
    let (mut play, jedi, _) = play(Game::K1, 5.0);
    for (tag, x) in [("near", 7.0), ("far", 14.0)] {
        play.creature(tag, x);
    }
    play.place(object::Kind::Waypoint(Box::default()), "mark", 6.0);
    let search = |types: i32, action| {
        let place = find("foe").call(Action::GetLocation);
        let from = Code::new().float(0.0).float(0.0).float(0.0);
        let shape = from.int(types).int(0).with_call(place).float(5.0).int(4).call(action);
        shape.call(Action::GetTag).call(Action::PrintString)
    };
    let all = |types| {
        let next = search(types, Action::GetNextObjectInShape);
        search(types, Action::GetFirstObjectInShape).with_call(next.clone()).with_call(next.clone()).with_call(next)
    };
    assert_eq!(play.printed(jedi, all(1)), ["jedi", "foe", "near", ""], "creatures within five metres of the foe");
    assert_eq!(play.printed(jedi, all(0x7FFF)), ["jedi", "foe", "mark", "near"]);
}

#[test]
fn the_scripts_run_on_the_caster() {
    let (mut play, jedi, _) = play(Game::K1, 5.0);
    play.printed(jedi, cast(HEAL, "foe"));
    let runs = (0..60).flat_map(|_| play.step()).filter(|(script, _)| SCRIPTS.contains(&script.as_str()));
    assert_eq!(runs.collect::<Vec<_>>(), [ran("sp_hea", jedi)]);
}
