//! What is seen and heard of shots and powers.

use crate::common::arena::{Fight, RIGHT, SECOND};
use crate::common::{Code, nothing, resref};
use ke_formats::{Game, ResId, ResType};
use ke_frame::{
    Command, EffectLook, EffectTarget, Flight, FlightEnd, FlightStart, Leg, ObjectId, PlayerAction, Snapshot, Sound,
    SoundChange, SoundEvent, SoundGroup,
};
use ke_game::{combat, snapshot};
use ke_math::Vec3;
use ke_rules::PowerId;
use ke_rules::testing::{self, sheet, table};
use ke_script::Action;

/// The names and groups of the sounds that play once.
type Heard = Vec<(String, SoundGroup, Vec3)>;

/// Somebody with a pistol, and an enemy 21 metres to the east of him. Its bolts take half a second for that.
fn shooters() -> (Fight, ObjectId) {
    let mut fight = Fight::new(Game::K1);
    let foe = fight.foe("foe", 21.0);
    let weapons = testing::tables("baseitems").expect("the made-up table");
    let weapons = weapons.with_changes(&table("ammunitiontype\n4 1"));
    fight.play.content.insert(ResId::new(resref("baseitems"), ResType::TWO_DA), weapons);
    fight.play.rows(
        "ammunitiontypes",
        "model0 model1 shotsound0 shotsound1 impactsound0 impactsound1 muzzleflash shieldhit
0 **** **** **** **** **** **** **** ****
1 bolt strongbolt shot strongshot hit stronghit flash 1",
    );
    fight.arm(fight.hero, "pistol", RIGHT);
    fight.settle();
    (fight, foe)
}

fn picture(fight: &Fight) -> Snapshot {
    snapshot(&fight.play.world, &fight.play.content)
}

fn heard(fight: &Fight) -> Heard {
    let once = fight.play.output.sounds.iter().filter_map(|event| match event {
        SoundEvent::Play(Sound { name, group, place, .. }) => Some((name.to_string(), *group, (*place)?)),
        _ => None,
    });
    once.collect()
}

/// Fires two bolts, of which one counts and ends as the number says. The other one always misses. Gives back the one that
/// counts, and what is heard in which step after it has left.
fn shoot(fight: &mut Fight, target: ObjectId, result: i32) -> (Flight, Vec<(u32, String)>) {
    let hero = fight.hero;
    // Some that have missed before are still on their way.
    let last = picture(fight).flights.iter().map(|flight| flight.id).max().unwrap_or(0);
    let script = combat::Scripted { clip: 217, result, damage: 1 };
    fight.play.act(|ctx| {
        combat::order_attack(ctx, hero, combat::Assault { script: Some(script), ..combat::Assault::on(target) })
    });
    let mut bolt: Option<(u32, Flight)> = None;
    let mut sounds: Vec<(u32, String)> = Vec::new();
    for step in 0..3 * SECOND {
        fight.play.step();
        let is_aimed = |flight: &Flight| result == 4 || matches!(flight.legs[0].to, FlightEnd::Body(..));
        let counts = |flight: &Flight| flight.id > last && is_aimed(flight);
        if bolt.is_none() {
            bolt = picture(fight).flights.into_iter().find(counts).map(|flight| (step, flight));
        }
        sounds.extend(heard(fight).into_iter().map(|(name, ..)| (step, name)));
    }
    let (start, bolt) = bolt.expect("a bolt");
    let later = sounds.into_iter().filter(|(step, name)| *step >= start && name != "shot" || *step == start);
    (bolt, later.map(|(step, name)| (step - start, name)).collect())
}

fn names(sounds: &[(u32, String)]) -> Vec<(u32, &str)> {
    sounds.iter().map(|(step, name)| (*step, name.as_str())).collect()
}

fn body(id: ObjectId, node: &str) -> FlightEnd {
    FlightEnd::Body(id, resref(node))
}

#[test]
fn a_bolt_flies_from_the_weapon_to_the_target_and_is_heard_at_both() {
    let (mut fight, foe) = shooters();
    let (bolt, sounds) = shoot(&mut fight, foe, 1);
    assert_eq!((bolt.model, bolt.flash), (resref("bolt"), Some(resref("flash"))));
    assert_eq!((bolt.from, bolt.start), (fight.hero, FlightStart::Weapon { is_left: false }));
    let leg = Leg { to: body(foe, "impact"), millis: 500, push: None, stops_before: 0.0 };
    assert_eq!(bolt.legs, [leg]);
    assert_eq!(names(&sounds), [(0, "shot"), (30, "hit")]);
}

#[test]
fn a_bolt_that_misses_flies_past_the_target() {
    let (mut fight, foe) = shooters();
    let (bolt, _) = shoot(&mut fight, foe, 4);
    let [Leg { to: FlightEnd::Place(goal), .. }] = bolt.legs[..] else { panic!("it goes to a place: {bolt:?}") };
    assert!(goal.x > 100.0, "nothing stops it here: {goal:?}");
    let beside = (goal.y / goal.x * 21.0).abs();
    assert!((0.1..0.4).contains(&beside), "it passes {beside} metres beside the target");
}

#[test]
fn a_lightsaber_turns_bolts_aside_or_sends_them_back() {
    let (mut fight, foe) = shooters();
    let (bolt, _) = shoot(&mut fight, foe, 8);
    let [there, Leg { to: FlightEnd::Place(goal), millis, .. }] = bolt.legs[..] else { panic!("two parts: {bolt:?}") };
    assert_eq!((there.to, there.millis), (body(foe, "impact_bolt"), 500));
    assert!(goal.x < 0.0 && millis > 500, "back over the shooter's shoulder: {goal:?}");

    let (bolt, sounds) = shoot(&mut fight, foe, 9);
    assert_eq!(
        bolt.legs.iter().map(|leg| leg.to).collect::<Vec<_>>(),
        [body(foe, "impact_bolt"), body(fight.hero, "impact")]
    );
    assert_eq!(names(&sounds)[1], (60, "hit"), "it takes as long for the way back");
}

