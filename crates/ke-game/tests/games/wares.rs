//! Items in the modules of both games, with the player's own files.

use crate::common;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use crate::common::{Code, Play, begin, install, load, resref};
use ke_formats::{Install, ResId, ResRef, ResType};
use ke_frame::{Command, ItemCommand, ObjectId, PlayerAction, VisitView};
use ke_game::item::{self, Screen, Workbench, store};
use ke_game::object::{Object, ObjectType};
use ke_game::{Output, view};
use ke_script::{Action, Fault};

/// The player has just come to a module.
fn visit(install: &Install, name: &str) -> Play {
    let content = load(install, name);
    Play { world: begin(&content, name), content, output: Output::recording() }
}

fn steps(play: &mut Play, count: usize) {
    (0..count).for_each(|_| drop(play.step()));
}

/// Every item is in one place, and knows it.
fn check_items(play: &Play, module: &str) {
    let mut places: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
    let world = &play.world;
    let holders = [ObjectType::Creature, ObjectType::Placeable, ObjectType::Store];
    for owner in holders.into_iter().flat_map(|kind| world.objects.of_type(kind)) {
        let id = owner.id();
        let own = owner.creature().map(|creature| {
            let worn = creature.goods.worn.iter().map(|(_, item)| item);
            worn.chain(creature.goods.carried.items().iter().copied()).collect::<Vec<_>>()
        });
        for item in own.unwrap_or_else(|| item::belongings(world, id).collect()) {
            places.entry(item).or_default().push(id);
        }
    }
    for item in world.supplies.items.items() {
        places.entry(*item).or_default().push(world.party.player);
    }
    for (item, owners) in &places {
        let holder = world.objects.get(*item).and_then(Object::item).map(|item| item.holder);
        assert_eq!((owners.len(), holder), (1, Some(owners[0])), "an item of {module}");
    }
    for object in world.objects.of_type(ObjectType::Item) {
        let is_placed = world.objects.placed().contains(&object.id());
        assert!(is_placed || places.contains_key(&object.id()), "{} is nowhere in {module}", object.tag());
    }
}

/// Plays every module for a while. No script may fail, apart from actions that nobody has written yet, and no item may get
/// lost.
fn play_all(install: &Install) {
    const STEPS: usize = 300;
    let mut slowest = (0.0, String::new());
    let mut most = (0, String::new());
    for name in install.modules().expect("the modules") {
        let name = name.to_string();
        let mut play = visit(install, &name);
        steps(&mut play, 60);
        let start = Instant::now();
        for _ in 0..STEPS {
            play.step();
            for error in &play.output.failed {
                assert!(matches!(error.fault, Fault::Refused(_)), "{name}: {error}");
            }
        }
        let millis = start.elapsed().as_secs_f64() * 1000.0 / STEPS as f64;
        check_items(&play, &name);
        let items = play.world.objects.of_type(ObjectType::Item).count();
        if millis > slowest.0 {
            slowest = (millis, name.clone());
        }
        if items > most.0 {
            most = (items, name);
        }
    }
    println!(
        "the slowest is {} with {:.3} ms for a step, most items has {} with {}",
        slowest.1, slowest.0, most.1, most.0
    );
}

