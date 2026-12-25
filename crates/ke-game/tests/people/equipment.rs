//! What creatures wear, by themselves, by a script and by order of the player.

use crate::common::goods::{ARMOR, BLADE, GLOVES, PISTOL, ROBE, STAFF, SWORD, held, property};
use crate::common::{Code, Play};
use ke_formats::gff::Value;
use ke_formats::{Game, ResType};
use ke_frame::{ChoiceView, Command, Fit, ItemCommand, ObjectId, PlayerAction};
use ke_game::ai::Senses;
use ke_game::faction::Factions;
use ke_game::object::{Hook, Object, by_rules};
use ke_game::{item, view};
use ke_rules::testing::table;
use ke_rules::{Ability, Slot};
use ke_script::Action;

const HEAD: i32 = 0;
const BODY: i32 = 1;
const HANDS: i32 = 3;
const RIGHT: i32 = 4;
const LEFT: i32 = 5;

/// Lets somebody do what an action says that takes nothing but a target, and waits a step.
fn choose(play: &mut Play, who: ObjectId, code: Code) {
    play.printed(who, code);
    play.step();
}

fn hands(play: &mut Play, who: ObjectId) -> [String; 2] {
    [play.worn(who, RIGHT), play.worn(who, LEFT)]
}

fn carried(play: &mut Play, who: ObjectId) -> Vec<String> {
    play.inventory(who).into_iter().map(|(tag, _)| tag).collect()
}

fn swords(play: &mut Play) {
    for (template, base) in [("sword", SWORD), ("knife", SWORD), ("staff", STAFF), ("pistol", PISTOL), ("blade", BLADE)]
    {
        play.uti(template, base, &[]);
    }
}

#[test]
fn one_of_a_stack_is_put_on_and_the_rest_stays() {
    let mut play = Play::with_rules(Game::K1);
    swords(&mut play);
    let soldier = play.fighter("soldier", 0.0);
    let blades = play.give(soldier, "blade", 3);
    play.put_on(soldier, blades, RIGHT);
    assert_eq!(play.worn(soldier, RIGHT), "blade");
    assert_eq!(play.inventory(soldier), [("blade".to_owned(), 2)]);
    play.put_on(soldier, blades, RIGHT);
    assert_eq!(play.inventory(soldier), [("blade".to_owned(), 2)], "another one of the stack would change nothing");
}

#[test]
fn a_weapon_finds_its_hand() {
    let mut play = Play::with_rules(Game::K1);
    swords(&mut play);
    let soldier = play.fighter("soldier", 0.0);
    let [sword, knife, staff, pistol] =
        ["sword", "knife", "staff", "pistol"].map(|template| play.give(soldier, template, 1));
    play.put_on(soldier, knife, LEFT);
    assert_eq!(hands(&mut play, soldier), ["knife", ""], "the right hand comes first");
    play.put_on(soldier, sword, LEFT);
    assert_eq!(hands(&mut play, soldier), ["knife", "sword"]);
    play.put_on(soldier, staff, RIGHT);
    assert_eq!(hands(&mut play, soldier), ["staff", ""]);
    assert_eq!(carried(&mut play, soldier), ["sword", "knife", "pistol"]);
    play.put_on(soldier, pistol, RIGHT);
    assert_eq!(hands(&mut play, soldier), ["pistol", ""]);

    play.put_on(soldier, knife, RIGHT);
    play.put_on(soldier, sword, LEFT);
    let take_off = play.the(knife).call(Action::ActionUnequipItem);
    choose(&mut play, soldier, Code::new().int(0).with_call(take_off));
    assert_eq!(hands(&mut play, soldier), ["sword", ""], "the other weapon moves over");
}

