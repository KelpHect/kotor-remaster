//! Using items: from the inventory, from the display and in fights, and what is used up.

use crate::common;
use crate::common::goods::{MEDPAC, property};
use crate::common::{Code, Play};
use ke_formats::Game;
use ke_formats::gff::Value;
use ke_frame::{ActionView, Command, Hindrance, ItemCommand, ObjectId, PlayerAction, Words};
use ke_game::faction::Factions;
use ke_game::object::Object;
use ke_game::{combat, item, view};
use ke_math::Vec3;
use ke_rules::Race;
use ke_rules::testing::table;
use ke_script::Action;

/// Rows of `baseitems.2da`.
const GRENADE: i32 = 11;
const SHIELD: i32 = 12;
/// Rows of `spells.2da`: two for oneself, and one that harms others.
const HEAL: u16 = 1;
const CURE: u16 = 2;
const FEAR: u16 = 5;
/// More hit points than anybody can have.
const HEALTHY: i32 = 1000;
/// Rows of `iprp_chargecost.2da`.
const ONCE: u16 = 1;
const ONCE_A_DAY: u16 = 8;

/// Somebody who walks, with a script for each power that says which item does it, on whom, and how far away from the middle
/// of the area.
fn play() -> (Play, ObjectId) {
    play_in(Game::K1)
}

fn play_in(game: Game) -> (Play, ObjectId) {
    let mut play = Play::with_rules(game);
    play.add_people();
    let power = |power: u16, cost: u16| ("PropertiesList", Value::List(vec![property(10, power, 3, cost)]));
    play.uti("medpac", MEDPAC, &[power(HEAL, ONCE)]);
    play.uti("grenade", GRENADE, &[power(FEAR, ONCE)]);
    play.uti("shield", SHIELD, &[power(HEAL, ONCE_A_DAY)]);
    play.uti("antidote", MEDPAC, &[power(CURE, ONCE)]);
    let tell = |code: Code| code.call(Action::GetTag).call(Action::PrintString);
    let item = tell(Code::new().call(Action::GetSpellCastItem));
    let target = tell(Code::new().call(Action::GetSpellTargetObject));
    let place = Code::new().call(Action::GetSpellTargetLocation).call(Action::GetPositionFromLocation);
    let distance = place.call(Action::VectorMagnitude).call(Action::FloatToInt).call(Action::PrintInteger);
    for script in ["sp_hea", "sp_cur", "sp_fea"] {
        play.script(script, item.clone().with_call(target.clone()).with_call(distance.clone()).end());
    }
    let hero = play.hero();
    (play, hero)
}

/// What a slot of the display offers.
fn offers(play: &Play, slot: usize) -> Vec<ActionView> {
    view(&play.world, &play.content, &play.output).playing.actions[slot].clone()
}

fn act(play: &mut Play, item: ObjectId, target: ObjectId) {
    play.step_with(vec![Command::Act { action: PlayerAction::Item(item), target }]);
}

fn count(play: &Play, template: &str) -> i32 {
    item::count_of(&play.world, play.world.party.player, common::resref(template))
}

/// After how many steps a power works, and what its script says.
fn until_it_works(play: &mut Play) -> (u32, Vec<String>) {
    let (steps, _) = play.until_something_runs();
    (steps, play.output.printed.clone())
}

#[test]
fn an_item_from_the_inventory_works_at_once_even_while_the_time_stands_still() {
    let (mut play, hero) = play();
    let medpac = play.give(hero, "medpac", 2);
    play.world.clock.set_paused(true);
    play.object(hero).hit_points = HEALTHY;
    play.command(ItemCommand::Use(medpac));
    assert_eq!((play.output.printed.len(), count(&play, "medpac")), (0, 2), "nobody is hurt");
    play.object(hero).hit_points = 3;
    play.command(ItemCommand::Use(medpac));
    assert_eq!(play.output.printed, ["medpac", "player", "0"]);
    assert_eq!(count(&play, "medpac"), 1);
    play.command(ItemCommand::Use(medpac));
    play.step();
    assert!(!play.world.objects.contains(medpac));
}

