//! Shops: what they have, what they take and what they pay.

use crate::common::goods::{BLADE, MEDPAC, SWORD};
use crate::common::{Code, Play, nothing, ran};
use ke_formats::gff::Value;
use ke_formats::{Game, ResType};
use ke_frame::{ItemCommand, ObjectId, SoundEvent, VisitView};
use ke_game::item::{self, Screen, store};
use ke_game::object::{Hook, Object};
use ke_game::view;
use ke_script::Action;

fn goods(play: &Play, shop: ObjectId) -> Vec<(String, i32)> {
    let goods = &play.world.objects.get(shop).and_then(Object::store).expect("a shop").goods;
    let look = |id: &ObjectId| {
        let object = play.world.objects.get(*id).expect("it is there");
        (object.tag().to_string(), object.item().expect("an item").count)
    };
    goods.items().iter().map(look).collect()
}

fn own(list: &[(&str, i32)]) -> Vec<(String, i32)> {
    list.iter().map(|(tag, count)| ((*tag).to_owned(), *count)).collect()
}

fn credits(play: &Play, who: ObjectId) -> i32 {
    item::purse(&play.world, who).expect("a purse").credits
}

/// Opens the shop with a script that changes its prices.
fn open(play: &mut Play, shop: ObjectId, up: i32, down: i32) {
    let hero = play.world.party.player;
    let code = Code::new().int(down).int(up).with_call(play.the(hero)).with_call(play.the(shop));
    play.printed(hero, code.call(Action::OpenStore));
}

fn market() -> (Play, ObjectId, ObjectId) {
    market_of(Game::K1)
}

/// A shop with a sword for 100, medpacs for 10 that never run out and a stack of blades for 40, and a customer.
fn market_of(game: Game) -> (Play, ObjectId, ObjectId) {
    let mut play = Play::with_rules(game);
    play.uti("sword", SWORD, &[]);
    play.uti("medpac", MEDPAC, &[("AddCost", Value::U32(10))]);
    play.uti("blade", BLADE, &[("AddCost", Value::U32(40)), ("StackSize", Value::U16(3))]);
    play.uti("knife", SWORD, &[("AddCost", Value::U32(40))]);
    play.uti("relic", SWORD, &[("Plot", Value::U8(1))]);
    play.utm("shop", &[("medpac", true), ("blade", false), ("sword", false), ("knife", false)]);
    play.script("opened", nothing());
    let hero = play.hero();
    let shop = play.open(&[("shop", ResType::UTM)])[0];
    play.step();
    (play, hero, shop)
}

#[test]
fn the_dearest_goods_come_first() {
    let (play, ..) = market();
    let shop = play.world.objects.by_tag(b"shop")[0];
    assert_eq!(goods(&play, shop), own(&[("sword", 1), ("blade", 3), ("knife", 1), ("medpac", 1)]));
}

#[test]
fn the_party_buys_and_sells_one_at_a_time() {
    let (mut play, hero, shop) = market();
    let find = |play: &Play, tag: &str| {
        let goods = play.world.objects.get(shop).and_then(Object::store).expect("a shop").goods.items().to_vec();
        goods
            .into_iter()
            .find(|id| play.world.objects.get(*id).is_some_and(|item| item.tag().as_bytes() == tag.as_bytes()))
    };
    let give = Code::new().int(500).with_call(play.the(hero)).call(Action::GiveGoldToCreature);
    play.printed(hero, give);
    let sword = find(&play, "sword").expect("a sword");
    play.command(ItemCommand::Buy(sword));
    assert_eq!(credits(&play, hero), 500, "no shop is open");

    open(&mut play, shop, 0, 0);
    assert_eq!(play.world.supplies.screen, Some(Screen::Store(shop)));
    assert_eq!((store::price(&play.world, shop, sword), store::offer(&play.world, shop, sword)), (200, 50));
    play.command(ItemCommand::Buy(sword));
    assert!(matches!(play.output.sounds[..], [SoundEvent::Interface(9)]));
    let (blade, medpac) = (find(&play, "blade").expect("blades"), find(&play, "medpac").expect("medpacs"));
    play.command(ItemCommand::Buy(blade));
    play.command(ItemCommand::Buy(medpac));
    play.command(ItemCommand::Buy(medpac));
    assert_eq!(credits(&play, hero), 500 - 200 - 80 - 2 * 20);
    assert_eq!(play.inventory(hero), own(&[("sword", 1), ("medpac", 2), ("blade", 1)]));
    assert_eq!(goods(&play, shop), own(&[("blade", 2), ("knife", 1), ("medpac", 1)]));

    play.command(ItemCommand::Sell(sword));
    assert!(matches!(play.output.sounds[..], [SoundEvent::Interface(11)]));
    let bought = find(&play, "medpac").expect("medpacs");
    assert_eq!(bought, medpac);
    let own_medpacs = play.world.supplies.items.items()[0];
    play.command(ItemCommand::Sell(own_medpacs));
    let own_blade = play.world.supplies.items.items()[1];
    play.command(ItemCommand::Sell(own_blade));
    assert_eq!(credits(&play, hero), 180 + 50 + 5 + 20);
    assert_eq!(goods(&play, shop), own(&[("sword", 1), ("blade", 3), ("knife", 1), ("medpac", 1)]));
    assert_eq!(play.inventory(hero), own(&[("medpac", 1)]));
}