#[test]
fn some_things_cannot_be_worn() {
    let mut play = Play::with_rules(Game::K1);
    swords(&mut play);
    play.uti("armor", ARMOR, &[]);
    let (soldier, peasant) = (play.fighter("soldier", 0.0), play.creature("peasant", 1.0));
    let sword = play.give(peasant, "sword", 1);
    play.put_on(peasant, sword, RIGHT);
    assert_eq!(play.worn(peasant, RIGHT), "", "he never learned to use it");

    let [sword, armor] = ["sword", "armor"].map(|template| play.give(soldier, template, 1));
    play.put_on(soldier, sword, HEAD);
    play.put_on(soldier, armor, RIGHT);
    let it = play.the(armor);
    let forbid = |flag: i32| Code::new().int(flag).with_call(it.clone()).call(Action::SetItemNonEquippable);
    choose(&mut play, soldier, forbid(1));
    play.put_on(soldier, armor, BODY);
    let worn = [HEAD, BODY, RIGHT].map(|slot| play.worn(soldier, slot));
    assert_eq!(worn, ["", "", ""]);
    choose(&mut play, soldier, forbid(0));
    play.object(soldier).commandable = false;
    play.put_on(soldier, armor, BODY);
    assert_eq!(play.worn(soldier, BODY), "", "nobody can tell him anything");
    play.object(soldier).commandable = true;
    play.put_on(soldier, armor, BODY);
    assert_eq!(play.worn(soldier, BODY), "armor");
}

#[test]
fn the_last_order_for_a_place_counts() {
    let mut play = Play::with_rules(Game::K1);
    swords(&mut play);
    let soldier = play.fighter("soldier", 0.0);
    let [sword, knife] = ["sword", "knife"].map(|template| play.give(soldier, template, 1));
    let equip = |item: Code| Code::new().int(0).int(RIGHT).with_call(item).call(Action::ActionEquipItem);
    let both = equip(play.the(sword)).with_call(equip(play.the(knife)));
    play.printed(soldier, both);
    assert_eq!(hands(&mut play, soldier), ["knife", ""]);
    assert_eq!(carried(&mut play, soldier), ["sword"]);
    play.put_on(soldier, sword, LEFT);
    assert_eq!(hands(&mut play, soldier), ["knife", "sword"]);
}

#[test]
fn the_module_hears_what_somebody_puts_on() {
    let mut play = Play::with_rules(Game::K2);
    swords(&mut play);
    let tell = Code::new().call(Action::GetLastItemEquipped).call(Action::GetTag).call(Action::PrintString);
    play.script("equipped", tell.end());
    let (module, soldier) = (play.world.module.object, play.fighter("soldier", 0.0));
    play.hook(module, Hook::EquipItem, "equipped");
    let [sword, knife] = ["sword", "knife"].map(|template| play.give(soldier, template, 1));
    play.put_on(soldier, sword, RIGHT);
    assert_eq!(play.output.printed, ["sword"]);
    play.put_on(soldier, knife, 18);
    assert_eq!(play.output.printed.len(), 0, "the second pair of weapons only waits");
    assert_eq!(play.worn(soldier, 18), "knife");
}

#[test]
fn what_is_worn_works() {
    let mut play = Play::with_rules(Game::K1);
    let strength = Value::List(vec![property(0, 0, 1, 4)]);
    play.uti("gloves", GLOVES, &[("PropertiesList", strength)]);
    let training = Value::List(vec![property(9, 1, 0, 0)]);
    play.uti("trainer", GLOVES, &[("PropertiesList", training)]);
    play.uti("sword", SWORD, &[]);
    let peasant = play.creature("peasant", 0.0);
    let score = |play: &Play| by_rules(&play.world, &play.content, peasant, |it| it.score(Ability::Strength));
    let [gloves, trainer, sword] = ["gloves", "trainer", "sword"].map(|template| play.give(peasant, template, 1));
    let before = score(&play).expect("the rules");
    play.put_on(peasant, gloves, HANDS);
    assert_eq!(score(&play), Some(before + 4));
    play.put_on(peasant, trainer, HANDS);
    assert_eq!(score(&play), Some(before));
    play.put_on(peasant, sword, RIGHT);
    assert_eq!(play.worn(peasant, RIGHT), "sword", "the gloves know how to use it");
}

