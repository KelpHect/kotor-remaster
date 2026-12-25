//! Items: who has them, what scripts see of them, and money.

use crate::common;
use crate::common::goods::{BLADE, CARD, CHEMICALS, COMPONENTS, CREDITS, DECK, MEDPAC, SWORD};
use crate::common::{Code, Play, ran};
use ke_formats::Game;
use ke_formats::gff::Value;
use ke_frame::ObjectId;
use ke_game::item::{self, Purse};
use ke_game::object::Hook;
use ke_script::Action;

/// Prints the tags of the objects that these actions give.
fn tags(actions: &[Action]) -> Code {
    actions.iter().fold(Code::new(), |code, action| code.call(*action).call(Action::GetTag).call(Action::PrintString))
}

fn list(items: &[(&str, i32)]) -> Vec<(String, i32)> {
    items.iter().map(|(tag, count)| ((*tag).to_owned(), *count)).collect()
}

fn credits(play: &Play, who: ObjectId) -> i32 {
    item::purse(&play.world, who).expect("a creature").credits
}

#[test]
fn equal_things_fill_a_stack_before_they_begin_another() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("medpac", MEDPAC, &[]);
    let soldier = play.creature("soldier", 0.0);
    let first = play.give(soldier, "medpac", 60);
    assert_eq!(play.give(soldier, "medpac", 30), first, "it joined the stack");
    let second = play.give(soldier, "medpac", 30);
    assert_ne!(second, first);
    assert_eq!(play.inventory(soldier), list(&[("medpac", 21), ("medpac", 99)]));
    assert_eq!(play.give(soldier, "medpac", 0), ObjectId::INVALID);
    let other = play.creature("other", 1.0);
    play.give(other, "medpac", 5000);
    assert_eq!(play.inventory(other), list(&[("medpac", 99)]), "never more than one stack");
}

#[test]
fn a_different_mark_keeps_things_apart() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("medpac", MEDPAC, &[]);
    play.uti("stolen", MEDPAC, &[("Tag", common::goods::text("medpac")), ("Stolen", Value::U8(1))]);
    let soldier = play.creature("soldier", 0.0);
    play.give(soldier, "medpac", 1);
    play.give(soldier, "stolen", 1);
    assert_eq!(play.inventory(soldier).len(), 2);
}

#[test]
fn scripts_find_the_newest_first_but_the_things_of_the_party_by_kind_and_name() {
    let mut play = Play::with_rules(Game::K1);
    for (template, base) in [("zeal", SWORD), ("aim", SWORD), ("medpac", MEDPAC), ("blade", BLADE)] {
        play.uti(template, base, &[]);
    }
    let (hero, soldier) = (play.hero(), play.creature("soldier", 1.0));
    for template in ["medpac", "zeal", "blade", "aim"] {
        play.give(soldier, template, 1);
        play.give(hero, template, 1);
    }
    assert_eq!(play.inventory(soldier), list(&[("aim", 1), ("blade", 1), ("zeal", 1), ("medpac", 1)]));
    assert_eq!(play.inventory(hero), list(&[("aim", 1), ("zeal", 1), ("medpac", 1), ("blade", 1)]));
}

#[test]
fn a_shop_shows_scripts_nothing_of_what_it_has() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("medpac", MEDPAC, &[]);
    let shop = play.shop("shop");
    let item = play.give(shop, "medpac", 3);
    assert_eq!(play.inventory(shop), []);
    let ask = Code::new().string("medpac").with_call(play.the(shop)).call(Action::GetItemPossessedBy);
    assert_eq!(play.answer(shop, ask), ObjectId::INVALID);
    assert_eq!(play.answer(shop, play.the(item).call(Action::GetItemPossessor)), shop);
}

