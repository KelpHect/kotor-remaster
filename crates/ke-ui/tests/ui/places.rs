//! What the player does in containers and shops, on the workbench and on the galaxy map.

use std::sync::Arc;

use ke_formats::ResRef;
use ke_frame::{
    BenchItem, BenchKind, BenchPart, BenchResult, BenchSlot, ClassView, Command, ContainerView, DrawItem,
    GalaxyMapView, GoodsView, InterfaceView, ItemCommand, ItemView, MenuView, ObjectId, PersonView, PlaceView,
    PlanetCommand, PlanetView, PropertyView, Stage, StageHook, StoreView, VisitView, Words, WorkbenchView,
};
use ke_ui::play::Playing;
use ke_ui::{Input, PadButton, Role, Sound};

use crate::player::Player;
use crate::scenery::Scenery;
use crate::shipped::Shipped;

const SIZE: [u32; 2] = [1024, 768];

/// Keys by their scan codes.
const ESCAPE: u8 = 0x01;
const ENTER: u8 = 0x1C;
const LEFT_SHIFT: u8 = 0x2A;
const UP: u8 = 0xC8;
const LEFT: u8 = 0xCB;
const RIGHT: u8 = 0xCD;
const DOWN: u8 = 0xD0;

/// Rows of `baseitems.2da`.
pub const LIGHTSABER: u16 = 8;
pub const MASK: u16 = 44;
pub const BELT: u16 = 47;
pub const MEDICINE: u16 = 55;

/// Somebody who has just come to a place.
fn visit(game: InterfaceView) -> Player {
    Player::with(Shipped::k1(), Playing::default(), SIZE, game, Scenery::default())
}