#[test]
fn some_clothes_let_their_wearer_look_like_another() {
    let mut play = Play::with_rules(Game::K1);
    play.add_people();
    play.uti("robe", ROBE, &[("PropertiesList", Value::List(vec![property(59, 2, 0, 0)]))]);
    let soldier = play.fighter("soldier", 0.0);
    let robe = play.give(soldier, "robe", 1);
    let looks = |play: &Play| {
        let soldier = play.world.objects.get(soldier).and_then(Object::creature).expect("he is there");
        (soldier.appearance, soldier.own_appearance)
    };
    play.put_on(soldier, robe, BODY);
    assert_eq!(looks(&play), (2, Some(0)));
    let undress = Code::new().int(0).with_call(play.the(robe)).call(Action::ActionUnequipItem);
    choose(&mut play, soldier, undress);
    assert_eq!(looks(&play), (0, None));
}

#[test]
fn hit_points_move_along_with_what_is_worn() {
    let mut play = Play::with_rules(Game::K1);
    // Four more points of constitution are two more hit points for each level.
    play.uti("belt", GLOVES, &[("PropertiesList", Value::List(vec![property(0, 2, 1, 4)]))]);
    let soldier = play.fighter("soldier", 0.0);
    let belt = play.give(soldier, "belt", 1);
    let points = |play: &mut Play| (play.object(soldier).hit_points, play.object(soldier).max_hit_points);
    let before = points(&mut play);
    play.put_on(soldier, belt, HANDS);
    let (now, most) = points(&mut play);
    assert_eq!(now, before.0 + 6);
    let undress = Code::new().int(0).with_call(play.the(belt)).call(Action::ActionUnequipItem);
    choose(&mut play, soldier, undress);
    assert_eq!(points(&mut play), (before.0, most - 6));
}

#[test]
fn some_things_give_hit_points_back_every_six_seconds() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("belt", GLOVES, &[("PropertiesList", Value::List(vec![property(35, 0, 2, 3)]))]);
    let soldier = play.fighter("soldier", 0.0);
    let belt = play.give(soldier, "belt", 1);
    play.object(soldier).hit_points = 4;
    play.put_on(soldier, belt, HANDS);
    let mut steps_until = |points: i32| {
        (1..1000).find(|_| {
            play.step();
            play.object(soldier).hit_points == points
        })
    };
    let (first, second, more) = (steps_until(7), steps_until(10), steps_until(13));
    assert_eq!((first.map(|steps| steps / 10), second, more), (Some(36), Some(361), None), "ten are all he can have");
}

#[test]
fn nobody_changes_his_armor_in_a_fight() {
    let mut play = Play::with_rules(Game::K1);
    swords(&mut play);
    play.uti("armor", ARMOR, &[]);
    let (hero, soldier) = (play.hero(), play.fighter("soldier", 2.2));
    let [armor, sword] = ["armor", "sword"].map(|template| play.give(hero, template, 1));
    play.add_people();
    play.object(soldier).faction = 1;
    play.world.factions = Factions::read(&table("label hostile friendly\n0 Player 0 100\n1 Hostile 100 0"));
    play.object(soldier).creature_mut().expect("a creature").routine.senses = Senses::new(20.0, 20.0);
    // He has to notice the player's character first.
    (0..300).for_each(|_| drop(play.step()));
    let attack = Code::new().int(0).with_call(play.the(hero)).call(Action::ActionAttack);
    play.printed(soldier, attack);
    (0..100).for_each(|_| drop(play.step()));
    play.put_on(hero, armor, BODY);
    play.command(ItemCommand::PutOn { creature: hero, item: sword, slot: Some(4) });
    assert_eq!([RIGHT, BODY].map(|slot| play.worn(hero, slot)), ["sword", ""]);
    let view = view(&play.world, &play.content, &play.output);
    let place = view.menu.people[0].places.iter().find(|place| place.slot == 1).expect("the body");
    assert_eq!(place.refusal, Some(1506));

    // Whoever is attacked takes another weapon in one of his rounds, and that keeps him busy.
    let back = Code::new().int(0).with_call(play.the(soldier)).call(Action::ActionAttack);
    play.printed(hero, back);
    (0..60).for_each(|_| drop(play.step()));
    let knife = play.give(soldier, "knife", 1);
    let order = Code::new().int(0).int(RIGHT).with_call(play.the(knife)).call(Action::ActionEquipItem);
    play.printed(soldier, order);
    let mut state = || {
        play.step();
        let creature = play.world.objects.get(soldier).and_then(Object::creature).expect("he is there");
        (creature.goods.worn.get(Slot::RightWeapon) == Some(knife), creature.combat.round.is_held())
    };
    let waits = (0..400).take_while(|_| !state().0).count();
    assert!((10..200).contains(&waits), "{waits} steps until the round is over");
    let busy = (0..400).take_while(|_| state().1).count();
    assert!((175..185).contains(&busy), "a second and a half for the knife, and the same for a blow with it: {busy}");
}

