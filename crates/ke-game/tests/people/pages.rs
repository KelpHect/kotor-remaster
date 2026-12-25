//! What the pages for the inventory, equipment, containers and shops show.

use crate::common;
use crate::common::Play;
use crate::common::goods::{ARMOR, MEDPAC, PISTOL, STAFF, SWORD, property};
use ke_formats::gff::{LocString, Value};
use ke_formats::{Game, ResType};
use ke_frame::{ChoiceView, Fit, ItemView, ObjectId, PlaceView, VisitView, Words};
use ke_game::{item, view};
use ke_script::Action;

fn pack(play: &Play) -> Vec<ItemView> {
    view(&play.world, &play.content, &play.output).menu.items.clone()
}

fn place(play: &Play, slot: u8) -> PlaceView {
    let view = view(&play.world, &play.content, &play.output);
    let places = &view.menu.people[0].places;
    places.iter().find(|place| place.slot == slot).expect("a place").clone()
}

fn fits(place: &PlaceView) -> Vec<(ObjectId, Fit)> {
    place.choices.iter().map(|ChoiceView { item, fit }| (*item, *fit)).collect()
}

#[test]
fn an_item_says_what_is_known_about_it() {
    let mut play = Play::with_rules(Game::K1);
    let words = |text: &str| Value::LocString(LocString { strref: None, texts: vec![(0, text.as_bytes().to_vec())] });
    let mut waiting = property(11, 0, 4, 5);
    waiting.set("UpgradeType", Value::U8(3));
    let look = [
        ("Description", words("a strange thing")),
        ("DescIdentified", words("a sharp sword")),
        ("Identified", Value::U8(0)),
        ("ModelVariation", Value::U8(7)),
        ("PropertiesList", Value::List(vec![property(5, 0, 2, 1), waiting])),
    ];
    play.uti("sword", SWORD, &look);
    let hero = play.hero();
    let sword = play.give(hero, "sword", 1);
    let [item] = &pack(&play)[..] else { panic!("one item") };
    assert_eq!((item.object, &item.name), (sword, &Words::Own("sword".to_owned())));
    assert_eq!((&item.description, item.icon.as_str()), (&Words::Own("a strange thing".to_owned()), "iw_sword_007"));
    assert_eq!((item.base, item.count, item.is_new, item.is_wearable), (0, 1, true, true));
    assert_eq!(item.properties.len(), 1, "the other one waits for an upgrade");
    assert_eq!((item.is_usable, item.refusal), (false, Some(42485)), "it is for the page for equipment");
    let code = common::Code::new().int(1).with_call(play.the(sword)).call(Action::SetIdentified);
    play.printed(hero, code);
    assert_eq!(pack(&play)[0].description, Words::Own("a sharp sword".to_owned()));
}

#[test]
fn clothes_have_the_icon_of_their_texture() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("robe", ARMOR, &[("ModelVariation", Value::U8(1)), ("TextureVar", Value::U8(3))]);
    let hero = play.hero();
    play.give(hero, "robe", 1);
    assert_eq!(pack(&play)[0].icon, "ia_armor_003");
}

#[test]
fn medicine_is_for_the_wounded() {
    let mut play = Play::with_rules(Game::K1);
    let heals = |power: u16| ("PropertiesList", Value::List(vec![property(10, power, 3, 1)]));
    play.uti("medpac", MEDPAC, &[heals(1)]);
    let hero = play.hero();
    play.give(hero, "medpac", 3);
    let look = |play: &Play| pack(play).first().map(|item| (item.is_usable, item.refusal));
    play.object(hero).hit_points = 1000;
    assert_eq!(look(&play), Some((true, Some(42499))));
    play.object(hero).hit_points = 5;
    assert_eq!(look(&play), Some((true, None)));
    play.world.area.restricted = true;
    assert_eq!(look(&play), Some((false, Some(42486))), "the story doesn't allow it here");
}

#[test]
fn an_item_says_how_often_it_can_be_used() {
    let mut play = Play::with_rules(Game::K1);
    let powers = [1, 4, 5, 6, 9, 13].map(|cost| property(10, 1, 3, cost)).to_vec();
    let charges = [("Charges", Value::U8(10)), ("MaxCharges", Value::U8(12)), ("PropertiesList", Value::List(powers))];
    play.uti("device", MEDPAC, &charges);
    let hero = play.hero();
    play.give(hero, "device", 1);
    // Once, for 3 charges, for 2, for 1, twice a day, and always.
    assert_eq!(pack(&play)[0].uses, [[0, 0], [3, 4], [5, 12], [10, 12], [2, 2], [0, 0]]);
}