#[test]
fn in_a_fight_one_item_in_three_seconds_is_all() {
    let (mut play, hero) = play();
    let foe = play.fighter("foe", 2.2);
    let medpac = play.give(hero, "medpac", 5);
    play.object(hero).hit_points = 3;
    play.printed(hero, Code::new().int(0).with_call(play.the(foe)).call(Action::ActionAttack));
    let has_used = |play: &Play| view(&play.world, &play.content, &play.output).menu.has_used_item;
    play.command(ItemCommand::Use(medpac));
    play.command(ItemCommand::Use(medpac));
    assert_eq!((count(&play, "medpac"), has_used(&play)), (4, true));
    (0..180).for_each(|_| drop(play.step()));
    assert!(!has_used(&play));
    play.object(hero).hit_points = 3;
    play.command(ItemCommand::Use(medpac));
    assert_eq!(count(&play, "medpac"), 3);
}

#[test]
fn the_display_offers_medicine_and_the_leader_takes_his_time_with_it() {
    let (mut play, hero) = play();
    let medpac = play.give(hero, "medpac", 3);
    play.object(hero).hit_points = HEALTHY;
    let [offer] = &offers(&play, 1)[..] else { panic!("one kind of medicine") };
    assert_eq!(
        (offer.action, offer.count, offer.hindrance),
        (PlayerAction::Item(medpac), 3, Some(Hindrance::FullHealth))
    );
    assert!(matches!(&offer.name, Words::Own(name) if name.starts_with("medpac (")));
    play.object(hero).hit_points = 3;
    assert_eq!(offers(&play, 1)[0].hindrance, None);
    act(&mut play, medpac, hero);
    let (steps, printed) = until_it_works(&mut play);
    assert_eq!(
        (steps, printed),
        (45, vec!["medpac".into(), "player".into(), "0".into()]),
        "three quarters of a second"
    );
    assert_eq!(count(&play, "medpac"), 2);
    assert!(play.object(hero).creature().expect("a creature").combat.round.is_held(), "he is busy for as long again");
    play.finish(hero);
    assert_eq!(play.object(hero).tasks.waiting().len(), 0);
}

#[test]
fn a_talent_for_a_power_uses_an_item_that_has_it() {
    let (mut play, hero) = play();
    play.give(hero, "medpac", 2);
    play.object(hero).hit_points = 3;
    let talent = play.the(hero).int(HEAL.into()).call(Action::TalentSpell);
    play.printed(hero, talent.call(Action::ActionUseTalentOnObject));
    assert_eq!(until_it_works(&mut play).1, ["medpac", "player", "0"]);
    assert_eq!(count(&play, "medpac"), 1);
}

#[test]
fn a_grenade_flies_to_where_the_target_stands() {
    let (mut play, hero) = play();
    let target = play.chest("target", 20.0);
    let grenade = play.give(hero, "grenade", 2);
    assert_eq!(item::grenades(&play.world, &play.content)[0].action, PlayerAction::Item(grenade));
    act(&mut play, grenade, target);
    let (_, printed) = until_it_works(&mut play);
    assert_eq!(printed, ["grenade", "", "20"], "it is for the place, and not for him");
    let x = play.object(hero).position().x;
    assert!((9.0..10.0).contains(&x), "he ran until it was near enough: {x}");
    assert_eq!(count(&play, "grenade"), 1);
}

#[test]
fn a_fight_offers_grenades_and_shows_the_one_that_is_thrown() {
    let (mut play, hero) = play();
    let foe = play.fighter("foe", 2.2);
    let grenade = play.give(hero, "grenade", 2);
    let offers = |play: &Play| combat::offers(&play.world, &play.content, foe)[2].clone();
    assert_eq!(offers(&play), [], "nobody throws anything at a friend");
    play.object(foe).faction = 1;
    play.world.factions = Factions::read(&table("label hostile friendly\n0 Player 0 100\n1 Hostile 100 0"));
    let [offer] = &offers(&play)[..] else { panic!("one kind of grenade") };
    assert_eq!((offer.action, offer.count), (PlayerAction::Item(grenade), 2));
    let icon = offer.icon;
    play.printed(hero, Code::new().int(0).with_call(play.the(foe)).call(Action::ActionAttack));
    act(&mut play, grenade, foe);
    // It waits behind the attack at first, and then it is what he does.
    let place = |play: &mut Play| {
        play.step();
        let fight = view(&play.world, &play.content, &play.output).playing.fight?;
        fight.queue.iter().position(|picture| *picture == icon)
    };
    let mut places: Vec<_> = (0..400).filter_map(|_| place(&mut play)).collect();
    places.dedup();
    assert_eq!(places, [1, 0]);
}

