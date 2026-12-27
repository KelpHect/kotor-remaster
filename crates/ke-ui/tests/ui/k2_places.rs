//! What the player does in containers and shops, on the workbench and in the lab of K2, where they aren't those of K1.

use std::sync::Arc;

use ke_formats::ResRef;
use ke_frame::{
    BenchItem, BenchKind, BenchPart, BenchSlot, Command, ContainerView, CraftView, GalaxyMapView, GoodsView,
    InterfaceView, ItemCommand, ItemView, MenuView, PersonView, PlaceView, PlanetCommand, PlanetView, PropertyView,
    RecipeView, ScrapPages, ScrapView, SkillView, StoreView, VisitView, Words, WorkbenchView,
};
use ke_ui::play::Playing;
use ke_ui::{Input, PadButton};

use crate::places::{BELT, LIGHTSABER, MASK, MEDICINE, asked, game, id, party, shop, thing};
use crate::player::Player;
use crate::scenery::Scenery;
use crate::shipped::Shipped;

const SIZE: [u32; 2] = [1024, 768];

fn visit(place: VisitView, size: [u32; 2]) -> Player {
    Player::with(Shipped::k2(), Playing::default(), size, game(place), Scenery::default())
}

/// Every screen of a place, open and filled, with a name for its picture.
pub fn every_page(size: [u32; 2]) -> Vec<(&'static str, Player)> {
    let container =
        |items, is_searched| visit(VisitView::Container(ContainerView { object: id(100), is_searched, items }), size);
    let mut giving = container(Vec::new(), false);
    giving.press("BTN_GIVEITEMS");
    let mut selling = store(size);
    selling.press("BTN_Examine");
    let mut worn = store(size);
    worn.press("BTN_Examine");
    worn.press("BTN_Accept");
    let mut weapons = store(size);
    weapons.press("BTN_WEAPONS");
    let slots = |kind, button: &str| {
        let mut player = visit(VisitView::Workbench(workbench()), size);
        player.press(kind);
        player.press("BTN_UPGRADEITEMS");
        if !button.is_empty() {
            player.press(button);
        }
        player
    };
    let crafting = |place, buttons: &[&str]| {
        let mut player = visit(place, size);
        buttons.iter().for_each(|button| player.press(button));
        player
    };
    let mut there = visit(VisitView::GalaxyMap(galaxy_map(DXUN)), size);
    there.press("BTN_ACCEPT");
    let bench = || VisitView::Workbench(WorkbenchView { only_crafts: true, ..workbench() });
    let long = "What somebody wrote down about what he saw. ".repeat(40);
    vec![
        ("container-take", container(vec![thing(11, "Mask", MASK, 1), thing(12, "Packs", MEDICINE, 30)], false)),
        ("container-give", giving),
        ("container-body", container(Vec::new(), true)),
        ("store-buy", store(size)),
        ("store-weapons", weapons),
        ("store-sell", selling),
        ("store-worn", worn),
        ("workbench", visit(VisitView::Workbench(workbench()), size)),
        ("workbench-lightsaber", slots("BTN_LIGHTSABER", "")),
        ("workbench-blaster", slots("BTN_RANGED", "")),
        ("workbench-armor", slots("BTN_ARMOR", "")),
        ("workbench-parts", slots("BTN_RANGED", "BTN_UPGRADE31")),
        ("workbench-make", crafting(bench(), &[])),
        ("workbench-break", crafting(bench(), &["BTN_Examine"])),
        ("lab-make", crafting(VisitView::Lab(lab()), &["BTN_CREATE_STIMS"])),
        ("lab-break", crafting(VisitView::Lab(lab()), &["BTN_Examine"])),
        ("galaxy-map", visit(VisitView::GalaxyMap(galaxy_map(ONDERON)), size)),
        ("galaxy-map-there", there),
        ("data-pad", visit(VisitView::DataPad(Words::Own("A short note.".into())), size)),
        ("data-pad-long", visit(VisitView::DataPad(Words::Own(long)), size)),
    ]
}