/// Every screen of a place, open and filled, with a name for its picture.
pub fn pages() -> Vec<(&'static str, Player)> {
    let mut giving = container(Vec::new());
    giving.press("BTN_GIVEITEMS");
    let mut selling = store(shop());
    selling.press("BTN_Examine");
    let mut kinds = visit(game(VisitView::Workbench(workbench())));
    kinds.point_at("BTN_UPGRADEITEMS");
    let mut items = visit(game(VisitView::Workbench(workbench())));
    items.press("BTN_RANGED");
    let mut crystals = slots("BTN_LIGHTSABER");
    crystals.press("BTN_UPGRADE31");
    vec![
        ("container-take", container(vec![thing(11, "Mask", MASK, 1), thing(12, "Packs", MEDICINE, 30)])),
        ("container-give", giving),
        ("store-buy", store(shop())),
        ("store-sell", selling),
        ("galaxy-map", map(DANTOOINE)),
        ("workbench", kinds),
        ("workbench-items", items),
        ("workbench-blaster", slots("BTN_RANGED")),
        ("workbench-sword", slots("BTN_MELEE")),
        ("workbench-lightsaber", slots("BTN_LIGHTSABER")),
        ("workbench-crystals", crystals),
    ]
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_page_finds_its_controls_and_pictures() {
    let pages = pages();
    for (_, player) in &pages {
        // Places on the galaxy map for planets that never came.
        player.finds_everything_but(&["lbl_live02", "lbl_live03", "lbl_live04", "lbl_live05"]);
        player.names_everything();
    }
    let mut layouts: Vec<String> = pages.iter().map(|(_, player)| player.screen()).collect();
    layouts.sort();
    layouts.dedup();
    assert_eq!(layouts, ["container", "galaxymap", "store", "upgrade", "upgradeitems", "upgradesel"]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_page_lies_on_the_display() {
    for (_, mut player) in pages() {
        player.keeps_everything_on_the_display();
    }
}

/// The object with a number.
pub fn id(number: u32) -> ObjectId {
    ObjectId::new(number)
}

/// An item with the number of its object, a made-up name, its kind and how many there are.
pub fn thing(number: u32, name: &str, base: u16, count: u32) -> ItemView {
    ItemView {
        object: id(number),
        name: Words::Own(name.into()),
        description: Words::Own(format!("All about {name}")),
        icon: "ii_belt_001".into(),
        base,
        count,
        ..ItemView::default()
    }
}

/// The party with what it carries: a belt, twelve packs and something that the story needs.
pub fn party() -> MenuView {
    let classes = vec![ClassView { class: 0, level: 3 }, ClassView { class: 1, level: 1 }];
    // It makes its wearer stronger by one.
    let strength = PropertyView { cost_table: 1, cost: 1, ..PropertyView::default() };
    let belt = ItemView { properties: vec![strength], ..thing(7, "Old belt", BELT, 1) };
    let worn = PlaceView { slot: 10, worn: Some(belt), ..PlaceView::default() };
    let holocron = ItemView { is_plot: true, ..thing(3, "Holocron", MASK, 1) };
    MenuView {
        people: vec![PersonView { classes, places: vec![worn], ..PersonView::default() }],
        credits: 1000,
        items: vec![thing(1, "Belt", BELT, 1), holocron, thing(2, "Packs", MEDICINE, 12)],
        ..MenuView::default()
    }
}

/// The game stops the time itself while the player is there.
pub fn game(visit: VisitView) -> InterfaceView {
    InterfaceView { menu: Arc::new(party()), visit: Some(Arc::new(visit)), paused: true, ..InterfaceView::default() }
}

fn container(items: Vec<ItemView>) -> Player {
    visit(game(VisitView::Container(ContainerView { object: id(100), items, ..ContainerView::default() })))
}

/// What the screens asked the game for since the last time, but for a pause.
pub fn asked(player: &mut Player) -> Vec<Command> {
    let mut commands = std::mem::take(&mut player.output.commands);
    commands.retain(|command| !matches!(command, Command::SetPaused(_)));
    commands
}

fn leave(player: &mut Player) {
    (player.game.visit, player.game.paused) = (None, false);
    player.wait(0.0);
    assert_eq!(player.screen(), "mipc2");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn everything_is_taken_out_of_a_container_at_once() {
    let mut player = container(vec![thing(11, "Mask", MASK, 1), thing(12, "Packs", MEDICINE, 3)]);
    let open: Vec<&str> = player.interface.open_layouts().collect();
    assert_eq!(open, ["mipc2", "container"], "without the box that says that the player has paused the game");
    assert_eq!(player.text("LB_ITEMS"), "Mask|Packs");
    assert_eq!([player.text("LBL_MESSAGE"), player.text("BTN_OK")], [393, 38542].map(|text| player.string(text)));
    let other = format!("{} {}", player.string(47884), player.string(38543));
    assert_eq!(player.text("BTN_GIVEITEMS"), other);
    assert!(player.output.pointer.is_some(), "the pointer is put on the button");
    // A single thing can't be chosen.
    player.press_row("LB_ITEMS", 1);
    assert_eq!(asked(&mut player), []);
    player.press("BTN_OK");
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::TakeAll)]);
    // It stays until the game says that it is closed.
    assert_eq!(player.screen(), "container");
    leave(&mut player);
    assert!(!player.game.paused);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_keys_are_enough_for_a_container() {
    let items = (0..12).map(|number| thing(20 + number, &format!("Mask {number}"), MASK, 1)).collect();
    let mut player = container(items);
    let top = |player: &Player| player.rows("LB_ITEMS")[0].place.min.y;
    let before = top(&player);
    player.key(DOWN);
    player.key(DOWN);
    assert!(top(&player) < before);
    player.key(UP);
    player.key(UP);
    assert_eq!(top(&player), before);
    player.key(ENTER);
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::TakeAll)]);

    player.act(&[Input::PadDown { button: PadButton::X, is_repeat: false }]);
    player.key(DOWN);
    player.key(ENTER);
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::PutIn { item: id(2), count: 1 })]);
    player.key(ESCAPE);
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::Close)]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn an_empty_container_takes_what_the_party_gives() {
    let mut player = container(Vec::new());
    assert_eq!(player.text("LBL_MESSAGE"), player.string(394));
    player.press("BTN_GIVEITEMS");
    assert_eq!([player.text("LBL_MESSAGE"), player.text("BTN_OK")], [392, 38543].map(|text| player.string(text)));
    assert_eq!(player.text("LB_ITEMS"), "Belt|Packs", "without what the story needs");
    player.press("BTN_OK");
    player.press_row("LB_ITEMS", 1);
    player.act(&[Input::KeyDown { key: LEFT_SHIFT, is_repeat: false }, Input::ButtonDown, Input::ButtonUp]);
    let given = [(1, 1), (2, 1), (2, 12)].map(|(item, count)| ItemCommand::PutIn { item: id(item), count });
    assert_eq!(asked(&mut player), given.map(Command::Item));

    // Another container begins with what is in it.
    let items = vec![thing(30, "Mask", MASK, 1)];
    let other = ContainerView { object: id(101), items, ..ContainerView::default() };
    player.game.visit = Some(Arc::new(VisitView::Container(other)));
    player.wait(0.0);
    assert_eq!((player.text("LBL_MESSAGE"), player.text("LB_ITEMS")), (player.string(393), "Mask".into()));
}