#[test]
fn an_item_is_found_by_its_tag_in_the_inventory_before_the_body() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("sword", SWORD, &[]);
    let soldier = play.fighter("soldier", 0.0);
    let worn = play.give(soldier, "sword", 1);
    play.put_on(soldier, worn, 4);
    let find = |tag: &str| Code::new().string(tag).object(0).call(Action::GetItemPossessedBy);
    assert_eq!(play.answer(soldier, find("SWORD")), worn);
    let carried = play.give(soldier, "sword", 1);
    assert_eq!(play.answer(soldier, find("sword")), carried);
    assert_eq!(play.answer(soldier, find("shield")), ObjectId::INVALID);
}

#[test]
fn the_module_hears_of_items_that_change_hands() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("sword", SWORD, &[]);
    play.script("got", tags(&[Action::GetModuleItemAcquired, Action::GetModuleItemAcquiredFrom]).end());
    play.script("lost", tags(&[Action::GetModuleItemLost, Action::GetModuleItemLostBy]).end());
    let module = play.world.module.object;
    play.hook(module, Hook::AcquireItem, "got");
    play.hook(module, Hook::LoseItem, "lost");
    let (giver, taker) = (play.creature("giver", 0.0), play.creature("taker", 1.0));

    let sword = play.give(giver, "sword", 1);
    assert_eq!(play.output.printed[1..], ["sword", "giver"], "the action gives who has it now");
    play.script("give", play.the(taker).with_call(play.the(sword)).call(Action::GiveItem).end());
    let runs = play.run("give", giver);
    assert_eq!(runs, [ran("give", giver), ran("lost", module), ran("got", module)]);
    assert_eq!(play.output.printed, ["sword", "sword", "sword", "taker"], "the loser is never named");
}

#[test]
fn a_container_hears_of_most_changes_of_what_is_in_it() {
    let mut play = Play::with_rules(Game::K1);
    play.add_people();
    play.uti("medpac", MEDPAC, &[]);
    let ask = Code::new().call(Action::GetInventoryDisturbType).call(Action::PrintInteger);
    let ask = ask.with_call(tags(&[Action::GetInventoryDisturbItem]));
    play.script("disturbed", ask.end());
    let (chest, thief) = (play.chest("chest", 0.0), play.creature("thief", 1.0));
    let box_ = play.chest("box", 2.0);
    play.hook(chest, Hook::Disturbed, "disturbed");
    let medpac = play.give(chest, "medpac", 2);
    assert_eq!(play.output.printed.len(), 1, "nobody put it there, so only the number of the item is printed");

    let mut act = |place: ObjectId, action: Action| {
        let code = play.the(place).with_call(play.the(medpac)).call(action);
        let mut printed = play.printed(thief, code);
        printed.append(&mut play.finish(thief));
        printed
    };
    assert_eq!(act(chest, Action::ActionTakeItem).len(), 0, "the original forgets to tell it");
    assert_eq!(act(chest, Action::ActionGiveItem), ["0", "medpac"]);
    assert_eq!(act(box_, Action::GiveItem), ["1", "medpac"]);
    play.object(chest).placeable_mut().expect("a placeable").contents.vanishes = true;
    let back = play.the(chest).with_call(play.the(medpac)).call(Action::GiveItem);
    play.printed(thief, back);
    assert_eq!(play.output.printed.len(), 0, "a bag that disappears hears nothing");
    assert_eq!(play.inventory(chest), list(&[("medpac", 2)]));
}

#[test]
fn nobody_gives_what_he_does_not_have() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("sword", SWORD, &[]);
    let (owner, other) = (play.creature("owner", 0.0), play.creature("other", 1.0));
    let sword = play.give(owner, "sword", 1);
    play.printed(other, play.the(other).with_call(play.the(sword)).call(Action::ActionGiveItem));
    play.step();
    assert_eq!(play.answer(owner, play.the(sword).call(Action::GetItemPossessor)), owner);
}