#[test]
fn a_shield_works_when_it_is_worn_and_once_a_day() {
    let (mut play, hero) = play();
    let shield = play.give(hero, "shield", 1);
    assert_eq!(offers(&play, 2), []);
    play.put_on(hero, shield, 7);
    assert_eq!(offers(&play, 2)[0].hindrance, None);
    act(&mut play, shield, hero);
    assert_eq!(until_it_works(&mut play).0, 36, "0.6 seconds");
    play.finish(hero);
    assert_eq!(offers(&play, 2), []);
    let property = play.world.objects.get(shield).and_then(Object::item).expect("he keeps it").properties[0];
    assert_eq!((property.ready, property.left_today), (false, Some(0)));
    act(&mut play, shield, hero);
    assert!(play.object(hero).tasks.is_empty(), "nothing comes of it");
}

#[test]
fn the_leader_of_k2_has_medicine_for_everybody() {
    for (game, hindrance) in [(Game::K1, Some(Hindrance::FullHealth)), (Game::K2, None)] {
        let (mut play, hero) = play_in(game);
        let medpac = play.give(hero, "medpac", 1);
        play.object(hero).hit_points = HEALTHY;
        assert_eq!(offers(&play, 1)[0].hindrance, hindrance, "{game:?}");
        if game == Game::K1 {
            continue;
        }
        // Medicine is for people, so a droid that is alone has no use for it. For a friend it has.
        play.object(hero).creature_mut().expect("a creature").sheet.race = Race::DROID;
        assert_eq!(offers(&play, 1), []);
        let friend = play.fighter("friend", 1.0);
        for action in [Action::AddAvailableNPCByObject, Action::AddPartyMember] {
            play.printed(friend, Code::new().object(0).int(6).call(action));
        }
        assert_eq!(offers(&play, 1)[0].action, PlayerAction::Item(medpac));
        act(&mut play, medpac, friend);
        assert_eq!(until_it_works(&mut play).1[..2], ["medpac", "friend"]);
        assert_eq!(offers(&play, 1), []);
    }
}

#[test]
fn a_script_can_ask_the_user_of_an_item_whom_it_is_for() {
    let (mut play, hero) = play_in(Game::K2);
    let friend = play.fighter("friend", 1.0);
    let medpac = play.give(hero, "medpac", 2);
    let whom = Code::new().object(0).call(Action::GetSpellTarget).call(Action::GetTag).call(Action::PrintString);
    play.script("sp_hea", whom.end());
    play.object(hero).hit_points = 3;
    play.command(ItemCommand::Use(medpac));
    assert_eq!(play.output.printed, ["player"]);
    play.act(|ctx| assert!(item::order_use(ctx, hero, medpac, 0, friend, Vec3::ZERO)));
    assert_eq!(until_it_works(&mut play).1, ["friend"]);
}

#[test]
fn medicine_for_a_friend_reaches_him_only_in_k2() {
    for (game, whom, place) in [(Game::K1, "", "3"), (Game::K2, "player", "0")] {
        let (mut play, hero) = play_in(game);
        let medic = play.fighter("medic", 1.0);
        let antidote = play.give(medic, "antidote", 1);
        play.act(|ctx| {
            assert!(item::order_use(ctx, medic, antidote, 0, hero, Vec3::new(3.0, 0.0, 0.0)));
            assert!(!item::order_use(ctx, medic, antidote, 1, hero, Vec3::ZERO), "it has one property");
        });
        let (_, printed) = until_it_works(&mut play);
        assert_eq!(printed, ["antidote", whom, place], "{game:?}");
    }
}
