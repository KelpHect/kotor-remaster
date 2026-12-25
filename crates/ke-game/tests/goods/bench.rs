//! The workbench of both games, and what K2 makes and breaks up there and in the lab.

use crate::common::goods::{ARMOR, BLADE, MEDPAC, ROBE, SWORD, property};
use crate::common::{Code, Play, resref};
use ke_formats::gff::{Struct, Value};
use ke_formats::{Game, ResId, ResType};
use ke_frame::{
    BenchKind, BenchSlot, CraftView, ItemCommand, ObjectId, ScrapPages, SwoopFitting, SwoopSlot, VisitView,
    WorkbenchView,
};
use ke_game::object::{Object, by_rules};
use ke_game::view;
use ke_rules::testing::table;
use ke_rules::{Skill, Slot};
use ke_script::Action;

const RIGHT: i32 = 4;
const LEFT: i32 = 5;
/// The row of a lightsaber with one long blade in `baseitems.2da` of both games.
const SABER: i32 = 8;

/// Something that an item does as soon as the part in a row of `upgrade.2da` is built in.
fn waiting(mut property: Struct, row: u8) -> Struct {
    property.set("UpgradeType", Value::U8(row));
    property
}

/// More defence.
fn guard(amount: u16) -> Struct {
    property(1, 0, 1, amount)
}

/// Only for one side of the Force.
fn for_side(side: u16) -> Struct {
    property(43, side, 0, 0)
}

fn properties(list: Vec<Struct>) -> (&'static str, Value) {
    ("PropertiesList", Value::List(list))
}

/// Opens the workbench with a script: for one item, or for everything.
fn open(play: &mut Play, item: Option<ObjectId>) {
    let who = play.world.party.player;
    let code = item.map_or_else(|| Code::new().object(1), |item| play.the(item));
    play.printed(who, code.call(Action::ShowUpgradeScreen));
}

fn visit(play: &Play) -> Option<VisitView> {
    view(&play.world, &play.content, &play.output).visit.map(|visit| (*visit).clone())
}

fn bench(play: &Play) -> WorkbenchView {
    match visit(play) {
        Some(VisitView::Workbench(bench)) => bench,
        other => panic!("no workbench: {other:?}"),
    }
}

/// What a place offers: the row of each part and how many the party has. Then what is in it.
fn offers(slot: &BenchSlot) -> (Vec<(u16, u32)>, Option<u16>) {
    let parts = slot.parts.iter().map(|part| (part.row, part.item.count)).collect();
    (parts, slot.built_in.map(|part| slot.parts[part].row))
}

fn upgrade(play: &mut Play, item: ObjectId, parts: &[Option<u16>]) {
    play.command(ItemCommand::Upgrade { item, parts: parts.to_vec() });
}

fn defence(play: &Play, who: ObjectId) -> i32 {
    by_rules(&play.world, &play.content, who, |it| it.defence().total()).expect("the rules")
}

fn count(play: &Play, template: &str) -> i32 {
    ke_game::item::count_of(&play.world, play.world.party.player, resref(template))
}

fn worn(play: &Play, who: ObjectId, slot: Slot) -> Option<ObjectId> {
    play.world.objects.get(who).and_then(Object::creature).and_then(|creature| creature.goods.worn.get(slot))
}

#[test]
fn a_part_of_the_first_game_lets_a_property_of_the_item_work() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("sword", SWORD, &[properties(vec![waiting(guard(3), 1)])]);
    play.uti("knife", SWORD, &[]);
    play.uti("u_alloy", MEDPAC, &[]);
    let hero = play.hero();
    let sword = play.give(hero, "sword", 1);
    play.give(hero, "knife", 1);
    play.give(hero, "u_alloy", 2);
    play.put_on(hero, sword, RIGHT);
    let before = defence(&play, hero);

    open(&mut play, None);
    assert!(play.world.clock.is_paused());
    let view = bench(&play);
    let [item] = &view.items[..] else { panic!("the knife takes no parts") };
    assert_eq!((item.item.object, item.kind, item.wearer), (sword, BenchKind::Melee, Some(hero)));
    assert_eq!((item.model, item.item.properties.len()), (resref("w_sword_001"), 0));
    let slots: Vec<_> = item.slots.iter().map(offers).collect();
    assert_eq!(slots, [(vec![], None), (vec![(1, 2)], None), (vec![], None)]);
    assert_eq!(item.slots[1].parts[0].properties.len(), 1, "it says what it would do");

    upgrade(&mut play, sword, &[None, Some(1), None]);
    assert_eq!((worn(&play, hero, Slot::RightWeapon), defence(&play, hero)), (Some(sword), before + 3));
    assert_eq!(offers(&bench(&play).items[0].slots[1]), (vec![(1, 1)], Some(1)));
    upgrade(&mut play, sword, &[None, None, None]);
    assert_eq!((defence(&play, hero), count(&play, "u_alloy")), (before, 2));
    play.command(ItemCommand::Close);
    assert_eq!((visit(&play), play.world.clock.is_paused()), (None, false));
}