#[test]
fn a_place_shows_what_fits_and_who_can_wear_it() {
    let mut play = Play::with_rules(Game::K1);
    for (template, base) in [("sword", SWORD), ("pistol", PISTOL), ("staff", STAFF), ("armor", ARMOR)] {
        play.uti(template, base, &[]);
    }
    let hero = play.hero();
    let [sword, pistol, staff] = ["sword", "pistol", "staff"].map(|template| play.give(hero, template, 1));
    assert_eq!(fits(&place(&play, 4)), [(sword, Fit::Fits), (pistol, Fit::Fits), (staff, Fit::Fits)]);
    assert_eq!((place(&play, 1).refusal, place(&play, 4).refusal), (Some(42345), None), "there is no armor");

    play.put_on(hero, sword, 4);
    let other = play.give(hero, "sword", 1);
    assert_eq!(place(&play, 4).worn.map(|item| item.object), Some(sword));
    assert_eq!(fits(&place(&play, 5)), [(other, Fit::Fits), (pistol, Fit::Unpaired)], "a staff is for the right hand");
    play.put_on(hero, staff, 4);
    let left = place(&play, 5);
    assert_eq!((left.is_taken, left.refusal, left.choices.len()), (true, Some(42344), 0));

    let armor = play.give(hero, "armor", 1);
    play.object(hero).creature_mut().expect("a creature").sheet.feats.clear();
    assert_eq!(fits(&place(&play, 1)), [(armor, Fit::Refused)], "he never learned to wear it");
}

#[test]
fn some_bodies_of_k2_keep_what_they_have() {
    for (cell, locked) in [("0x10", vec![4, 18]), ("0x20", vec![5, 19]), ("****", vec![])] {
        let mut play = Play::with_rules(Game::K2);
        play.table("appearance", &format!("2DA V2.0\n\nrace modeltype equipslotslocked\n0 c_droid S {cell}\n"));
        let hero = play.hero();
        play.object(hero).creature_mut().expect("a creature").appearance = 0;
        let slots = [0, 1, 4, 5, 18, 19].into_iter().filter(|slot| place(&play, *slot).is_locked);
        assert_eq!(slots.collect::<Vec<_>>(), locked, "{cell}");
    }
}

#[test]
fn the_hands_show_what_they_do() {
    let mut play = Play::with_rules(Game::K1);
    let sharp = Value::List(vec![property(11, 0, 4, 2)]);
    play.uti("sword", SWORD, &[]);
    play.uti("razor", SWORD, &[("PropertiesList", sharp)]);
    let hero = play.hero();
    let hands = |play: &Play| {
        let view = view(&play.world, &play.content, &play.output);
        (view.menu.people[0].right_hand, view.menu.people[0].left_hand)
    };
    let [sword, razor] = ["sword", "razor"].map(|template| play.give(hero, template, 1));
    play.put_on(hero, sword, 4);
    let (right, left) = hands(&play);
    assert_eq!((right.damage, right.is_damage_raised, left), ([1, 8], false, None));
    play.put_on(hero, razor, 5);
    let (_, left) = hands(&play);
    let left = left.expect("a weapon in the left hand");
    assert_eq!((left.damage, left.is_damage_raised), ([3, 10], true));
}

#[test]
fn a_shop_names_its_prices_and_a_container_its_contents() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("sword", SWORD, &[]);
    play.uti("medpac", MEDPAC, &[("AddCost", Value::U32(10))]);
    play.utm("shop", &[("medpac", true), ("sword", false)]);
    play.utp("chest", &["sword"], &[]);
    let hero = play.hero();
    let [shop, chest] = play.open(&[("shop", ResType::UTM), ("chest", ResType::UTP)])[..] else { panic!("two") };
    play.give(hero, "medpac", 4);
    let visit = |play: &Play| view(&play.world, &play.content, &play.output).visit;
    assert!(visit(&play).is_none());

    play.act(|ctx| item::open(ctx, chest, hero));
    let Some(VisitView::Container(view)) = visit(&play).as_deref().cloned() else { panic!("a container") };
    assert_eq!((view.object, view.items.len(), view.items[0].count), (chest, 1, 1));
    play.act(|ctx| item::close(ctx, chest, hero));

    let code = common::Code::new().int(0).int(0).with_call(play.the(hero)).with_call(play.the(shop));
    play.printed(hero, code.call(Action::OpenStore));
    let Some(VisitView::Store(view)) = visit(&play).as_deref().cloned() else { panic!("a shop") };
    assert_eq!((view.object, view.sells, view.buys, view.offers), (shop, true, true, vec![5]));
    let goods: Vec<_> = view.goods.iter().map(|goods| (goods.price, goods.is_endless)).collect();
    assert_eq!(goods, [(200, false), (20, true)]);
}