/// A shop with a cheap belt, a mask for much money, a lightsaber that nobody can pay and packs that never run out.
pub fn shop() -> StoreView {
    let goods =
        |number, name, base, price, is_endless| GoodsView { item: thing(number, name, base, 1), price, is_endless };
    StoreView {
        object: id(200),
        sells: true,
        buys: true,
        goods: vec![
            goods(41, "Fine belt", BELT, 60, false),
            goods(42, "Fine mask", MASK, 201, false),
            goods(43, "Lightsaber", LIGHTSABER, 1001, false),
            goods(44, "Pack", MEDICINE, 10, true),
        ],
        offers: vec![30, 5, 201],
        ..StoreView::default()
    }
}

fn store(store: StoreView) -> Player {
    visit(game(VisitView::Store(store)))
}

/// Presses a button of a question.
fn answer(player: &mut Player, button: &str) {
    assert_eq!(player.screen(), "confirm");
    player.press(button);
    assert_eq!(player.screen(), "store");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_shop_shows_its_goods_in_its_own_order() {
    let mut player = store(shop());
    assert_eq!(player.screen(), "store");
    assert_eq!(player.sounds(), [Sound::OPEN]);
    // Medicine, weapons, masks, belts: `storepanelsort`.
    assert_eq!(player.text("LB_SHOPITEMS"), "Pack|Lightsaber|Fine mask|Fine belt");
    assert_eq!(player.find("LB_INVITEMS"), None);
    let texts = ["LBL_BUYSELL", "BTN_Accept", "BTN_Examine", "LBL_COST"].map(|tag| player.text(tag));
    assert_eq!(texts, [32132, 32132, 41938, 41943].map(|text| player.string(text)));
    let shown = |player: &Player| {
        ["LBL_CREDITS_VALUE", "LBL_COST_VALUE", "LBL_STOCK_VALUE", "LB_DESCRIPTION"].map(|tag| player.text(tag))
    };
    let endless = player.string(41951);
    // A line is empty over the description.
    assert_eq!(shown(&player), ["1000", "10", &endless, "\nAll about Pack"], "the first one is chosen");
    player.press_row("LB_SHOPITEMS", 3);
    assert_eq!(shown(&player), ["1000", "60", "1", "\nAll about Fine belt"]);
    player.key(ESCAPE);
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::Close)]);
    player.sounds();
    leave(&mut player);
    assert_eq!(player.sounds(), [Sound::CLOSE]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn whoever_buys_is_asked_when_it_costs_much() {
    let mut player = store(shop());
    // A double click, the button and the key buy.
    player.press_row("LB_SHOPITEMS", 0);
    player.click();
    player.press("BTN_Accept");
    player.key(ENTER);
    let buy = |item| Command::Item(ItemCommand::Buy(id(item)));
    assert_eq!(asked(&mut player), [buy(44), buy(44), buy(44)]);

    player.press_row("LB_SHOPITEMS", 1);
    player.press("BTN_Accept");
    assert_eq!(player.text("LB_MESSAGE"), player.string(41950));
    answer(&mut player, "BTN_OK");
    assert_eq!(asked(&mut player), [], "it costs more than there is");

    // 201 is more than 50 for each of the leader's four levels.
    player.press_row("LB_SHOPITEMS", 2);
    player.press("BTN_Accept");
    assert_eq!(player.text("LB_MESSAGE"), player.string(42020).replace("<CUSTOM0>", "200"));
    answer(&mut player, "BTN_CANCEL");
    // That no isn't forgotten when he closes the next box.
    player.press_row("LB_SHOPITEMS", 1);
    player.press("BTN_Accept");
    answer(&mut player, "BTN_OK");
    assert_eq!(asked(&mut player), []);
    player.press_row("LB_SHOPITEMS", 2);
    player.press("BTN_Accept");
    answer(&mut player, "BTN_OK");
    assert_eq!(asked(&mut player), [buy(42)]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn whoever_sells_chooses_from_what_the_party_carries() {
    let mut player = store(shop());
    player.press("BTN_Examine");
    let texts = ["LBL_BUYSELL", "BTN_Accept", "BTN_Examine", "LBL_COST"].map(|tag| player.text(tag));
    assert_eq!(texts, [32130, 32130, 41937, 41945].map(|text| player.string(text)));
    assert_eq!(player.text("LB_INVITEMS"), "Packs|Belt", "without what the story needs");
    assert_eq!([player.text("LBL_COST_VALUE"), player.text("LBL_STOCK_VALUE")], ["201", "12"]);
    player.press("BTN_Accept");
    assert_eq!(player.text("LB_MESSAGE"), player.string(41985).replace("<CUSTOM0>", "200"));
    answer(&mut player, "BTN_OK");
    player.press_row("LB_INVITEMS", 1);
    player.press("BTN_Accept");
    let sell = |item| Command::Item(ItemCommand::Sell(id(item)));
    assert_eq!(asked(&mut player), [sell(2), sell(1)]);
    player.press("BTN_Examine");
    assert_eq!(player.text("LB_SHOPITEMS"), "Pack|Lightsaber|Fine mask|Fine belt");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_shop_can_only_sell_or_only_buy() {
    let mut player = store(StoreView { buys: false, ..shop() });
    assert_eq!(player.find("BTN_Examine"), None);
    player.act(&[Input::PadDown { button: PadButton::X, is_repeat: false }]);
    assert!(player.find("LB_SHOPITEMS").is_some());
    let player = store(StoreView { sells: false, goods: Vec::new(), ..shop() });
    assert_eq!((player.find("BTN_Examine"), player.text("LB_INVITEMS")), (None, "Packs|Belt".into()));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_place_in_the_list_stays_after_a_deal() {
    let mut store_view = shop();
    store_view.goods = (0..20)
        .map(|number| GoodsView {
            item: thing(50 + number, &format!("Mask {number}"), MASK, 1),
            price: 1,
            is_endless: false,
        })
        .collect();
    let mut player = store(store_view.clone());
    player.press_row("LB_SHOPITEMS", 12);
    let before: Vec<_> = player.rows("LB_SHOPITEMS").iter().map(|row| (row.place, row.is_active)).collect();
    store_view.goods.remove(12);
    player.game.visit = Some(Arc::new(VisitView::Store(store_view)));
    player.wait(0.0);
    let after: Vec<_> = player.rows("LB_SHOPITEMS").iter().map(|row| (row.place, row.is_active)).collect();
    assert_eq!(after[..], before[..19]);
    assert_eq!(player.text("LB_DESCRIPTION"), "\nAll about Mask 13");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_shop_reminds_the_player_of_what_he_wears() {
    let mut player = store(shop());
    let mut help = |row| {
        player.point_at_row("LB_SHOPITEMS", row);
        player.find("LB_SHOPITEMS").and_then(|list| list.help)
    };
    assert_eq!([help(0), help(1), help(2)], [None, None, None]);
    // The leader wears a belt.
    let worn = help(3).expect("words about the belt");
    let (name, facts) = worn.split_once('\n').expect("a name and what it does");
    assert_eq!(name, format!("Old belt ({})", player.string(32346)));
    assert!(facts.contains("+1") && !facts.contains("All about"), "{facts}");
}

/// The rows of planets in `planetary.2da`.
const TARIS: u8 = 1;
const DANTOOINE: u8 = 3;
const TATOOINE: u8 = 4;
const KASHYYYK: u8 = 5;

/// The party can travel to Taris, Dantooine and Kashyyyk, and only knows of Tatooine.
fn map(chosen: u8) -> Player {
    let planet = |row| PlanetView {
        is_known: [TARIS, DANTOOINE, TATOOINE, KASHYYYK].contains(&row),
        is_open: [TARIS, DANTOOINE, KASHYYYK].contains(&row),
    };
    visit(game(VisitView::GalaxyMap(GalaxyMapView {
        chosen: Some(chosen),
        start: None,
        planets: (0..16).map(planet).collect(),
    })))
}

/// The planet that the screens asked for since the last time.
fn chosen(player: &mut Player) -> Vec<u8> {
    let planet = |command| if let Command::Planet(PlanetCommand::Choose(planet)) = command { planet } else { u8::MAX };
    asked(player).into_iter().map(planet).collect()
}

/// The 3D pictures, from the lowest one on.
fn stages(player: &mut Player) -> Vec<Stage> {
    let stage = |item| if let DrawItem::Stage(view) = item { Some(view.stage) } else { None };
    player.drawing().items.into_iter().filter_map(stage).collect()
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_galaxy_map_shows_the_planets_that_the_party_knows() {
    let mut player = map(DANTOOINE);
    assert_eq!((player.screen(), player.sounds()), ("galaxymap".into(), vec![Sound::OPEN]));
    let shown: Vec<String> =
        player.nodes().into_iter().filter(|node| node.role == Role::Button).map(|node| node.name).collect();
    // From the top to the bottom.
    let expected = [32211, 32212, 32213, 32216, 48582, 1581].map(|name| player.string(name));
    assert_eq!(shown, expected);
    let texts = [32211, 38691].map(|text| player.string(text));
    assert_eq!([player.text("LBL_PLANETNAME"), player.text("LBL_DESC")], texts);
    player.wait(1.5);
    let [galaxy, planet] = &stages(&mut player)[..] else { panic!("the map and the planet") };
    assert_eq!((&*galaxy.models[0].model, &*galaxy.models[0].clips[0].name), ("galaxy", "default"));
    let clips: Vec<(&str, f32, bool)> =
        planet.models[0].clips.iter().map(|clip| (&*clip.name, clip.seconds, clip.follows)).collect();
    assert_eq!((&*planet.models[0].model, clips), ("planet_02", vec![("zoomin", 1.5, false), ("rotate", 1.5, true)]));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_planet_is_chosen_with_the_pointer_and_with_the_keys() {
    let mut player = map(DANTOOINE);
    // Whether the party can go there is up to the game.
    player.press("LBL_Planet_Tatooine");
    player.press("LBL_Planet_Dantooine");
    assert_eq!(chosen(&mut player), [TATOOINE], "Dantooine is chosen already");
    player.sounds();
    for (key, expected) in [(RIGHT, KASHYYYK), (DOWN, KASHYYYK), (LEFT, TARIS), (UP, TARIS)] {
        player.key(key);
        assert_eq!((chosen(&mut player), player.sounds()), (vec![expected], vec![Sound::ENTER]));
    }
    player.game = map(TARIS).game;
    player.wait(1.0);
    assert_eq!(stages(&mut player)[1].models[0].clips[0].seconds, 0.0, "it comes near again");
    player.key(LEFT);
    assert_eq!(chosen(&mut player), [KASHYYYK], "the first one comes after the last one");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_ship_travels_or_stays() {
    let mut player = map(DANTOOINE);
    player.key(ENTER);
    player.press("BTN_ACCEPT");
    player.key(ESCAPE);
    player.press("BTN_BACK");
    let expected = [PlanetCommand::Travel, PlanetCommand::Travel, PlanetCommand::Close, PlanetCommand::Close];
    assert_eq!(asked(&mut player), expected.map(Command::Planet));
    player.sounds();
    leave(&mut player);
    assert_eq!(player.sounds(), [Sound::CLOSE]);
}

/// Rows of `baseitems.2da` for things that take upgrades.
const VIBRO_SWORD: u16 = 3;
const BLASTER: u16 = 12;
const CRYSTAL: u16 = 11;

fn model(name: &str) -> ResRef {
    ResRef::new(name).expect("a short name")
}

/// An upgrade that adds one property, and how many the party has.
fn part(number: u32, name: &str, row: u16, count: u32) -> BenchPart {
    let property = PropertyView { property: row, ..PropertyView::default() };
    BenchPart { item: thing(number, name, CRYSTAL, count), row, properties: vec![property], ..BenchPart::default() }
}

/// A blaster that the leader wears, with a scope in it and an energy cell for it in the pack; it can't be worn with a beam
/// splitter, and there is no hair trigger. A sword without upgrades, and a lightsaber with a crystal for power and a blue
/// one.
fn workbench() -> WorkbenchView {
    let slot = |parts, built_in| BenchSlot { parts, built_in };
    let blaster = BenchItem {
        item: thing(60, "Blaster", BLASTER, 1),
        kind: BenchKind::Ranged,
        wearer: Some(id(1)),
        model: model("w_blstrpstl_001"),
        texture: None,
        slots: vec![
            slot(vec![part(70, "Scope", 5, 0)], Some(0)),
            slot(vec![part(71, "Energy cell", 6, 2)], None),
            slot(vec![BenchPart { unfits_wearer: true, ..part(72, "Beam splitter", 7, 1) }], None),
            slot(vec![part(73, "Hair trigger", 8, 0)], None),
        ],
    };
    let sword = BenchItem {
        item: thing(61, "Sword", VIBRO_SWORD, 1),
        kind: BenchKind::Melee,
        wearer: None,
        model: model("w_vbroswrd_001"),
        slots: (0..3).map(|row| slot(vec![part(74, "Upgrade", row, 0)], None)).collect(),
        ..blaster.clone()
    };
    let power =
        || vec![part(80, "Heavy crystal", 20, 0), part(81, "Bright crystal", 21, 1), part(82, "Rough crystal", 22, 0)];
    let result = BenchResult { item: thing(62, "Red lightsaber", LIGHTSABER, 1), model: model("w_lghtsbr_002") };
    let red = BenchPart { result: Some(Box::new(result)), ..part(84, "Red crystal", 1, 1) };
    let saber = BenchItem {
        item: thing(62, "Blue lightsaber", LIGHTSABER, 1),
        kind: BenchKind::Lightsaber,
        wearer: None,
        model: model("w_lghtsbr_001"),
        slots: vec![
            slot(power(), Some(0)),
            slot(vec![part(83, "Blue crystal", 0, 0), red], Some(0)),
            slot(power(), None),
        ],
        ..blaster.clone()
    };
    WorkbenchView { items: vec![blaster, sword, saber], ..WorkbenchView::default() }
}

/// The page with the slots of one of the items.
fn slots(kind: &str) -> Player {
    let mut player = visit(game(VisitView::Workbench(workbench())));
    player.press(kind);
    player.press("BTN_UPGRADEITEM");
    assert_eq!(player.screen(), "upgrade");
    player
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_workbench_offers_the_kinds_of_items_that_the_party_has() {
    let mut player = visit(game(VisitView::Workbench(workbench())));
    assert_eq!((player.screen(), player.sounds()), ("upgradesel".into(), vec![]));
    let is_dead = |player: &Player, tag| player.find(tag).expect("a button").is_disabled;
    let kinds = ["BTN_LIGHTSABER", "BTN_RANGED", "BTN_MELEE", "BTN_ARMOR"];
    assert_eq!(kinds.map(|tag| is_dead(&player, tag)), [false, false, false, true]);
    player.press("BTN_ARMOR");
    assert_eq!(player.screen(), "upgradesel");
    // The button below opens the kind that was lit last.
    player.point_at("BTN_RANGED");
    player.press("BTN_UPGRADEITEMS");
    let worn = format!("Blaster ({})", player.string(32346));
    assert_eq!((player.screen(), player.text("LB_ITEMS")), ("upgradeitems".into(), worn));
    assert!(player.text("LB_DESCRIPTION").contains("All about Blaster"));
    player.key(ESCAPE);
    player.key(ENTER);
    assert_eq!(player.screen(), "upgradeitems", "the keys act on the kind that was chosen before");
    player.press("BTN_BACK");
    player.press("BTN_BACK");
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::Close)]);
    leave(&mut player);

    let mut player = visit(game(VisitView::Workbench(WorkbenchView::default())));
    assert!(is_dead(&player, "BTN_UPGRADEITEMS"));
    player.key(ENTER);
    assert_eq!(player.screen(), "upgradesel");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn upgrades_are_put_in_and_taken_out_until_the_player_likes_them() {
    let mut player = slots("BTN_RANGED");
    let shown = |player: &Player| ["LBL_SLOTNAME", "LBL_UPGRADE_COUNT"].map(|tag| player.text(tag));
    let names = [32487, 32488, 32489, 32490].map(|name| player.string(name));
    assert_eq!(shown(&player), [&*names[0], "0"], "the first slot is lit");
    assert!(!player.text("LBL_PROPERTY").is_empty());
    for (tag, name) in ["BTN_UPGRADE41", "BTN_UPGRADE42", "BTN_UPGRADE43", "BTN_UPGRADE44"].into_iter().zip(&names) {
        assert!(player.find(tag).is_some_and(|button| button.name.starts_with(name)));
    }
    assert_eq!(player.find("BTN_UPGRADE31"), None);
    assert_eq!(player.find("LB_ITEMS"), None);
    // The scope comes out, and the energy cell goes in.
    player.press("BTN_UPGRADE41");
    assert_eq!(shown(&player), [&*names[0], "1"]);
    player.point_at("BTN_UPGRADE42");
    assert_eq!(shown(&player), [&*names[1], "2"]);
    player.click();
    assert_eq!(shown(&player), [&*names[1], "1"]);
    // Nobody has a hair trigger.
    player.press("BTN_UPGRADE44");
    assert_eq!(shown(&player), [&*names[3], "0"]);
    // The leader can't wear the blaster with a beam splitter.
    player.press("BTN_UPGRADE43");
    assert_eq!(player.text("LB_MESSAGE"), player.string(42489));
    player.press("BTN_CANCEL");
    assert_eq!(shown(&player), [&*names[2], "1"]);
    player.press("BTN_UPGRADE43");
    player.press("BTN_OK");
    assert_eq!(shown(&player), [&*names[2], "0"]);
    assert_eq!(asked(&mut player), [], "nothing has happened yet");
    player.sounds();
    player.press("BTN_ASSEMBLE");
    assert!(player.sounds().contains(&Sound::UPGRADE));
    let parts = vec![None, Some(6), Some(7), None];
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::Upgrade { item: id(60), parts })]);
    assert_eq!(player.screen(), "upgradeitems");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn an_item_stays_as_it_was_when_the_player_goes_back() {
    let mut player = slots("BTN_RANGED");
    player.press("BTN_UPGRADE41");
    player.press("BTN_BACK");
    assert_eq!((player.screen(), asked(&mut player)), ("upgradeitems".into(), vec![]));
    player.press("BTN_UPGRADEITEM");
    assert_eq!(player.text("LBL_UPGRADE_COUNT"), "0", "the scope is in it again");
    // Without a change there is nothing to do.
    player.press("BTN_ASSEMBLE");
    assert_eq!((player.screen(), asked(&mut player)), ("upgradeitems".into(), vec![]));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn crystals_of_a_lightsaber_are_chosen_from_a_list() {
    let mut player = slots("BTN_LIGHTSABER");
    assert_eq!(player.text("LBL_LSSLOTNAME"), "Heavy crystal");
    player.press("BTN_UPGRADE33");
    // Nothing, and what the party has: the heavy crystal is in the other slot.
    let nothing = player.string(363);
    assert_eq!(player.text("LB_ITEMS"), format!("{nothing}|Bright crystal"));
    assert_eq!([player.find("BTN_ASSEMBLE"), player.find("BTN_UPGRADE31")], [None, None]);
    player.point_at_row("LB_ITEMS", 1);
    assert!(player.text("LB_DESC_LS").ends_with("All about Bright crystal"));
    player.click();
    assert_eq!(player.text("LBL_LSSLOTNAME"), "Bright crystal");
    player.press("BTN_UPGRADE31");
    assert_eq!(player.text("LB_ITEMS"), format!("{nothing}|Heavy crystal"));
    player.press_row("LB_ITEMS", 0);
    assert_eq!(player.text("LBL_LSSLOTNAME"), player.string(36977));
    // It never is without a color.
    player.press("BTN_UPGRADE32");
    assert_eq!(player.text("LB_ITEMS"), "Blue crystal|Red crystal");
    player.key(ESCAPE);
    assert_eq!((player.screen(), player.text("LBL_LSSLOTNAME")), ("upgrade".into(), "Blue crystal".into()));
    player.key(ENTER);
    player.key(DOWN);
    player.key(ENTER);
    assert_eq!(player.text("LBL_LSSLOTNAME"), "Red crystal");
    assert_eq!(stages(&mut player)[0].models[1].model, "w_lghtsbr_002");
    player.press("BTN_ASSEMBLE");
    let parts = vec![None, Some(1), Some(21)];
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::Upgrade { item: id(62), parts })]);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn an_item_turns_on_the_stage_of_the_workbench() {
    let mut player = slots("BTN_RANGED");
    player.wait(2.0);
    let [stage] = &stages(&mut player)[..] else { panic!("one stage") };
    let [light, blaster] = &stage.models[..] else { panic!("the item in the light") };
    assert_eq!((&*light.model, &*light.clips[0].name, light.clips[0].seconds), ("upgitem_light", "rotate", 2.0));
    assert_eq!(blaster.stands_on, Some(StageHook { model: 0, node: "rotatehook3".into() }));
    assert_eq!((&*stage.camera.node, blaster.turn), ("camerahook3", 0.0));
    // A sword has no hook to turn with.
    let mut player = slots("BTN_MELEE");
    player.wait(2.0);
    let stage = &stages(&mut player)[0];
    assert_eq!((&*stage.camera.node, &stage.models[1].stands_on, stage.models[1].turn), ("camerahook2", &None, -140.0));
    let mut player = slots("BTN_LIGHTSABER");
    let stage = &stages(&mut player)[0];
    assert_eq!((&*stage.camera.node, &*stage.models[1].clips[0].name), ("camerahook41", "powered"));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn a_script_can_put_an_item_on_the_workbench() {
    let bench = WorkbenchView { only: Some(id(60)), ..workbench() };
    let mut player = visit(game(VisitView::Workbench(bench.clone())));
    assert_eq!(player.screen(), "upgrade");
    player.press("BTN_BACK");
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::Close)]);
    assert_eq!(player.screen(), "upgrade", "the first page never comes to light");
    leave(&mut player);
    // The game closes it by itself when the item is done.
    let mut player = visit(game(VisitView::Workbench(bench)));
    player.press("BTN_UPGRADE42");
    player.press("BTN_ASSEMBLE");
    let parts = vec![Some(5), Some(6), None, None];
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::Upgrade { item: id(60), parts })]);
    leave(&mut player);
}