#[test]
fn nobody_buys_on_credit_and_no_shop_wants_a_relic() {
    let (mut play, hero, shop) = market();
    let relic = play.give(hero, "relic", 1);
    open(&mut play, shop, 0, 0);
    let first = play.world.objects.get(shop).and_then(Object::store).expect("a shop").goods.items()[0];
    let before = goods(&play, shop);
    play.command(ItemCommand::Buy(first));
    play.command(ItemCommand::Sell(relic));
    assert_eq!((goods(&play, shop), play.output.sounds.len()), (before, 0));
    assert_eq!(play.inventory(hero), own(&[("relic", 1)]));
    play.object(shop).store_mut().expect("a shop").buys = false;
    let sword = play.give(hero, "sword", 1);
    play.command(ItemCommand::Sell(sword));
    assert_eq!(play.inventory(hero).len(), 2, "this one only sells");
}

#[test]
fn the_leader_of_k2_sells_what_it_wears() {
    let (mut play, hero, shop) = market_of(Game::K2);
    let [sword, knife] = ["sword", "knife"].map(|tag| play.give(hero, tag, 1));
    play.put_on(hero, sword, 4);
    play.put_on(hero, knife, 5);
    open(&mut play, shop, 0, 0);
    let worn = |play: &Play| match view(&play.world, &play.content, &play.output).visit.as_deref() {
        Some(VisitView::Store(shop)) => shop.worn.iter().map(|goods| (goods.item.object, goods.price)).collect(),
        _ => Vec::new(),
    };
    assert_eq!(worn(&play), [(sword, 50), (knife, 20)]);
    play.command(ItemCommand::Sell(sword));
    assert_eq!((credits(&play, hero), worn(&play)), (50, vec![(knife, 20)]));
    assert_eq!([4, 5].map(|slot| play.worn(hero, slot)), ["knife", ""], "the other weapon moves over");
    assert_eq!(goods(&play, shop)[0], ("sword".into(), 2));
}

#[test]
fn a_script_opens_a_shop_with_its_own_prices() {
    let (mut play, hero, shop) = market();
    let sword = play.world.objects.get(shop).and_then(Object::store).expect("a shop").goods.items()[0];
    let prices = |play: &Play| (store::price(&play.world, shop, sword), store::offer(&play.world, shop, sword));
    assert_eq!(prices(&play), (200, 50));
    open(&mut play, shop, 25, -20);
    assert_eq!(prices(&play), (225, 30));
    assert!(play.output.happenings().iter().count() > 0);
    play.command(ItemCommand::Close);
    assert_eq!(play.world.supplies.screen, None);
    open(&mut play, shop, 5000, 5000);
    assert_eq!(prices(&play), (300, 150), "at most by 100");
    let code = Code::new().int(0).int(0).with_call(play.the(hero)).with_call(play.the(shop));
    play.script("open", code.call(Action::OpenStore).end());
    assert_eq!(play.run("open", hero), [ran("open", hero), ran("opened", shop)]);
    assert_eq!(play.world.objects.get(shop).map(|shop| shop.hooks.get(Hook::Open).is_some()), Some(true));
}

#[test]
fn a_shop_takes_new_goods_in_the_order_of_their_price() {
    let (mut play, hero, shop) = market();
    play.uti("axe", SWORD, &[("AddCost", Value::U32(60))]);
    let axe = play.give(hero, "axe", 1);
    open(&mut play, shop, 0, 0);
    play.command(ItemCommand::Sell(axe));
    let order: Vec<String> = goods(&play, shop).into_iter().map(|(tag, _)| tag).collect();
    // The original puts it in front of the last one that costs more, not behind.
    assert_eq!(order, ["axe", "sword", "blade", "knife", "medpac"]);
}