#[test]
fn a_shield_stops_bolts_that_would_have_missed() {
    let (mut fight, foe) = shooters();
    fight
        .play
        .rows("forceshields", "visualeffectdef appearance_01 radius_01 appearance_02 radius_02\n0\n1 7 3 1.0 0 1.5");
    fight.play.rows("visualeffects", "type_fd\n7 D");
    let shield = Code::new().int(1).call(Action::EffectForceShield);
    let give = Code::new().float(0.0).object(0).with_call(shield).int(2).call(Action::ApplyEffectToObject);
    fight.play.printed(foe, give);
    // Whoever knows how to stop them with a lightsaber doesn't rely on it.
    fight.play.object(foe).creature_mut().expect("a creature").sheet.feats.clear();
    fight.attack(foe);
    let mut stopped = 0;
    for _ in 0..20 * SECOND {
        fight.play.step();
        fight.play.object(foe).hit_points = 30;
        for flight in picture(&fight).flights {
            let is_miss = matches!(flight.legs[0].to, FlightEnd::Place(_));
            assert!(!is_miss, "none goes past: {flight:?}");
            stopped += u32::from(flight.legs[0].stops_before == 1.5);
        }
    }
    assert!(stopped > 0, "no bolt was stopped");
}

#[test]
fn a_power_shows_at_the_hand_and_what_it_throws_swings_out_to_the_target() {
    let mut fight = Fight::new(Game::K1);
    let (hero, foe) = (fight.hero, fight.foe("foe", 6.0));
    let powers = testing::tables("spells").expect("the made-up table");
    let more = table("casthandvisual castsound projspwnpoint projmodel projtype\n5 glow whoosh throw bang grenade");
    fight.play.content.insert(ResId::new(resref("spells"), ResType::TWO_DA), powers.with_changes(&more));
    fight.play.script("sp_fea", nothing());
    let creature = fight.play.object(hero).creature_mut().expect("a creature");
    (creature.sheet, creature.force_points) = (sheet(3, 5), 30);
    creature.sheet.classes[0].powers = vec![PowerId(5)];
    fight.settle();
    fight.command(Command::Act { action: PlayerAction::Power(5), target: foe });
    let flown = (0..2 * SECOND).find_map(|_| {
        fight.play.step();
        picture(&fight).flights.first().cloned()
    });
    let flown = flown.expect("it flies");
    let effects = picture(&fight).effects;
    let hand = effects.iter().find(|effect| effect.look == EffectLook::Hand(resref("glow"))).expect("a picture");
    assert_eq!((hand.on, hand.lasts), (EffectTarget::Object(hero), false));
    let place = Vec3::new(0.0, 0.0, 1.5);
    assert!(heard(&fight).contains(&("whoosh".to_owned(), SoundGroup::Spell, place)));
    assert_eq!(flown.start, FlightStart::Node(resref("rhand")));
    let [Leg { to: FlightEnd::Place(to), millis, push: Some(push), .. }] = flown.legs[..] else {
        panic!("one part with a swing: {flown:?}")
    };
    assert_eq!(to, Vec3::new(6.0, 0.0, 0.0));
    // The rules say when the power arrives: at 6 metres it flies 7.4 metres a second.
    assert_eq!(millis, 813);
    assert!(push.x >= 0.0 && (2.99..6.01).contains(&push.length()), "{push:?}");
}

#[test]
fn a_picture_is_heard_when_it_begins_and_hums_as_long_as_it_lasts() {
    let mut fight = Fight::new(Game::K1);
    let hero = fight.hero;
    fight.play.rows(
        "visualeffects",
        "type_fd soundimpact soundduration soundcessastion\n1001 F bang **** ****\n2040 D up hum off",
    );
    let show = |row: i32, duration: i32| {
        let picture = Code::new().int(0).int(row).call(Action::EffectVisualEffect);
        Code::new().float(1.0).object(0).with_call(picture).int(duration).call(Action::ApplyEffectToObject)
    };
    fight.play.printed(hero, show(1001, 0));
    assert_eq!(heard(&fight), [("bang".to_owned(), SoundGroup::Spell, Vec3::new(0.0, 0.0, 1.5))]);

    fight.play.printed(hero, show(2040, 1));
    let sounds = &fight.play.output.sounds;
    let Some(SoundEvent::Start(id, hum)) = sounds.iter().find(|event| matches!(event, SoundEvent::Start(..))) else {
        panic!("nothing hums: {sounds:?}")
    };
    assert_eq!((id.owner, hum.name), (hero, resref("hum")));
    let id = *id;
    assert_eq!(heard(&fight).len(), 1, "and it is heard once as it begins");
    fight.play.world.objects.set_position(hero, Vec3::X);
    fight.play.step();
    let moved = SoundEvent::Change(id, SoundChange::Place(Vec3::new(1.0, 0.0, 1.5)));
    assert!(fight.play.output.sounds.contains(&moved));
    let ended = (2..100).find(|_| {
        fight.play.step();
        fight.play.output.sounds.contains(&SoundEvent::Stop(id))
    });
    assert_eq!(ended, Some(61), "after a second");
    assert_eq!(heard(&fight), [], "the original never finds the sound for the end");
}