/// Puts everything on the workbench that can be changed, and looks at it. Its models, textures and parts are there.
fn look_at_all(install: &Install, module: &str, count: usize) {
    let mut play = visit(install, module);
    let player = play.world.party.player;
    let ids = install.every_resource().expect("whole archives").into_iter().map(|resource| resource.id());
    let templates: BTreeSet<ResRef> = ids.filter(|id| id.kind == ResType::UTI).map(|id| id.name).collect();
    for template in &templates {
        let code = Code::new().int(1).object(0).string(template.as_str()).call(Action::CreateItemOnObject);
        play.script("giving", code.end());
        play.run("giving", player);
    }
    play.world.supplies.screen = Some(Screen::Workbench(Workbench { item: None, upgrades: true, craft: None }));
    let time = |play: &Play| {
        let start = Instant::now();
        let seen = view(&play.world, &play.content, &play.output).visit;
        (seen, start.elapsed())
    };
    let (seen, with_bench) = time(&play);
    play.world.supplies.screen = None;
    let (_, without) = time(&play);
    let items = play.world.supplies.items.items().len();
    println!(
        "{} templates give {items} items, seen in {with_bench:?}, and without the bench in {without:?}",
        templates.len()
    );
    let Some(VisitView::Workbench(bench)) = seen.as_deref() else { panic!("no workbench") };
    let is_there =
        |name: ResRef, kinds: &[ResType]| kinds.iter().any(|kind| install.find(ResId::new(name, *kind)).is_some());
    for item in &bench.items {
        let has_texture = item.texture.is_none_or(|texture| is_there(texture, &[ResType::TPC, ResType::TGA]));
        assert!(is_there(item.model, &[ResType::MDL]) && has_texture, "{item:?}");
        assert!(item.slots.iter().all(|slot| !slot.parts.is_empty()), "there are parts for every place: {item:?}");
    }
    assert_eq!(bench.items.len(), count);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn no_item_gets_lost_in_the_first_game() {
    play_all(&install("KOTOR_INSTALL"));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn no_item_gets_lost_in_the_second_game() {
    play_all(&install("KOTOR2_INSTALL"));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_workbench_knows_all_items_of_the_first_game() {
    look_at_all(&install("KOTOR_INSTALL"), "danm13", 50);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_workbench_knows_all_items_of_the_second_game() {
    look_at_all(&install("KOTOR2_INSTALL"), "003ebo", 154);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_party_trades_on_taris() {
    let mut play = visit(&install("KOTOR_INSTALL"), "tar_m02ac");
    steps(&mut play, 30);
    assert_eq!(play.world.objects.of_type(ObjectType::Store).count(), 7);
    let is_it = |shop: &&Object| shop.template == resref("keblastore");
    let shop = play.world.objects.of_type(ObjectType::Store).find(is_it).expect("it is in the module").id();
    let part = play.world.objects.get(shop).and_then(Object::store).expect("a shop").clone();
    // The template lists 41, but equal ones form stacks.
    assert_eq!((part.goods.items().len(), part.sells, part.buys), (30, true, true));
    let cost = |play: &Play, id: ObjectId| item::cost(&play.world, play.world.objects.get(id).expect("there"));
    let costs: Vec<i32> = part.goods.items().iter().map(|id| cost(&play, *id)).collect();
    assert!(costs.is_sorted_by(|a, b| a >= b), "the dearest comes first: {costs:?}");

    let player = play.world.party.player;
    let can_run_out = |id: &ObjectId| !play.world.objects.get(*id).expect("there").item().expect("an item").endless;
    let id = part.goods.items().iter().copied().find(can_run_out).expect("something that can run out");
    let price = store::price(&play.world, shop, id);
    assert_eq!(price, (part.mark_up * cost(&play, id) / 100) as u32);
    item::purse_mut(&mut play.world, player).expect("a purse").credits = price as i32 + 1;
    play.world.supplies.screen = Some(Screen::Store(shop));
    let count = play.world.supplies.items.items().len();
    play.command(ItemCommand::Buy(id));
    assert_eq!(item::purse(&play.world, player).expect("a purse").credits, 1);
    assert_eq!(play.world.supplies.items.items().len(), count + 1);
    play.command(ItemCommand::Sell(*play.world.supplies.items.items().last().expect("the new one")));
    play.command(ItemCommand::Close);
    assert_eq!(play.world.supplies.items.items().len(), count);
    check_items(&play, "tar_m02ac");
}

/// Uses real items with their real scripts: medicine on oneself, and a grenade on somebody some way off.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn medicine_heals_and_a_grenade_explodes() {
    let mut play = visit(&install("KOTOR_INSTALL"), "tar_m02ac");
    steps(&mut play, 60);
    let player = play.world.party.player;
    let give = |play: &mut Play, template: &str| {
        let code = Code::new().int(2).object(0).string(template).call(Action::CreateItemOnObject);
        play.script("giving", code.end());
        play.run("giving", player);
        item::find_template(&play.world, player, resref(template)).expect("the player has it")
    };
    let medpac = give(&mut play, "g_i_medeqpmnt01");
    play.object(player).creature_mut().expect("a creature").sheet = common::goods::fighter();
    (play.object(player).hit_points, play.object(player).max_hit_points) = (1, 30);
    play.command(ItemCommand::Use(medpac));
    steps(&mut play, 2);
    assert!(play.object(player).hit_points > 1 && play.output.failed.is_empty(), "{:?}", play.output.failed);
    assert_eq!(item::count_of(&play.world, player, resref("g_i_medeqpmnt01")), 1);

    let grenade = give(&mut play, "g_w_fraggren01");
    let from = play.object(player).position();
    let victims = play.world.objects.of_type(ObjectType::Creature).filter(|victim| victim.id() != player);
    let victim = victims.min_by(|a, b| a.position().distance(from).total_cmp(&b.position().distance(from)));
    let victim = victim.expect("somebody is there").id();
    play.step_with(vec![Command::Act { action: PlayerAction::Item(grenade), target: victim }]);
    let explodes = |play: &mut Play| play.step().iter().any(|(script, _)| script == "k_sup_grenade");
    assert!((0..1200).any(|_| explodes(&mut play)));
    assert_eq!(item::count_of(&play.world, player, resref("g_w_fraggren01")), 1);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_party_empties_a_box_on_dantooine() {
    let mut play = visit(&install("KOTOR_INSTALL"), "danm13");
    steps(&mut play, 30);
    let is_full = |object: &&Object| {
        let contents = object.placeable().map(|placeable| &placeable.contents);
        contents.is_some_and(|contents| contents.is_container && !contents.items.is_empty())
    };
    let chest = play.world.objects.of_type(ObjectType::Placeable).find(is_full).expect("a full box").id();
    let count = item::belongings(&play.world, chest).count();
    play.world.supplies.screen = Some(Screen::Container(chest));
    let before = play.world.supplies.items.items().len();
    play.command(ItemCommand::TakeAll);
    let taken = play.world.supplies.items.items().len() - before;
    assert!(taken > 0 && taken <= count, "{taken} of {count}: some may form stacks");
    assert_eq!(item::belongings(&play.world, chest).count(), 0);
    check_items(&play, "danm13");
}
