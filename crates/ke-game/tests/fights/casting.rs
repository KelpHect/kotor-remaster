//! Powers that the player chooses on the display.

use crate::common::arena::{Fight, SECOND};
use crate::common::goods::{ARMOR, property};
use crate::common::{Code, nothing, ran};
use ke_formats::Game;
use ke_formats::gff::Value;
use ke_frame::{ActionView, Command, Hindrance, ObjectId, PlayerAction, PlayingView, Words};
use ke_game::{Global, view};
use ke_rules::testing::sheet;
use ke_rules::{ClassId, FeatId, PowerId, Race};
use ke_script::Action;

/// Rows of the made-up `spells.2da`. The first two are one line of powers for oneself, the others harm.
const HEAL: PowerId = PowerId(1);
const CURE: PowerId = PowerId(2);
/// It takes a lightsaber, no armor, and five metres.
const PUSH: PowerId = PowerId(3);
const FEAR: PowerId = PowerId(5);

/// The player's character knows these powers and has 30 Force points.
fn fight(game: Game, powers: &[PowerId]) -> Fight {
    let mut fight = Fight::new(game);
    let hero = fight.hero;
    make_jedi(&mut fight, hero, powers);
    for script in ["sp_hea", "sp_cur", "sp_psh", "sp_fea"] {
        fight.play.script(script, nothing());
    }
    fight
}

fn make_jedi(fight: &mut Fight, id: ObjectId, powers: &[PowerId]) {
    let creature = fight.play.object(id).creature_mut().expect("a creature");
    (creature.sheet, creature.force_points) = (sheet(3, 5), 30);
    creature.sheet.classes[0].powers = powers.to_vec();
    // The one that armor takes.
    creature.sheet.feats = vec![FeatId(1)];
}

fn playing(fight: &Fight) -> PlayingView {
    view(&fight.play.world, &fight.play.content, &fight.play.output).playing
}

/// What the leader can do to its target with the Force.
fn hostile(fight: &Fight) -> Vec<ActionView> {
    playing(fight).target.expect("a target").actions[1].clone()
}

fn powers(offers: &[ActionView]) -> Vec<(PlayerAction, Option<Hindrance>)> {
    offers.iter().map(|offer| (offer.action, offer.hindrance)).collect()
}

fn cast(fight: &mut Fight, power: PowerId, target: ObjectId) {
    fight.command(Command::Act { action: PlayerAction::Power(power.0), target });
}

/// Whether a script runs on somebody within so many seconds, and in which step.
fn when(fight: &mut Fight, script: &str, id: ObjectId, seconds: u32) -> Option<u32> {
    fight.times(seconds * SECOND, script, id).first().copied()
}

#[test]
fn each_slot_offers_the_best_of_every_line_with_what_hinders_it() {
    let mut fight = fight(Game::K1, &[CURE, HEAL, PUSH, FEAR]);
    let (hero, foe) = (fight.hero, fight.foe("foe", 9.0));
    fight.settle();
    let own = playing(&fight).actions[0].clone();
    assert_eq!(powers(&own), [(PlayerAction::Power(CURE.0), None)]);
    assert_eq!((&own[0].name, own[0].icon.to_string()), (&Words::Number(502), "ip_cur".to_owned()));
    let offers = [(PlayerAction::Power(FEAR.0), None), (PlayerAction::Power(PUSH.0), Some(Hindrance::MissingItem))];
    assert_eq!(powers(&hostile(&fight)), offers);

    fight.play.uti("armor", ARMOR, &[]);
    let armor = fight.arm(hero, "armor", 1);
    assert!(fight.play.world.objects.get(armor).is_some_and(|armor| armor.item().is_some()));
    assert_eq!(hostile(&fight)[1].hindrance, Some(Hindrance::Armor));
    fight.play.object(hero).creature_mut().expect("a creature").force_points = 9;
    assert_eq!(playing(&fight).actions[0][0].hindrance, Some(Hindrance::NoForcePoints));
    assert_eq!(
        hostile(&fight).iter().map(|offer| offer.hindrance).collect::<Vec<_>>(),
        [Some(Hindrance::NoForcePoints), Some(Hindrance::Armor)]
    );
    let place = ke_math::Vec3::new(4.9, 0.0, 0.0);
    fight.play.world.objects.set_position(foe, place);
    fight.play.object(hero).creature_mut().expect("a creature").goods = Default::default();
    assert_eq!(hostile(&fight)[1].hindrance, Some(Hindrance::TooClose));

    fight.play.world.area.restricted = true;
    assert!(playing(&fight).actions[0].is_empty() && hostile(&fight).is_empty());
}