#[test]
fn the_party_has_one_inventory_and_one_purse() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("medpac", MEDPAC, &[]);
    play.uti("credits", CREDITS, &[]);
    let (hero, friend) = (play.hero(), play.fighter("friend", 1.0));
    play.give(hero, "medpac", 2);
    play.give(friend, "medpac", 3);
    play.give(friend, "credits", 40);
    play.give(hero, "credits", 2);
    play.world.party.join(friend);
    item::join_party(&mut play.world, &play.content, friend);
    assert_eq!(play.inventory(friend), list(&[("medpac", 5)]), "they form one stack");
    assert_eq!(play.inventory(hero), play.inventory(friend));
    assert_eq!((credits(&play, hero), credits(&play, friend)), (42, 42));
    assert!(
        play.world.objects.get(friend).expect("he is there").creature().expect("a creature").goods.carried.is_empty()
    );
}

#[test]
fn money_joins_the_purse_and_has_a_top() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("g_i_credits001", CREDITS, &[]);
    let (rich, poor, chest) = (play.creature("rich", 0.0), play.creature("poor", 1.0), play.chest("chest", 2.0));
    assert_eq!(play.give(rich, "g_i_credits001", 500), ObjectId::INVALID, "nothing is left of the item");
    assert_eq!((credits(&play, rich), play.inventory(rich).len()), (500, 0));

    let him = play.the(rich);
    let take = |amount: i32, vanishes: i32| {
        Code::new().int(vanishes).with_call(him.clone()).int(amount).call(Action::TakeGoldFromCreature)
    };
    play.printed(poor, take(120, 0));
    play.printed(chest, take(30, 0));
    play.printed(poor, take(50, 1));
    assert_eq!((credits(&play, rich), credits(&play, poor)), (300, 120));
    let ask = play.the(chest).call(Action::GetGold).call(Action::PrintInteger);
    assert_eq!(play.printed(poor, ask), ["30"], "in a container it is an item");
    play.printed(poor, take(5000, 0));
    assert_eq!((credits(&play, rich), credits(&play, poor)), (0, 420), "nobody has less than nothing");

    let give = |amount: i32| Code::new().int(amount).with_call(him.clone()).call(Action::GiveGoldToCreature);
    play.printed(rich, give(999_999_990));
    play.printed(rich, give(-7));
    play.printed(rich, give(50));
    assert_eq!(credits(&play, rich), Purse::MOST);
}

#[test]
fn only_the_second_game_counts_components_and_chemicals() {
    for (game, left) in [(Game::K1, 2), (Game::K2, 0)] {
        let mut play = Play::with_rules(game);
        play.uti("salt", CHEMICALS, &[]);
        play.uti("wire", COMPONENTS, &[]);
        let droid = play.creature("droid", 0.0);
        play.give(droid, "salt", 7);
        play.give(droid, "wire", 3);
        assert_eq!(play.inventory(droid).len(), left);
        if game == Game::K2 {
            let ask = |action: Action| Code::new().object(0).call(action).call(Action::PrintInteger);
            assert_eq!(play.printed(droid, ask(Action::GetChemicals)), ["7"]);
            assert_eq!(play.printed(droid, ask(Action::GetItemComponent)), ["0"], "it gives the money");
            assert_eq!(item::purse(&play.world, droid).expect("a creature").components, 3);
        }
    }
}

#[test]
fn a_pazaak_card_joins_the_collection_and_brings_the_deck() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("card", CARD, &[("ModelVariation", Value::U8(8))]);
    play.uti("g_i_pazsidebd001", DECK, &[]);
    let hero = play.hero();
    play.give(hero, "card", 2);
    play.give(hero, "card", 1);
    assert_eq!(play.world.supplies.cards[1], 3, "the look of the item says which card it is");
    assert_eq!(play.inventory(hero), list(&[("g_i_pazsidebd001", 1)]));
}