#[test]
fn a_creature_picks_the_weapon_that_does_the_most_damage() {
    let mut play = Play::with_rules(Game::K1);
    swords(&mut play);
    let sharp = Value::List(vec![property(11, 0, 4, 5)]);
    play.uti("razor", SWORD, &[("PropertiesList", sharp)]);
    let (soldier, enemy) = (play.fighter("soldier", 0.0), play.fighter("enemy", 5.0));
    let pistol = play.give(soldier, "pistol", 1);
    for template in ["knife", "razor", "sword"] {
        play.give(soldier, template, 1);
    }
    play.put_on(soldier, pistol, RIGHT);
    let melee = Code::new().int(0).with_call(play.the(enemy)).call(Action::ActionEquipMostDamagingMelee);
    choose(&mut play, soldier, melee.clone());
    assert_eq!(hands(&mut play, soldier), ["razor", ""]);
    let ranged = play.the(enemy).call(Action::ActionEquipMostDamagingRanged);
    choose(&mut play, soldier, ranged.clone());
    assert_eq!(hands(&mut play, soldier), ["pistol", ""]);

    let coward = play.fighter("coward", 1.0);
    let pistol = play.give(coward, "pistol", 1);
    play.put_on(coward, pistol, RIGHT);
    choose(&mut play, coward, melee);
    assert_eq!(hands(&mut play, coward), ["", ""], "the gun goes away even when there is nothing else");
    choose(&mut play, coward, ranged);
    assert_eq!(hands(&mut play, coward), ["pistol", ""]);
}

#[test]
fn the_best_armor_has_the_highest_numbers() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("armor", ARMOR, &[]);
    play.uti("shirt", ROBE, &[]);
    let magic = Value::List(vec![property(1, 0, 2, 6)]);
    play.uti("robe", ROBE, &[("PropertiesList", magic)]);
    let soldier = play.fighter("soldier", 0.0);
    let armor = Code::new().call(Action::ActionEquipMostEffectiveArmor);
    play.give(soldier, "shirt", 1);
    choose(&mut play, soldier, armor.clone());
    assert_eq!(play.worn(soldier, BODY), "", "a shirt is worth nothing");
    play.give(soldier, "armor", 1);
    choose(&mut play, soldier, armor.clone());
    assert_eq!(play.worn(soldier, BODY), "armor");
    play.give(soldier, "robe", 1);
    choose(&mut play, soldier, armor);
    assert_eq!(play.worn(soldier, BODY), "robe", "0 and 6 are more than 5");
}

#[test]
fn a_weapon_is_effective_when_it_can_hurt() {
    let mut play = Play::with_rules(Game::K1);
    let (soldier, enemy) = (play.fighter("soldier", 0.0), play.fighter("enemy", 5.0));
    let ask = Code::new().int(0).with_call(play.the(enemy)).call(Action::GetIsWeaponEffective);
    let ask = ask.call(Action::PrintInteger);
    assert_eq!(play.printed(soldier, ask.clone()), ["1"], "a fist will do");
    play.object(enemy).plot = true;
    assert_eq!(play.printed(soldier, ask), ["0"]);
}