#[test]
fn a_chosen_power_waits_for_its_turn_in_a_fight_and_the_fight_goes_on() {
    let mut fight = fight(Game::K1, &[HEAL, FEAR]);
    let (hero, foe) = (fight.hero, fight.foe("foe", 2.2));
    let tells = Code::new().int(1).int(FEAR.0.into()).object(0).call(Action::EventSpellCastAt);
    fight.play.script("sp_fea", tells.with_call(fight.play.the(foe)).call(Action::SignalEvent).end());
    fight.settle();
    fight.attack(foe);
    cast(&mut fight, HEAL, hero);
    cast(&mut fight, FEAR, foe);
    let queue = playing(&fight).fight.expect("a fight").queue;
    assert_eq!(queue.iter().map(ToString::to_string).collect::<Vec<_>>(), ["i_attack", "ip_hea", "ip_fea"]);
    let points = |fight: &mut Fight| fight.play.object(hero).creature().expect("a creature").force_points;
    assert!(points(&mut fight) >= 30, "nothing is paid yet");
    let mut ran_at = Vec::new();
    for step in 1..=12 * SECOND {
        for run in fight.play.step() {
            for script in ["sp_fea", "sp_hea"] {
                if run == ran(script, hero) {
                    ran_at.push((script, step / SECOND));
                }
            }
        }
    }
    assert_eq!(ran_at, [("sp_hea", 3), ("sp_fea", 6)], "one in each round");
    assert!(points(&mut fight) < 30);
    assert_eq!(fight.state(hero).targets.attacked, foe, "he strikes again afterwards");
}

#[test]
fn whoever_leads_casts_his_own_powers_and_no_others() {
    let mut fight = fight(Game::K1, &[HEAL]);
    let friend = fight.play.fighter("friend", 1.0);
    fight.strengthen(friend);
    make_jedi(&mut fight, friend, &[FEAR]);
    fight.play.world.party.join(friend);
    let foe = fight.foe("foe", 6.0);
    fight.settle();
    fight.command(Command::Lead { member: friend });
    assert_eq!(playing(&fight).actions[0], []);
    let hero = fight.hero;
    cast(&mut fight, HEAL, friend);
    assert_eq!(when(&mut fight, "sp_hea", friend, 3), None, "only the other one knows it");
    cast(&mut fight, FEAR, foe);
    assert!(fight.play.object(friend).creature().expect("a creature").manner.is_ready(), "he draws his weapons");
    assert!(when(&mut fight, "sp_fea", friend, 5).is_some());
    assert_eq!(when(&mut fight, "sp_fea", hero, 1), None);
}

#[test]
fn a_calm_leader_finishes_the_power_before() {
    let mut fight = fight(Game::K1, &[HEAL]);
    let hero = fight.hero;
    fight.settle();
    cast(&mut fight, HEAL, hero);
    fight.times(10, "", hero);
    cast(&mut fight, HEAL, hero);
    let times = fight.times(8 * SECOND, "sp_hea", hero);
    assert_eq!(times.len(), 2, "both work: {times:?}");
}