#[test]
fn a_price_follows_the_kind_and_not_the_number() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("medpac", MEDPAC, &[]);
    play.uti("spice", MEDPAC, &[("AddCost", Value::U32(7))]);
    play.uti("relic", SWORD, &[("Plot", Value::U8(1))]);
    let soldier = play.creature("soldier", 0.0);
    let items =
        [("medpac", 5), ("spice", 1), ("relic", 1)].map(|(template, count)| play.give(soldier, template, count));
    let prices = |play: &mut Play| {
        items.map(|item| {
            let ask = play.the(item).call(Action::GetGoldPieceValue).call(Action::PrintInteger);
            play.printed(soldier, ask).remove(0)
        })
    };
    assert_eq!(prices(&mut play), ["100", "7", "0"]);
    play.printed(soldier, Code::new().float(0.05).string("spice").call(Action::ChangeItemCost));
    assert_eq!(prices(&mut play), ["5", "1", "0"], "all medical things are cheaper now, but none is for free");
}

#[test]
fn scripts_change_how_many_there_are_within_a_stack() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("medpac", MEDPAC, &[]);
    let soldier = play.creature("soldier", 0.0);
    let medpac = play.give(soldier, "medpac", 5);
    let mut set = |count: i32| {
        let code = Code::new().int(count).with_call(play.the(medpac));
        play.printed(soldier, code.call(Action::SetItemStackSize));
        play.inventory(soldier)[0].1
    };
    assert_eq!([set(12), set(1000), set(0)], [12, 99, 1]);
    let nothing = play.the(soldier).call(Action::GetNumStackedItems).call(Action::PrintInteger);
    let nothing = nothing.with_call(play.the(soldier)).call(Action::GetItemStackSize).call(Action::PrintInteger);
    let nothing = nothing.with_call(play.the(soldier)).call(Action::GetBaseItemType).call(Action::PrintInteger);
    assert_eq!(play.printed(soldier, nothing), ["-1", "0", "256"], "a creature is no item");
}

#[test]
fn a_destroyed_item_leaves_its_holder() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("sword", SWORD, &[]);
    play.script("lost", tags(&[Action::GetModuleItemLost]).end());
    let (module, soldier) = (play.world.module.object, play.fighter("soldier", 0.0));
    play.hook(module, Hook::LoseItem, "lost");
    let sword = play.give(soldier, "sword", 1);
    play.put_on(soldier, sword, 4);
    let destroy = Code::new().float(0.0).int(0).float(0.0).with_call(play.the(sword)).call(Action::DestroyObject);
    play.printed(soldier, destroy);
    assert_eq!((play.world.objects.contains(sword), play.worn(soldier, 4)), (false, String::new()));
}

#[test]
fn a_script_tells_the_module_that_an_item_was_used() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("spike", MEDPAC, &[]);
    let (user, door) = (play.creature("user", 0.0), play.creature("door", 3.0));
    let ask = tags(&[Action::GetItemActivated, Action::GetItemActivator, Action::GetItemActivatedTarget]);
    let ask = ask.call(Action::GetItemActivatedTargetLocation).call(Action::GetFacingFromLocation);
    play.script("used", ask.call(Action::FloatToInt).call(Action::PrintInteger).end());
    let module = play.world.module.object;
    play.hook(module, Hook::ActivateItem, "used");
    let spike = play.give(user, "spike", 1);
    let event = play.the(door).with_call(play.the(door)).call(Action::GetLocation).with_call(play.the(spike));
    let event = event.call(Action::EventActivateItem).call(Action::GetModule).call(Action::SignalEvent);
    play.printed(user, event);
    assert_eq!(play.output.printed, ["spike", "user", "door", "0"], "the place looks away from the user");
}