#[test]
fn both_weapons_go_back_to_their_hands() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("sword", SWORD, &[]);
    // Only for the dark side when the part is in it.
    play.uti("knife", SWORD, &[properties(vec![waiting(for_side(3), 1)])]);
    play.uti("u_alloy", MEDPAC, &[]);
    let hero = play.hero();
    let [sword, knife] = ["sword", "knife"].map(|template| play.give(hero, template, 1));
    play.give(hero, "u_alloy", 1);
    play.put_on(hero, knife, RIGHT);
    play.put_on(hero, sword, LEFT);
    let hands = |play: &Play| [Slot::RightWeapon, Slot::LeftWeapon].map(|slot| worn(play, hero, slot));
    assert_eq!(hands(&play), [Some(knife), Some(sword)]);

    open(&mut play, None);
    assert!(bench(&play).items[0].slots[1].parts[0].unfits_wearer);
    upgrade(&mut play, knife, &[None; 3]);
    assert_eq!(hands(&play), [Some(knife), Some(sword)], "nothing has changed");
    upgrade(&mut play, knife, &[None, Some(1), None]);
    assert_eq!(hands(&play), [Some(sword), None], "the one that is left goes to the right hand");
    assert!(play.world.supplies.items.contains(knife));
    let view = bench(&play);
    assert_eq!((view.items[0].wearer, offers(&view.items[0].slots[1]).1), (None, Some(1)));
}

#[test]
fn one_of_a_stack_is_changed() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("blade", BLADE, &[properties(vec![waiting(guard(1), 1)])]);
    play.uti("u_alloy", MEDPAC, &[]);
    let hero = play.hero();
    let blades = play.give(hero, "blade", 3);
    play.give(hero, "u_alloy", 1);
    open(&mut play, Some(blades));
    assert_eq!(bench(&play).only, Some(blades));
    upgrade(&mut play, blades, &[None, Some(1), None]);
    assert_eq!(visit(&play), None, "the script wanted this one only");
    let mut found = play.inventory(hero);
    found.sort();
    assert_eq!(found, [("blade".to_owned(), 1), ("blade".to_owned(), 2)]);
    upgrade(&mut play, blades, &[None; 3]);
    assert_eq!(count(&play, "u_alloy"), 0, "the workbench is closed");
}

#[test]
fn a_crystal_makes_another_lightsaber_that_keeps_the_others() {
    let mut play = Play::with_rules(Game::K1);
    let kinds = table("template upgradetype\n0 u_crystal 0\n1 u_alloy 2\n2 u_gem 0");
    play.content.insert(ResId::new(resref("upgrade"), ResType::TWO_DA), kinds);
    for color in ["long_blue", "long_red"] {
        play.uti(color, SABER, &[properties(vec![waiting(guard(2), 0), waiting(guard(1), 2)])]);
    }
    for part in ["c_blue", "c_red", "u_crystal", "u_gem"] {
        play.uti(part, MEDPAC, &[]);
    }
    let hero = play.hero();
    let saber = play.give(hero, "long_blue", 1);
    for part in ["c_red", "u_crystal", "u_gem"] {
        play.give(hero, part, 1);
    }
    play.put_on(hero, saber, RIGHT);
    let before = defence(&play, hero);
    open(&mut play, None);
    let item = bench(&play).items.remove(0);
    let slots: Vec<_> = item.slots.iter().map(offers).collect();
    let crystals = (vec![(0, 1), (2, 1)], None);
    assert_eq!(slots, [crystals.clone(), (vec![(0, 0), (1, 1)], Some(0)), crystals]);
    let results: Vec<_> = item.slots[1].parts.iter().map(|part| part.result.is_some()).collect();
    assert_eq!((item.kind, results), (BenchKind::Lightsaber, vec![false, true]));

    // The same crystal can't be in both places, and without a color for the middle one it stays as it is.
    upgrade(&mut play, saber, &[Some(0), None, Some(0)]);
    assert_eq!((defence(&play, hero), worn(&play, hero, Slot::RightWeapon)), (before + 2, Some(saber)));
    upgrade(&mut play, saber, &[Some(2), Some(1), Some(0)]);
    assert_eq!((play.worn(hero, RIGHT).as_str(), defence(&play, hero)), ("long_red", before + 3));
    assert!(!play.world.objects.contains(saber));
    let left = ["c_blue", "c_red", "u_crystal", "u_gem"].map(|part| count(&play, part));
    assert_eq!(left, [1, 0, 0, 0]);
    let item = bench(&play).items.remove(0);
    assert_eq!(item.slots.iter().map(|slot| offers(slot).1).collect::<Vec<_>>(), [Some(0), Some(1), Some(2)]);
}