#[test]
fn a_droid_has_the_powers_of_what_it_wears() {
    let mut fight = fight(Game::K1, &[]);
    let hero = fight.hero;
    let power = ("PropertiesList", Value::List(vec![property(10, FEAR.0, 3, 8)]));
    fight.play.uti("ray", 12, &[power]);
    fight.play.object(hero).creature_mut().expect("a creature").sheet.race = Race::DROID;
    let ray = fight.arm(hero, "ray", 7);
    let foe = fight.foe("foe", 6.0);
    let target = Code::new().call(Action::GetSpellTargetObject).call(Action::GetTag).call(Action::PrintString);
    fight.play.script("sp_fea", target.end());
    fight.settle();
    assert_eq!(powers(&hostile(&fight)), [(PlayerAction::Item(ray), None)]);
    fight.command(Command::Act { action: PlayerAction::Item(ray), target: foe });
    let told = (0..5 * SECOND).find_map(|_| {
        fight.play.step();
        fight.play.output.printed.first().cloned()
    });
    assert_eq!(told.as_deref(), Some("foe"));
    assert_eq!(hostile(&fight)[0].hindrance, Some(Hindrance::NoForcePoints), "once a day");
}

#[test]
fn the_second_game_has_forms_implants_and_powers_that_come_with_feats() {
    let form = PowerId(258);
    let mut fight = fight(Game::K2, &[HEAL, form]);
    let hero = fight.hero;
    let foe = fight.foe("foe", 6.0);
    fight.play.object(foe).creature_mut().expect("a creature").sheet.race = Race::DROID;
    fight.play.object(hero).creature_mut().expect("a creature").sheet.feats = vec![FeatId(203)];
    fight.settle();
    let own: Vec<_> = playing(&fight).actions[0].iter().map(|offer| offer.action).collect();
    let implants = [1, 2, 4, 3].map(PlayerAction::Implant);
    assert_eq!(own, [&implants[..], &[PlayerAction::Power(HEAL.0)]].concat());

    fight.play.script("a_swapimplant", nothing());
    for (name, value) in [("CANDEROUS_CUR_IMPLANT", 1), ("CANDEROUS_P_IMPLANT", 0)] {
        fight.play.world.globals.declare(name, Global::Number(value));
    }
    let runs = fight.play.obey(Command::Act { action: PlayerAction::Implant(3), target: hero });
    assert!(runs.contains(&ran("a_swapimplant", hero)));
    let number = |name| fight.play.world.globals.get(name).cloned();
    let numbers = ["CANDEROUS_CUR_IMPLANT", "CANDEROUS_P_IMPLANT"].map(number);
    assert_eq!(numbers, [Some(Global::Number(3)), Some(Global::Number(1))]);

    cast(&mut fight, form, hero);
    assert_eq!(fight.play.object(hero).powers.form, Some(form), "at once");

    // How it fights by itself. The way that K1 has besides isn't offered, and whoever has it goes on as the first one says.
    let ways = "label name_strref aistate\n0 A 1 9\n1 B 2 10\n2 C 3 11\n3 D 4 12\n4 E 5 13";
    fight.play.rows("aiscripts", ways);
    let actions = |offers: &[ActionView]| offers.iter().map(|offer| offer.action).collect::<Vec<_>>();
    fight.play.object(hero).creature_mut().expect("a creature").membership.style = 10;
    let on = |style| [PlayerAction::Implant(3), PlayerAction::Style(style), PlayerAction::Power(form.0)];
    let now = playing(&fight);
    assert_eq!(actions(&now.actions[4]), [9, 11, 12, 13].map(PlayerAction::Style));
    assert_eq!(now.switched_on, on(9));
    let support = |fight: &Fight| playing(fight).actions[4][3].clone();
    assert_eq!((support(&fight).icon.as_str(), support(&fight).name), ("ib_jedisupport", Words::Number(5)));
    fight.command(Command::Act { action: PlayerAction::Style(12), target: hero });
    assert_eq!(playing(&fight).switched_on, on(12));
    fight.play.object(hero).creature_mut().expect("a creature").sheet.classes[0].class = ClassId(0);
    assert_eq!((support(&fight).icon.as_str(), support(&fight).name), ("ib_grenadier", Words::Number(126_053)));
}