#[test]
fn a_creature_goes_to_what_it_takes() {
    let mut play = Play::with_rules(Game::K1);
    play.add_people();
    play.uti("medpac", MEDPAC, &[]);
    let (chest, thief) = (play.chest("chest", 0.0), play.creature("thief", 8.0));
    let place = Code::new().int(0).with_call(play.the(chest)).call(Action::GetLocation).string("medpac");
    let lying = play.answer(chest, place.call(Action::CreateItemOnFloor));
    play.object(lying).tag();
    let steps = |play: &mut Play, id: ObjectId| {
        (1..1000).find(|_| {
            play.step();
            play.world.objects.get(id).and_then(|item| Some(item.item()?.holder)) == Some(thief)
        })
    };
    play.printed(thief, play.the(lying).call(Action::ActionPickUpItem));
    let steps_to_it = steps(&mut play, lying).expect("it gets there");
    let x = play.object(thief).position().x;
    assert!((0.9..1.1).contains(&x), "it stops beside it: {x}");
    assert!((195..230).contains(&steps_to_it), "1.75 s of running and 1.5 s of reaching down: {steps_to_it}");
}

#[test]
fn who_gives_something_goes_there_first() {
    let mut play = Play::with_rules(Game::K1);
    play.add_people();
    play.uti("medpac", MEDPAC, &[]);
    let (giver, taker) = (play.creature("giver", 0.0), play.creature("taker", 6.0));
    let medpac = play.give(giver, "medpac", 1);
    play.printed(giver, play.the(taker).with_call(play.the(medpac)).call(Action::ActionGiveItem));
    assert_eq!(play.inventory(taker), []);
    play.finish(giver);
    assert_eq!(play.inventory(taker), list(&[("medpac", 1)]));
    let x = play.object(giver).position().x;
    assert!((4.4..5.0).contains(&x), "it stops where it reaches the other one: {x}");
}

#[test]
fn the_player_hears_of_what_he_gets_and_loses() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("medpac", MEDPAC, &[]);
    let (hero, stranger) = (play.hero(), play.creature("stranger", 0.0));
    // Waits until the player is told, and gives back whether he got or lost an item, and how much money.
    let told = |play: &mut Play| {
        (0..20).for_each(|_| drop(play.step()));
        let gains = play.world.party.summary.view().gains;
        (!gains.received.is_empty(), gains.item_lost, gains.credits)
    };
    let medpac = play.give(hero, "medpac", 2);
    assert_eq!(told(&mut play), (true, false, 0));
    play.give(stranger, "medpac", 1);
    play.printed(hero, Code::new().int(30).with_call(play.the(hero)).call(Action::GiveGoldToCreature));
    assert_eq!(told(&mut play), (false, false, 30), "the medpac of a stranger is none of his business");
    let less = Code::new().int(1).with_call(play.the(medpac)).call(Action::SetItemStackSize);
    play.printed(
        hero,
        less.with_call(Code::new().int(1).with_call(play.the(hero)).int(10).call(Action::TakeGoldFromCreature)),
    );
    assert_eq!(told(&mut play), (false, true, -10));
    let destroy = Code::new().float(0.0).int(0).float(0.0).with_call(play.the(medpac)).call(Action::DestroyObject);
    play.printed(hero, destroy);
    assert_eq!((told(&mut play), play.inventory(hero)), ((false, true, 0), Vec::new()));
}

#[test]
fn an_item_can_lie_on_the_ground_and_be_picked_up() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("medpac", MEDPAC, &[]);
    let soldier = play.creature("soldier", 3.0);
    let place = Code::new().int(0).object(0).call(Action::GetLocation).string("medpac");
    let item = play.answer(soldier, place.call(Action::CreateItemOnFloor));
    assert!(play.world.objects.placed().contains(&item));
    play.printed(soldier, play.the(item).call(Action::ActionPickUpItem));
    play.finish(soldier);
    assert_eq!(play.inventory(soldier), list(&[("medpac", 1)]));
    assert!(!play.world.objects.placed().contains(&item));
    play.printed(soldier, play.the(item).call(Action::ActionPutDownItem));
    play.finish(soldier);
    assert_eq!((play.inventory(soldier).len(), play.world.objects.placed().contains(&item)), (0, true));
}
