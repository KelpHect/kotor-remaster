//! Items in the modules of both games, with the player's own files.

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use common::resref;
use ke_formats::{Game, Install, ResRef};
use ke_frame::{Command, ItemCommand, ObjectId, StepInput};
use ke_game::area::Destination;
use ke_game::item::{self, Screen, store};
use ke_game::object::{Creature, Kind, Object, ObjectType};
use ke_game::{Content, Output, World, module, step};
use ke_script::Fault;

fn install(variable: &str) -> Install {
    let root = PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| panic!("{variable} isn't set")));
    Install::open(root).expect("an install")
}

/// A world that has just come to a module.
struct Visit {
    world: World,
    content: Content,
    output: Output,
}

impl Visit {
    fn new(install: &Install, name: ResRef) -> Option<Self> {
        let mut resources = install.resources().clone();
        resources.mount_module(name, None).expect("the module");
        let texts = install.talk_table().expect("the texts");
        let content = Content::read(install.game(), Arc::new(texts), &resources).expect("readable files");
        let mut world = World::new(1);
        module::begin(&mut world, &content);
        module::add_player(&mut world, Object::new(Kind::Creature(Box::<Creature>::default()), "player"));
        module::open(&mut world, &content, &Destination::entry(name)).ok()?;
        Some(Self { world, content, output: Output::default() })
    }

    fn step(&mut self, commands: Vec<Command>) {
        step(&mut self.world, &self.content, &StepInput { commands, ..StepInput::default() }, &mut self.output);
    }

    fn command(&mut self, command: ItemCommand) {
        self.step(vec![Command::Item(command)]);
    }

    fn steps(&mut self, count: usize) {
        (0..count).for_each(|_| self.step(Vec::new()));
    }

    fn by_template(&self, kind: ObjectType, template: &str) -> ObjectId {
        let found = self.world.objects.of_type(kind).find(|object| object.template == resref(template));
        found.expect("it is in the module").id()
    }

    /// Every item is in one place, and knows it.
    fn check_items(&self, module: ResRef) {
        let mut places: BTreeMap<ObjectId, Vec<ObjectId>> = BTreeMap::new();
        let world = &self.world;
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
}

/// Plays every module for a while. No script may fail, apart from actions that nobody has written yet, and no item may get
/// lost.
fn play_all(install: &Install, steps: usize) {
    let mut slowest = (0.0, String::new());
    let mut most = (0, String::new());
    for name in install.modules().expect("the modules") {
        let Some(mut visit) = Visit::new(install, name) else {
            println!("{name} has no area");
            continue;
        };
        visit.steps(60);
        let start = Instant::now();
        for _ in 0..steps {
            visit.step(Vec::new());
            for error in &visit.output.failed {
                assert!(matches!(error.fault, Fault::Refused(_)), "{name}: {error}");
            }
        }
        let millis = start.elapsed().as_secs_f64() * 1000.0 / steps as f64;
        visit.check_items(name);
        let items = visit.world.objects.of_type(ObjectType::Item).count();
        if millis > slowest.0 {
            slowest = (millis, name.to_string());
        }
        if items > most.0 {
            most = (items, name.to_string());
        }
    }
    println!(
        "the slowest is {} with {:.3} ms for a step, most items has {} with {}",
        slowest.1, slowest.0, most.1, most.0
    );
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn no_item_gets_lost_in_the_first_game() {
    play_all(&install("KOTOR_INSTALL"), 300);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn no_item_gets_lost_in_the_second_game() {
    play_all(&install("KOTOR2_INSTALL"), 300);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_party_trades_and_searches_on_taris() {
    let install = install("KOTOR_INSTALL");
    assert_eq!(install.game(), Game::K1);
    let mut visit = Visit::new(&install, resref("tar_m02ac")).expect("the module");
    visit.steps(30);
    assert_eq!(visit.world.objects.of_type(ObjectType::Store).count(), 7);
    let shop = visit.by_template(ObjectType::Store, "keblastore");
    let part = visit.world.objects.get(shop).and_then(Object::store).expect("a shop").clone();
    // The template lists 41, but equal ones form stacks.
    assert_eq!((part.goods.items().len(), part.sells, part.buys), (30, true, true));
    let costs: Vec<i32> = part
        .goods
        .items()
        .iter()
        .map(|id| item::cost(&visit.world, visit.world.objects.get(*id).expect("there")))
        .collect();
    assert!(costs.is_sorted_by(|a, b| a >= b), "the dearest comes first: {costs:?}");

    let player = visit.world.party.player;
    let can_run_out = |id: &ObjectId| !visit.world.objects.get(*id).expect("there").item().expect("an item").endless;
    let id = part.goods.items().iter().copied().find(can_run_out).expect("something that can run out");
    let price = store::price(&visit.world, shop, id);
    let cost = item::cost(&visit.world, visit.world.objects.get(id).expect("there"));
    assert_eq!(price, (part.mark_up * cost / 100) as u32);
    item::purse_mut(&mut visit.world, player).expect("a purse").credits = price as i32 + 1;
    visit.world.supplies.screen = Some(Screen::Store(shop));
    let count = visit.world.supplies.items.items().len();
    visit.command(ItemCommand::Buy(id));
    assert_eq!(item::purse(&visit.world, player).expect("a purse").credits, 1);
    assert_eq!(visit.world.supplies.items.items().len(), count + 1);
    visit.command(ItemCommand::Sell(*visit.world.supplies.items.items().last().expect("the new one")));
    visit.command(ItemCommand::Close);
    assert_eq!(visit.world.supplies.items.items().len(), count);
    visit.check_items(resref("tar_m02ac"));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_party_empties_a_box_on_dantooine() {
    let mut visit = Visit::new(&install("KOTOR_INSTALL"), resref("danm13")).expect("the module");
    visit.steps(30);
    let is_full = |object: &&Object| {
        let contents = object.placeable().map(|placeable| &placeable.contents);
        contents.is_some_and(|contents| contents.is_container && !contents.items.is_empty())
    };
    let chest = visit.world.objects.of_type(ObjectType::Placeable).find(is_full).expect("a full box").id();
    let count = item::belongings(&visit.world, chest).count();
    visit.world.supplies.screen = Some(Screen::Container(chest));
    let before = visit.world.supplies.items.items().len();
    visit.command(ItemCommand::TakeAll);
    let taken = visit.world.supplies.items.items().len() - before;
    assert!(taken > 0 && taken <= count, "{taken} of {count}: some may form stacks");
    assert_eq!(item::belongings(&visit.world, chest).count(), 0);
    visit.check_items(resref("danm13"));
}