#[test]
fn companions_who_stay_at_home_have_their_things_on_the_workbench() {
    let mut play = Play::with_rules(Game::K1);
    play.uti("sword", SWORD, &[properties(vec![waiting(guard(1), 1)])]);
    play.uti("u_alloy", MEDPAC, &[]);
    play.utc("friend", &[("sword", 16, false)], &[], &[]);
    let hero = play.hero();
    play.give(hero, "u_alloy", 1);
    let meet = Code::new().string("friend").int(0).call(Action::AddAvailableNPCByTemplate);
    play.printed(hero, meet);
    let friend = |play: &Play| play.world.party.companions[0].object;
    assert_eq!(friend(&play), ObjectId::INVALID);
    open(&mut play, None);
    let item = bench(&play).items.remove(0);
    assert_eq!(item.wearer, Some(friend(&play)));
    upgrade(&mut play, item.item.object, &[None, Some(1), None]);
    play.command(ItemCommand::Close);
    assert_eq!(friend(&play), ObjectId::INVALID, "he is gone again");
    let stored = play.world.party.companions[0].stored.as_ref().expect("he is kept");
    assert!(stored.items[0].item().expect("his sword").has_upgrade(1));
}

/// The kinds of parts for a sword in K2 are 7 to 9.
fn parts_of_the_second_game() -> Play {
    let mut play = Play::with_rules(Game::K2);
    let kinds = table("template upgradetype\n0 u_grip 7\n1 u_edge 8\n2 u_fine 8");
    play.content.insert(ResId::new(resref("upgrade"), ResType::TWO_DA), kinds);
    for (part, level) in [("u_grip", 1), ("u_edge", 1), ("u_fine", 2)] {
        play.uti(part, MEDPAC, &[("UpgradeLevel", Value::U8(level)), properties(vec![guard(u16::from(level))])]);
    }
    play.uti("sword", SWORD, &[("UpgradeLevel", Value::U8(1)), properties(vec![guard(1)])]);
    play
}

#[test]
fn a_part_of_the_second_game_brings_its_properties_along() {
    let mut play = parts_of_the_second_game();
    play.uti("knife", SWORD, &[]);
    let hero = play.hero();
    let sword = play.give(hero, "sword", 1);
    for template in ["u_grip", "u_edge", "u_fine", "knife"] {
        play.give(hero, template, 1);
    }
    play.put_on(hero, sword, RIGHT);
    let before = defence(&play, hero);
    open(&mut play, None);
    let view = bench(&play);
    assert_eq!((view.items.len(), view.only_crafts), (1, false), "the knife can't be changed");
    let slots: Vec<_> = view.items[0].slots.iter().map(offers).collect();
    assert_eq!(slots, [(vec![(0, 1)], None), (vec![(1, 1), (2, 1)], None), (vec![], None)]);
    let too_good: Vec<bool> = view.items[0].slots[1].parts.iter().map(|part| part.is_too_good).collect();
    assert_eq!(too_good, [false, true]);

    upgrade(&mut play, sword, &[Some(0), Some(2), None]);
    let item = |play: &Play| play.world.objects.get(sword).and_then(Object::item).expect("the sword").clone();
    assert_eq!((item(&play).parts[..2].to_vec(), item(&play).properties.len()), (vec![Some(0), None], 2));
    upgrade(&mut play, sword, &[Some(0), Some(1), None]);
    assert_eq!((item(&play).properties.len(), count(&play, "u_grip") + count(&play, "u_edge")), (3, 0));
    let shown = &bench(&play).items[0];
    assert_eq!((shown.item.properties.len(), offers(&shown.slots[1]).1), (1, Some(1)), "its own is shown apart");
    upgrade(&mut play, sword, &[None, Some(1), None]);
    assert_eq!((item(&play).properties.len(), count(&play, "u_grip")), (2, 1));
    assert_eq!(defence(&play, hero), before + 1, "its own bonus and that of the edge");
}