#[test]
fn the_second_game_has_two_pairs_of_weapons() {
    let mut play = Play::with_rules(Game::K2);
    swords(&mut play);
    let soldier = play.fighter("soldier", 0.0);
    let [sword, knife, pistol] = ["sword", "knife", "pistol"].map(|template| play.give(soldier, template, 1));
    play.put_on(soldier, sword, RIGHT);
    play.put_on(soldier, knife, LEFT);
    play.put_on(soldier, pistol, 19);
    let all = |play: &mut Play| [RIGHT, LEFT, 18, 19].map(|slot| play.worn(soldier, slot));
    assert_eq!(all(&mut play), ["sword", "knife", "pistol", ""]);
    let switch = Code::new().call(Action::ActionSwitchWeapons);
    choose(&mut play, soldier, switch.clone());
    assert_eq!(all(&mut play), ["pistol", "", "sword", "knife"]);
    choose(&mut play, soldier, switch);
    assert_eq!(all(&mut play), ["sword", "knife", "pistol", ""]);

    // The player has a button for it on the page for the equipment.
    let hero = play.hero();
    let [sword, pistol] = ["sword", "pistol"].map(|template| play.give(hero, template, 1));
    play.put_on(hero, sword, RIGHT);
    play.put_on(hero, pistol, 18);
    play.command(ItemCommand::SwitchWeapons(hero));
    assert_eq!([RIGHT, 18].map(|slot| play.worn(hero, slot)), ["pistol", "sword"]);

    // So has he on the display. In a fight that waits until he has done what he does.
    let press = |play: &mut Play| {
        play.step_with(vec![Command::Act { action: PlayerAction::SwitchWeapons, target: hero }]);
        [RIGHT, 18].map(|slot| play.worn(hero, slot))
    };
    assert_eq!(press(&mut play), ["sword", "pistol"]);
    let foe = play.fighter("foe", 1.5);
    let attack = Code::new().int(0).with_call(play.the(foe)).call(Action::ActionAttack);
    play.printed(hero, attack);
    play.step();
    assert_eq!(press(&mut play), ["sword", "pistol"], "after the first blow");
    let switched = (0..600).any(|_| {
        play.step();
        play.worn(hero, RIGHT) == "pistol"
    });
    assert!(switched);

    // The page shows the second pair, too, and what goes with it.
    let pistol = play.give(hero, "pistol", 1);
    let view = view(&play.world, &play.content, &play.output);
    let place =
        |slot: i32| view.menu.people[0].places.iter().find(|place| i32::from(place.slot) == slot).expect("both");
    assert_eq!(place(18).worn.as_ref().map(|item| item.object), Some(sword));
    assert_eq!(place(19).choices, [ChoiceView { item: pistol, fit: Fit::Unpaired }]);
    assert_eq!(place(LEFT).choices, [ChoiceView { item: pistol, fit: Fit::Fits }]);
}

#[test]
fn a_creature_wears_what_its_template_says_and_carries_what_it_cannot_wear() {
    let mut play = Play::with_rules(Game::K1);
    swords(&mut play);
    play.uti("armor", ARMOR, &[("Dropable", Value::U8(1))]);
    let worn = [("sword", 16, true), ("knife", 32, false), ("armor", 2, false)];
    play.utc("guard", &worn, &[("blade", true), ("pistol", false)], &[]);
    play.utc("clerk", &worn, &[], &[("FeatList", held("", &[]))]);
    let [guard, clerk] = play.open(&[("guard", ResType::UTC), ("clerk", ResType::UTC)])[..] else { panic!("two") };
    play.step();
    assert_eq!([RIGHT, LEFT, BODY].map(|slot| play.worn(guard, slot)), ["sword", "knife", "armor"]);
    assert_eq!(carried(&mut play, guard), ["pistol", "blade"]);
    let is_left = |play: &Play, tag: &[u8]| {
        play.world
            .objects
            .by_tag(tag)
            .iter()
            .map(|id| play.world.objects.get(*id).expect("there").item().expect("an item").droppable)
            .collect::<Vec<_>>()
    };
    assert_eq!(is_left(&play, b"sword"), [true, true]);
    assert_eq!(is_left(&play, b"armor"), [false, false], "the creature says so, and not the item");
    assert_eq!([RIGHT, LEFT, BODY].map(|slot| play.worn(clerk, slot)), ["", "", ""]);
    assert_eq!(carried(&mut play, clerk), ["armor", "knife", "sword"]);
    let needs_clothes = |id| play.world.objects.get(id).expect("there").creature().expect("one").goods.needs_clothes;
    assert_eq!([guard, clerk].map(needs_clothes), [false, true]);
}