/// The leader wears a belt that isn't in the shop, and a lightsaber like the one there, which it can't put away.
fn customer() -> InterfaceView {
    let (belt, saber) = (thing(7, "Old belt", BELT, 1), thing(8, "Lightsaber", LIGHTSABER, 1));
    let place = |slot, item: &ItemView, is_locked| PlaceView {
        slot,
        worn: Some(item.clone()),
        is_locked,
        ..PlaceView::default()
    };
    let menu = party();
    let leader = PersonView { places: vec![place(10, &belt, false), place(4, &saber, true)], ..menu.people[0].clone() };
    let goods = |item, price| GoodsView { item, price, is_endless: false };
    let shop = StoreView { worn: vec![goods(saber, 500), goods(belt, 10)], ..shop() };
    let menu = Arc::new(MenuView { people: vec![leader], ..menu });
    InterfaceView { menu, ..game(VisitView::Store(shop)) }
}

fn store(size: [u32; 2]) -> Player {
    Player::with(Shipped::k2(), Playing::default(), size, customer(), Scenery::default())
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_page_finds_its_controls_and_lies_on_the_display() {
    for size in [[800, 600], [1366, 768], [2560, 1440], [720, 1280]] {
        for (_, mut player) in every_page(size) {
            // What the display under it has in the place of faces and bars.
            player.finds_everything_but(&["po_pcarth", "yellowfill"]);
            player.names_everything();
            player.keeps_everything_on_the_display();
        }
    }
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn an_empty_body_is_no_empty_box() {
    let message = |is_searched| {
        let place = ContainerView { object: id(100), is_searched, ..ContainerView::default() };
        visit(VisitView::Container(place), SIZE).text("LBL_MESSAGE")
    };
    let text = |number| store(SIZE).string(number);
    assert_eq!([message(false), message(true)], [text(394), text(119_906)]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_shop_shows_one_kind_of_goods_at_a_time() {
    let mut player = store(SIZE);
    let texts = ["LBL_BUYSELL", "BTN_Accept", "BTN_Examine", "LBL_COST"].map(|tag| player.text(tag));
    assert_eq!(texts, [32132, 125_552, 41938, 41943].map(|text| player.string(text)));
    let goods = |player: &Player| player.text("LB_SHOPITEMS");
    assert_eq!(goods(&player), "Pack|Lightsaber|Fine mask|Fine belt");
    for (button, expected) in [
        ("BTN_WEAPONS", "Lightsaber"),
        ("BTN_ARMOR", "Fine mask|Fine belt"),
        ("BTN_MISC", "Pack"),
        ("BTN_ALL", "Pack|Lightsaber|Fine mask|Fine belt"),
    ] {
        player.press(button);
        assert_eq!(goods(&player), expected);
    }
    let mut pad = |button| {
        player.act(&[Input::PadDown { button, is_repeat: false }]);
        goods(&player)
    };
    use PadButton::{LeftShoulder, RightShoulder, Y};
    let everything = "Pack|Lightsaber|Fine mask|Fine belt";
    assert_eq!([LeftShoulder, RightShoulder, LeftShoulder].map(&mut pad), [everything, "Lightsaber", everything]);
    assert_eq!([Y, Y, Y, Y].map(pad), ["Lightsaber", "Fine mask|Fine belt", "Pack", everything]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_leader_can_sell_what_it_wears() {
    let mut player = store(SIZE);
    player.press("BTN_Examine");
    let worn = player.string(32346);
    let list = format!("Lightsaber ({worn})|Old belt ({worn})|Packs|Belt");
    assert_eq!(player.text("LB_INVITEMS"), list);
    assert_eq!(player.text("BTN_Accept"), player.string(125_553));
    let sell = |item| Command::Item(ItemCommand::Sell(id(item)));

    // Some things can't be taken off, and for the others it is asked.
    player.press("BTN_Accept");
    assert_eq!(player.text("LB_MESSAGE"), player.string(125_628));
    player.press("BTN_OK");
    player.press_row("LB_INVITEMS", 1);
    player.press("BTN_Accept");
    assert_eq!(player.text("LB_MESSAGE"), player.string(105_896));
    player.press("BTN_CANCEL");
    assert_eq!(asked(&mut player), []);
    player.press("BTN_Accept");
    player.press("BTN_OK");
    assert_eq!(asked(&mut player), [sell(7)]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_shop_tells_what_both_sides_have() {
    let mut player = store(SIZE);
    let mut shown = |list, row| {
        player.press_row(list, row);
        ["LBL_STOCK_VALUE", "LBL_ONHAND_VALUE"].map(|tag| player.text(tag))
    };
    // The leader wears the same lightsaber.
    assert_eq!([shown("LB_SHOPITEMS", 1), shown("LB_SHOPITEMS", 2)], [["1", "1"], ["1", "0"]]);
    let endless = shown("LB_SHOPITEMS", 0);
    player.press("BTN_Examine");
    let mut shown = |list, row| {
        player.press_row(list, row);
        ["LBL_STOCK_VALUE", "LBL_ONHAND_VALUE"].map(|tag| player.text(tag))
    };
    assert_eq!([shown("LB_INVITEMS", 0), shown("LB_INVITEMS", 2)], [["1", "1"], ["0", "12"]]);
    assert_eq!(endless, [&*player.string(41951), "0"]);
}

/// Rows of `baseitems.2da`.
const BLASTER: u16 = 12;
const ARMOR: u16 = 40;
const CRYSTAL: u16 = 11;

fn part(number: u32, name: &str, row: u16, count: u32) -> BenchPart {
    let property = PropertyView { cost_table: 1, cost: 2, ..PropertyView::default() };
    BenchPart { item: thing(number, name, CRYSTAL, count), row, properties: vec![property], ..BenchPart::default() }
}

/// A blaster that the leader wears, with a scope in it and a better one, and one that is too good for it. An armor without
/// anything, and a lightsaber with a crystal for power and a lens.
fn workbench() -> WorkbenchView {
    let slot = |parts, built_in| BenchSlot { parts, built_in };
    let model = |name| ResRef::new(name).expect("a short name");
    let blaster = BenchItem {
        item: thing(60, "Blaster", BLASTER, 1),
        kind: BenchKind::Ranged,
        wearer: Some(id(1)),
        model: model("w_blstrpstl_001"),
        texture: None,
        slots: vec![
            slot(
                vec![
                    part(70, "Scope", 5, 0),
                    part(71, "Good scope", 6, 2),
                    BenchPart { is_too_good: true, ..part(72, "Best scope", 7, 1) },
                ],
                Some(0),
            ),
            slot(vec![BenchPart { is_too_good: true, ..part(73, "Best cell", 8, 1) }], None),
            slot(vec![], None),
        ],
    };
    let armor = BenchItem {
        item: thing(61, "Armor", ARMOR, 1),
        kind: BenchKind::Armor,
        wearer: None,
        slots: vec![slot(vec![part(74, "Plates", 9, 1)], None), slot(vec![], None)],
        ..blaster.clone()
    };
    let power = || vec![part(80, "Heavy crystal", 20, 0), part(81, "Bright crystal", 21, 1)];
    let saber = BenchItem {
        item: thing(62, "Blue lightsaber", LIGHTSABER, 1),
        kind: BenchKind::Lightsaber,
        wearer: None,
        slots: vec![
            slot(power(), Some(0)),
            slot(vec![part(83, "Blue crystal", 0, 0), part(84, "Red crystal", 1, 1)], Some(0)),
            slot(power(), None),
            slot(vec![part(85, "Lens", 30, 0)], Some(0)),
            slot(vec![], None),
            slot(vec![], None),
        ],
        ..blaster.clone()
    };
    WorkbenchView { items: vec![blaster, armor, saber], craft: Some(components()), ..WorkbenchView::default() }
}

fn recipe(row: u16, name: &str, page: i32, cost: u32, is_possible: bool) -> RecipeView {
    let item = ItemView { count: u32::from(row), ..thing(90 + u32::from(row), name, CRYSTAL, 1) };
    RecipeView { row, item, page, cost, skill: 3, rank: if is_possible { 1 } else { 8 }, is_possible }
}

/// The party has 100 components. It can make a cheap spike, a dear one, one that it can't pay and one that is too hard, and
/// an edge; and it can break up a belt and its packs, but not both of its swords.
fn components() -> CraftView {
    let scrap = |item, gain, pages, has_parts| ScrapView { item: id(item), gain, pages, has_parts };
    CraftView {
        stock: 100,
        recipes: vec![
            recipe(0, "Spike", 4, 5, true),
            recipe(1, "Edge", 2, 5, true),
            recipe(2, "Good spike", 4, 60, true),
            recipe(3, "Dear spike", 4, 101, true),
            recipe(4, "Best spike", 4, 10, false),
        ],
        scraps: vec![
            scrap(1, 3, ScrapPages { clothes: true, ..ScrapPages::default() }, false),
            scrap(2, 60, ScrapPages { tools: true, ..ScrapPages::default() }, false),
            scrap(4, 9, ScrapPages { weapons: true, ..ScrapPages::default() }, true),
        ],
        free_cost: 50,
        free_gain: 50,
    }
}

fn lab() -> CraftView {
    let recipes = vec![recipe(0, "Pack", 0, 5, true), recipe(1, "Syringe", 1, 5, true), recipe(2, "Shot", 1, 9, false)];
    CraftView { recipes, ..components() }
}

/// Somebody at a place with a sword in the pack besides, who knows a little about repairs.
fn worker(place: VisitView) -> Player {
    let mut game = game(place);
    let mut menu = party();
    menu.items.push(thing(4, "Sword", BLASTER, 1));
    menu.people[0].skills = vec![SkillView { rank: 1, bonus: 2 }; 8];
    game.menu = Arc::new(menu);
    Player::with(Shipped::k2(), Playing::default(), SIZE, game, Scenery::default())
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_workbench_lists_everything_that_can_be_changed() {
    let mut player = visit(VisitView::Workbench(workbench()), SIZE);
    assert_eq!(player.screen(), "upgradesel");
    let worn = format!("Blaster ({})", player.string(32346));
    assert_eq!(player.text("LB_UPGRADELIST"), format!("{worn}|Armor|Blue lightsaber"));
    assert!(player.text("LB_DESCRIPTION").contains("All about Blaster"));
    for (button, expected) in [("BTN_LIGHTSABER", "Blue lightsaber"), ("BTN_RANGED", &worn), ("BTN_ARMOR", "Armor")] {
        player.press(button);
        assert_eq!(player.text("LB_UPGRADELIST"), expected);
    }
    player.press("BTN_MELEE");
    assert!(player.find("BTN_UPGRADEITEMS").is_some_and(|button| button.is_disabled));
    player.press("BTN_ALL");
    player.press_row("LB_UPGRADELIST", 1);
    player.press("BTN_UPGRADEITEMS");
    assert_eq!((player.screen(), player.text("LBL_TITLE")), ("upgrade".into(), "Armor".into()));
    player.press("BTN_BACK");
    player.press("BTN_BACK");
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::Close)]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn parts_for_every_slot_are_chosen_from_a_list() {
    let mut player = visit(VisitView::Workbench(workbench()), SIZE);
    player.press("BTN_UPGRADEITEMS");
    let shown = |player: &Player| ["LBL_SLOTNAME", "LBL_PROPERTY"].map(|tag| player.text(tag));
    let [name, does] = shown(&player);
    assert_eq!(name, "Scope");
    assert!(does.ends_with("+2, ") || does.contains('2'), "{does}");
    assert_eq!([player.find("LB_ITEMS"), player.find("BTN_OK")], [None, None]);
    let slots = (0..6).filter(|slot| player.find(&format!("BTN_UPGRADE3{}_LS", slot + 1)).is_some());
    assert_eq!(slots.count(), 0);

    player.press("BTN_UPGRADE31");
    let nothing = player.string(363);
    assert_eq!(player.text("LB_ITEMS"), format!("{nothing}|Scope|Good scope|Best scope"));
    assert_eq!([player.find("BTN_ASSEMBLE"), player.find("BTN_UPGRADE31")], [None, None]);
    player.press_row("LB_ITEMS", 3);
    assert!(player.text("LB_DESC").contains("All about Best scope"));
    player.press("BTN_OK");
    assert_eq!(player.text("LB_MESSAGE"), player.string(116_713));
    player.press("BTN_OK");
    player.press_row("LB_ITEMS", 2);
    player.press("BTN_OK");
    assert_eq!(shown(&player)[0], "Good scope");
    player.press("BTN_ASSEMBLE");
    let parts = vec![Some(6), None, None];
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::Upgrade { item: id(60), parts })]);
    assert_eq!(player.screen(), "upgradesel");

    player.press("BTN_LIGHTSABER");
    player.press("BTN_UPGRADEITEMS");
    player.point_at("BTN_UPGRADE36_LS");
    assert_eq!(shown(&player), [player.string(48466), "".into()]);
    // It never is without a color.
    player.press("BTN_UPGRADE32_LS");
    assert_eq!(player.text("LB_ITEMS"), "Blue crystal|Red crystal");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_script_can_choose_what_the_player_does_at_the_workbench() {
    let mut player = visit(VisitView::Workbench(WorkbenchView { only: Some(id(61)), ..workbench() }), SIZE);
    assert_eq!((player.screen(), player.text("LBL_TITLE")), ("upgrade".into(), "Armor".into()));
    player.press("BTN_BACK");
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::Close)]);

    let mut player = visit(VisitView::Workbench(WorkbenchView { only_crafts: true, ..workbench() }), SIZE);
    assert_eq!((player.screen(), player.text("BTN_Cancel")), ("component".into(), player.string(1582)));
    player.press("BTN_Cancel");
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::Close)]);

    // Without a word from a script the way back leads to the first page, if there is one to the things that can be made.
    let mut player = visit(VisitView::Workbench(workbench()), SIZE);
    player.press("BTN_CREATEITEMS");
    assert_eq!((player.screen(), player.text("BTN_Cancel")), ("component".into(), player.string(219)));
    player.press("BTN_Cancel");
    assert_eq!((player.screen(), asked(&mut player)), ("upgradesel".into(), vec![]));
    let player = visit(VisitView::Workbench(WorkbenchView { craft: None, ..workbench() }), SIZE);
    assert_eq!(player.find("BTN_CREATEITEMS"), None);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn things_are_made_of_components() {
    let mut player = worker(VisitView::Workbench(WorkbenchView { only_crafts: true, ..workbench() }));
    assert_eq!(player.text("LB_SHOPITEMS"), "Spike|Good spike|Dear spike|Best spike", "what has no page of its own");
    player.press("BTN_CREATE_MELEE");
    assert_eq!(player.text("LB_SHOPITEMS"), "Edge");
    let skill = player.text("LBL_RELATEDSKILL");
    let skill = skill.strip_suffix(" (3)").expect("its rank and its bonus");
    let numbers = ["LBL_COST_VALUE", "LBL_CREDITS_VALUE", "LBL_STOCK_VALUE"].map(|tag| player.text(tag));
    assert_eq!(numbers, ["5", "100", "1"]);
    let needed = format!("{}\n{skill} (1)\n", player.string(115_429));
    assert!(player.text("LB_DESCRIPTION").starts_with(&needed), "{:?}", player.text("LB_DESCRIPTION"));

    let make = |row| Command::Item(ItemCommand::Make(row));
    player.press("BTN_Accept");
    assert_eq!(asked(&mut player), [make(1)]);
    player.press("BTN_CREATE_MISC");
    for (row, refusal) in [(2, 116_297), (3, 116_292)] {
        player.press_row("LB_SHOPITEMS", row);
        player.press("BTN_Accept");
        assert_eq!(player.text("LB_MESSAGE"), player.string(refusal));
        player.press("BTN_OK");
    }
    player.press_row("LB_SHOPITEMS", 1);
    player.press("BTN_Accept");
    assert_eq!(player.text("LB_MESSAGE"), player.string(124_113).replace("<CUSTOM0>", "50"));
    player.press("BTN_CANCEL");
    assert_eq!(asked(&mut player), []);
    player.press("BTN_Accept");
    player.press("BTN_OK");
    assert_eq!(asked(&mut player), [make(2)]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn things_are_broken_up_into_chemicals_and_components() {
    let mut player = worker(VisitView::Workbench(WorkbenchView { only_crafts: true, ..workbench() }));
    player.press("BTN_Examine");
    assert_eq!(player.text("LB_INVITEMS"), "Belt|Packs|Sword");
    assert_eq!(player.text("LBL_TITLE"), player.string(115_425));
    assert_eq!([player.find("LB_SHOPITEMS"), player.find("LBL_RELATEDSKILL")], [None, None]);
    for (button, expected) in [
        ("BTN_BREAK_WEAPONS", "Sword"),
        ("BTN_BREAK_ARMOR", "Belt"),
        ("BTN_BREAK_USEABLE", "Packs"),
        ("BTN_BREAK_MISC", ""),
    ] {
        player.press(button);
        assert_eq!(player.text("LB_INVITEMS"), expected);
    }
    player.press("BTN_BREAK_ALL");
    player.press_row("LB_INVITEMS", 1);
    let numbers = ["LBL_COST_VALUE", "LBL_CREDITS_VALUE", "LBL_STOCK_VALUE"].map(|tag| player.text(tag));
    assert_eq!(numbers, ["60", "100", "12"]);
    player.press("BTN_Accept");
    assert_eq!(player.text("LB_MESSAGE"), player.string(124_115).replace("<CUSTOM0>", "50"));
    player.press("BTN_OK");
    player.press_row("LB_INVITEMS", 2);
    player.press("BTN_Accept");
    assert_eq!(player.text("LB_MESSAGE"), player.string(124_119));
    player.press("BTN_OK");
    player.press_row("LB_INVITEMS", 0);
    player.press("BTN_Accept");
    let expected = [2, 1].map(|item| Command::Item(ItemCommand::BreakUp(id(item))));
    assert_eq!(asked(&mut player), expected);

    let mut player = worker(VisitView::Lab(lab()));
    assert_eq!((player.screen(), player.text("LB_SHOPITEMS")), ("chemical".into(), "Pack".into()));
    player.press("BTN_CREATE_STIMS");
    assert_eq!(player.text("LB_SHOPITEMS"), "Syringe|Shot");
    player.press("BTN_Examine");
    assert_eq!((player.text("LB_INVITEMS"), player.find("BTN_CREATE_STIMS")), ("Belt|Packs|Sword".into(), None));
    player.press("BTN_Cancel");
    assert_eq!(asked(&mut player), [Command::Item(ItemCommand::Close)]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn a_data_pad_gets_wider_for_a_long_text() {
    let pad = |text: String| visit(VisitView::DataPad(Words::Own(text)), SIZE);
    let width = |player: &Player| {
        let place = player.find("LB_MESSAGE").expect("a text").place;
        place.max.x - place.min.x
    };
    let (mut short, long) = (pad("A note.".into()), pad("Many words. ".repeat(200)));
    assert_eq!((short.screen(), short.text("LB_MESSAGE")), ("datapad".into(), "A note.".into()));
    assert!(width(&long) > width(&short));
    short.press("BTN_OK");
    assert_eq!(asked(&mut short), [Command::Item(ItemCommand::Close)]);
}

/// The rows of planets in `planetary.2da`.
const DANTOOINE: u8 = 0;
const DXUN: u8 = 1;
const EBON_HAWK: u8 = 2;
const ONDERON: u8 = 7;
const TELOS: u8 = 9;

/// The ship is at Dxun. The party can go to Telos, knows Dantooine and Onderon, and has never heard of the others.
fn galaxy_map(chosen: u8) -> GalaxyMapView {
    let planet = |row| PlanetView {
        is_known: [DANTOOINE, DXUN, EBON_HAWK, ONDERON, TELOS].contains(&row),
        is_open: [DXUN, TELOS].contains(&row),
    };
    GalaxyMapView { chosen: Some(chosen), start: Some(DXUN), planets: (0..16).map(planet).collect() }
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_galaxy_map_says_why_the_ship_stays() {
    let at = |chosen| visit(VisitView::GalaxyMap(galaxy_map(chosen)), SIZE);
    let mut player = at(DXUN);
    // A planet that is closed can be looked at, too.
    player.press("LBL_Planet_Onderon");
    player.key(0xCD);
    let steps = [ONDERON, EBON_HAWK].map(|planet| Command::Planet(PlanetCommand::Choose(planet)));
    assert_eq!(asked(&mut player), steps);
    for (planet, reason) in [(DXUN, 125_629), (ONDERON, 136_291)] {
        let mut player = at(planet);
        player.press("BTN_ACCEPT");
        assert_eq!((player.screen(), player.text("LB_MESSAGE")), ("confirm".into(), player.string(reason)));
        assert_eq!(asked(&mut player), []);
    }
    let mut player = at(DANTOOINE);
    player.press("BTN_ACCEPT");
    assert_eq!((player.screen(), asked(&mut player)), ("galaxymap".into(), vec![]), "there is no reason in the table");
    let mut player = at(TELOS);
    player.press("BTN_ACCEPT");
    assert_eq!(asked(&mut player), [Command::Planet(PlanetCommand::Travel)]);
}