fn craft(play: &Play) -> CraftView {
    match visit(play) {
        Some(VisitView::Workbench(WorkbenchView { craft: Some(craft), .. }) | VisitView::Lab(craft)) => craft,
        other => panic!("nothing is made here: {other:?}"),
    }
}

/// Somebody with these ranks in repairing and healing, and what can be made.
fn workshop(repair: i8, healing: i8) -> (Play, ObjectId) {
    let mut play = parts_of_the_second_game();
    let tables = [
        (
            "itemcreate",
            "label skill group level align base_skill\n0 robe 4 2 0 0 5\n1 sword 10 1 0 0 5\n2 u_fine 14 4 0 0 5",
        ),
        ("chemicalcreate", "label skilllevel group base_skill\n0 medpac 2 1 7\n1 stim 2 5 7"),
    ];
    for (name, text) in tables {
        play.content.insert(ResId::new(resref(name), ResType::TWO_DA), table(text));
    }
    for (template, base) in [("robe", ROBE), ("armor", ARMOR), ("medpac", MEDPAC), ("stim", MEDPAC)] {
        play.uti(template, base, &[]);
    }
    let hero = play.hero();
    let sheet = &mut play.object(hero).creature_mut().expect("a creature").sheet;
    sheet.skills.set(Skill::Repair, repair);
    sheet.skills.set(Skill::TreatInjury, healing);
    (play, hero)
}

#[test]
fn things_are_made_of_components_and_give_some_back() {
    let (mut play, hero) = workshop(5, 0);
    play.world.supplies.purse.components = 7;
    let sword = play.give(hero, "sword", 1);
    for template in ["armor", "medpac"] {
        play.give(hero, template, 1);
    }
    open(&mut play, None);
    let view = craft(&play);
    let recipes: Vec<_> = view.recipes.iter().map(|it| (it.row, it.page, it.cost, it.is_possible)).collect();
    assert_eq!(recipes, [(0, 2, 5, true), (1, 1, 5, false)], "the third one is too hard to be shown");
    assert_eq!((view.stock, view.free_cost, view.free_gain, view.recipes[1].item.count), (7, 150, 150, 1));
    // A quarter of what it costs, rounded down, but at least one. The medpac is for the lab.
    let scraps: Vec<_> = view.scraps.iter().map(|it| (it.gain, it.pages, it.has_parts)).collect();
    let (weapon, clothes) =
        (ScrapPages { weapons: true, ..ScrapPages::default() }, ScrapPages { clothes: true, ..ScrapPages::default() });
    assert_eq!(scraps, [(1, weapon, false), (1, clothes, false)]);

    play.command(ItemCommand::Make(1));
    play.command(ItemCommand::Make(0));
    play.command(ItemCommand::Make(0));
    assert_eq!((count(&play, "robe"), count(&play, "sword")), (1, 1), "one is too hard, and then nothing is left");
    play.command(ItemCommand::BreakUp(sword));
    assert_eq!((play.world.supplies.purse.components, count(&play, "sword")), (3, 0));
}

#[test]
fn who_works_at_the_lab_decides_what_is_left() {
    let (mut play, hero) = workshop(0, 2);
    let doctor = play.fighter("doctor", 1.0);
    play.object(doctor).creature_mut().expect("a creature").sheet.skills.set(Skill::TreatInjury, 10);
    play.world.supplies.purse.chemicals = 60;
    let [medpac, stim, sword] = ["medpac", "stim", "sword"].map(|template| play.give(hero, template, 1));
    play.printed(hero, play.the(doctor).call(Action::ShowChemicalUpgradeScreen));
    let view = craft(&play);
    let scraps: Vec<_> = view.scraps.iter().map(|it| (it.item, it.gain)).collect();
    assert_eq!(scraps, [(medpac, 25)], "half of 50, and nothing of page 5");
    assert_eq!((view.recipes.len(), view.recipes[0].cost, view.recipes[0].is_possible), (2, 50, true));
    for item in [medpac, stim, sword] {
        play.command(ItemCommand::BreakUp(item));
    }
    play.command(ItemCommand::Make(0));
    assert_eq!((play.world.supplies.purse.chemicals, count(&play, "medpac")), (35, 1));
    assert_eq!((count(&play, "stim"), count(&play, "sword")), (1, 1));
}