#[test]
fn of_two_things_for_one_place_the_first_is_lost() {
    let mut play = Play::with_rules(Game::K1);
    swords(&mut play);
    play.utc("guard", &[("sword", 16, false), ("knife", 16, false)], &[], &[]);
    let guard = play.open(&[("guard", ResType::UTC)])[0];
    play.step();
    assert_eq!((hands(&mut play, guard), carried(&mut play, guard)), (["knife".to_owned(), String::new()], Vec::new()));
    assert!(play.world.objects.by_tag(b"sword").is_empty());
}

#[test]
fn who_cannot_wear_his_armor_joins_the_party_in_plain_clothes() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("armor", ARMOR, &[]);
    play.uti("g_a_clothes01", ROBE, &[]);
    play.utc("clerk", &[("armor", 2, false)], &[], &[("FeatList", held("", &[]))]);
    let clerk = play.open(&[("clerk", ResType::UTC)])[0];
    play.hero();
    for _ in 0..2 {
        play.world.party.join(clerk);
        item::join_party(&mut play.world, &play.content, clerk);
        assert_eq!(
            (play.worn(clerk, BODY).as_str(), carried(&mut play, clerk)),
            ("g_a_clothes01", vec!["armor".into()])
        );
    }
}

#[test]
fn in_the_second_game_armor_can_bring_another_body() {
    let bodies = [Game::K1, Game::K2].map(|game| {
        let mut play = Play::with_rules(game);
        play.add_people();
        play.uti("armor", ARMOR, &[]);
        let soldier = play.fighter("soldier", 0.0);
        let armor = play.give(soldier, "armor", 1);
        let body = |play: &Play| {
            let soldier = play.world.objects.get(soldier).expect("he is there");
            soldier.creature().expect("a creature").appearance
        };
        play.object(soldier).creature_mut().expect("a creature").appearance = 1;
        play.put_on(soldier, armor, BODY);
        let dressed = body(&play);
        let undress = Code::new().int(0).with_call(play.the(armor)).call(Action::ActionUnequipItem);
        choose(&mut play, soldier, undress);
        [dressed, body(&play)]
    });
    assert_eq!(bodies, [[1, 1], [2, 1]]);
}

#[test]
fn the_player_dresses_his_party_on_a_screen() {
    let mut play = Play::with_rules(Game::K1);
    swords(&mut play);
    play.uti("armor", ARMOR, &[]);
    let (hero, friend, stranger) = (play.hero(), play.fighter("friend", 1.0), play.fighter("stranger", 2.0));
    play.world.party.join(friend);
    let [armor, sword] = ["armor", "sword"].map(|template| play.give(hero, template, 1));
    play.command(ItemCommand::PutOn { creature: friend, item: armor, slot: None });
    play.command(ItemCommand::PutOn { creature: friend, item: sword, slot: Some(4) });
    assert_eq!([RIGHT, BODY].map(|slot| play.worn(friend, slot)), ["sword", "armor"]);
    assert_eq!(play.inventory(hero), []);
    play.command(ItemCommand::TakeOff { creature: friend, item: armor });
    assert_eq!(carried(&mut play, hero), ["armor"], "it is there for everybody");
    play.command(ItemCommand::PutOn { creature: hero, item: armor, slot: Some(1) });
    assert_eq!(play.worn(hero, BODY), "armor");
    let own = play.give(stranger, "armor", 1);
    play.command(ItemCommand::PutOn { creature: stranger, item: own, slot: Some(1) });
    assert_eq!(play.worn(stranger, BODY), "", "he isn't one of them");
}