#[test]
fn an_item_with_parts_stays_whole() {
    let (mut play, hero) = workshop(20, 0);
    let [sword, _grip] = ["sword", "u_grip"].map(|template| play.give(hero, template, 1));
    open(&mut play, None);
    upgrade(&mut play, sword, &[Some(0), None, None]);
    let scrap = craft(&play).scraps.into_iter().find(|scrap| scrap.item == sword).expect("it is listed");
    assert!(scrap.has_parts);
    play.command(ItemCommand::BreakUp(sword));
    assert_eq!((count(&play, "sword"), play.world.supplies.purse.components), (1, 0));
}

#[test]
fn a_script_decides_what_can_be_done_at_the_workbench() {
    let (mut play, hero) = workshop(5, 0);
    // The arguments: the item, who works, no making, no changing, and the table.
    let ask = |no_making: i32, no_changing: i32, table: &str| {
        let code = Code::new().string(table).int(no_changing).int(no_making).object(1).object(1);
        code.call_with(Action::ShowUpgradeScreen, 5)
    };
    play.printed(hero, ask(1, 0, ""));
    let view = bench(&play);
    assert_eq!((view.craft, view.only_crafts), (None, false));
    play.command(ItemCommand::Close);
    let own = table("label skill group level align base_skill\n0 armor 0 2 0 0 5");
    play.content.insert(ResId::new(resref("lesson"), ResType::TWO_DA), own);
    play.printed(hero, ask(0, 1, "lesson"));
    let view = bench(&play);
    assert!(view.only_crafts);
    assert_eq!(view.craft.expect("things are made here").recipes.len(), 1);
}

#[test]
fn a_script_shows_a_data_pad() {
    let mut play = Play::with_rules(Game::K2);
    play.uti("notes", MEDPAC, &[]);
    let hero = play.hero();
    let notes = play.give(hero, "notes", 1);
    let show = play.the(notes).call(Action::DisplayDatapad);
    play.printed(hero, show);
    assert!(matches!(visit(&play), Some(VisitView::DataPad(_))));
    play.command(ItemCommand::Close);
    assert_eq!(visit(&play), None);
}

/// The files of the game have none of the parts, so these are made up like everything else.
#[test]
fn the_workshop_of_the_second_game_builds_parts_into_the_swoop() {
    let mut play = Play::with_rules(Game::K2);
    let rows = "template level group desc_strref\n0 **** 0 0 0\n1 s_e_one 1 0 7\n2 s_e_two 2 0 7\n3 s_a_one 1 1 8";
    play.rows("swoopupgrade", rows);
    for part in ["s_e_one", "s_e_two", "s_a_one"] {
        play.uti(part, MEDPAC, &[]);
    }
    let hero = play.hero();
    play.give(hero, "s_e_one", 1);
    play.give(hero, "s_e_two", 2);
    // The row of each part and how many the party has, what is in it, and whether it is dim.
    let offers = |slot: &SwoopSlot| {
        let parts: Vec<_> = slot.parts.iter().map(|part| (part.row, part.item.count)).collect();
        (parts, slot.built_in.map(|part| slot.parts[part].row), slot.is_dim)
    };
    let mut visit_with = |parts: Option<[(u8, bool); 3]>| {
        play.printed(hero, Code::new().call(Action::ShowSwoopUpgradeScreen));
        assert!(play.world.clock.is_paused());
        let Some(VisitView::SwoopWorkshop(workshop)) = visit(&play) else { panic!("no workshop") };
        let parts = parts.map(|parts| parts.map(|(row, is_in)| SwoopFitting { row, is_in }));
        play.command(parts.map_or(ItemCommand::Close, ItemCommand::UpgradeSwoop));
        assert_eq!((visit(&play), play.world.clock.is_paused()), (None, false));
        (offers(&workshop.slots[0]), offers(&workshop.slots[1]), play.world.minigame.swoop)
    };
    let nothing = (0, false);
    let empty = (vec![], None, true);
    // The accelerator isn't there.
    let now = visit_with(Some([(2, true), (3, true), nothing]));
    assert_eq!(now, ((vec![(1, 1), (2, 2)], None, false), empty.clone(), [2, 0, 0]));
    let now = visit_with(Some([(1, true), nothing, nothing]));
    assert_eq!(now, ((vec![(1, 1), (2, 1)], Some(2), false), empty.clone(), [1, 0, 0]));
    // Whoever takes it out has it back, and the swoop is as good as before.
    let now = visit_with(Some([(1, false), nothing, nothing]));
    assert_eq!(now, ((vec![(1, 0), (2, 2)], Some(1), false), empty.clone(), [1, 0, 0]));
    assert_eq!(visit_with(None).0, (vec![(1, 1), (2, 2)], Some(1), false));
}
