//! The screens on which the player deals with items: containers and shops, and what he asks for there.

use ke_formats::Game;
use ke_frame::{ItemCommand, ObjectId, SoundEvent};
use ke_reflect::Reflect;
use ke_rules::{Slot, Station};

use super::craft::{self, Craft};
use super::inventory::{carried, item_mut};
use super::task::{self, Order, When};
use super::{bench, loot, store, swoop, usage, wear};
use crate::area;
use crate::combat::{self, Assault};
use crate::content::Content;
use crate::event::Signal;
use crate::object::{Noise, Object, Touch};
use crate::party;
use crate::placeable::Pose;
use crate::power;
use crate::script::Ctx;
use crate::task::Task;
use crate::world::World;

/// What the player has before him.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "ItemScreen")]
pub enum Screen {
    /// The inside of a container.
    Container(ObjectId),
    /// A shop.
    Store(ObjectId),
    /// A workbench.
    Workbench(Workbench),
    /// K2: a lab.
    Lab(Craft),
    /// K2: a data pad, which a script lets the player read.
    DataPad(ObjectId),
    /// K2: the workshop for the swoop.
    SwoopWorkshop,
}

/// A workbench, as a script has opened it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Workbench {
    /// The only item that can be changed here, when the script names one.
    pub item: Option<ObjectId>,
    /// Whether items can be changed here. Scripts of K2 can forbid it.
    pub upgrades: bool,
    /// K2: what can be made here, unless a script forbids it.
    pub craft: Option<Craft>,
}

impl Screen {
    /// Where things can be made.
    fn craft(self) -> Option<(Station, Craft)> {
        match self {
            Self::Workbench(open) => Some((Station::Workbench, open.craft?)),
            Self::Lab(craft) => Some((Station::Lab, craft)),
            Self::Container(_) | Self::Store(_) | Self::DataPad(_) | Self::SwoopWorkshop => None,
        }
    }
}

/// K2: the leader takes the weapons of its other pair into its hands, in a fight after what it has to do already (0x00547bb0).
pub(crate) fn switch_weapons(ctx: &mut Ctx<'_>) {
    let leader = ctx.world.party.leader();
    if ctx.content.game() == Game::K1 || ctx.world.area.restricted {
        return;
    }
    if power::is_free(ctx.world, leader) {
        crate::task::clear(ctx.world, leader);
    }
    if ctx.world.objects.get(leader).is_some_and(|object| object.tasks.waiting().next().is_some()) {
        combat::enlist(ctx, leader, Task::Item(Order::SwitchWeapons));
    } else {
        task::add(ctx.world, leader, Order::SwitchWeapons);
    }
}

/// Rows of `guisounds.2da`. K2 also plays them for what is made and broken up.
const BOUGHT: u8 = 9;
const SOLD: u8 = 11;

fn touch(world: &mut World, object: ObjectId, by: ObjectId, touch: Touch) {
    world.events.signal(world.clock.now(), by, object, Signal::Touched(touch));
}

/// Shows a screen to the player. The time stands still meanwhile, but what the player does there and what the scripts say
/// about it goes on (K1 0x0062d4b0, 0x0062e310).
fn show(world: &mut World, screen: Screen) {
    world.supplies.screen = Some(screen);
    world.clock.set_paused(true);
}

fn hide(world: &mut World) {
    if let Some(Screen::Workbench(_)) = world.supplies.screen.take() {
        party::send_back(world);
    }
    world.clock.set_paused(false);
}

fn set_pose(ctx: &mut Ctx<'_>, container: ObjectId, pose: Pose, noise: Noise) {
    let Some(object) = ctx.world.objects.get_mut(container) else { return };
    let place = object.position();
    if let Some(placeable) = object.placeable_mut().filter(|placeable| placeable.pose != pose) {
        placeable.pose = pose;
        noise.play(ctx.content, "placeables", placeable.appearance, place, ctx.output);
    }
}

/// Somebody looks into a container (K1 0x00587420). Only the creature that the player controls sees a screen. In K2 the
/// container doesn't even open for others (K2 0x005f5590).
pub fn open(ctx: &mut Ctx<'_>, container: ObjectId, by: ObjectId) {
    let is_player = ctx.world.party.leader() == by;
    let contents =
        ctx.world.objects.get_mut(container).and_then(Object::placeable_mut).map(|thing| &mut thing.contents);
    let Some(contents) = contents.filter(|contents| contents.is_container && !contents.is_open) else { return };
    if !is_player && ctx.content.game() == Game::K2 {
        return;
    }
    contents.is_open = true;
    if is_player {
        show(ctx.world, Screen::Container(container));
    }
    touch(ctx.world, container, by, Touch::Opened);
    set_pose(ctx, container, Pose::Open, Noise::Opened);
}

/// Somebody closes a container. One that was only there for its contents disappears when it is empty (K1 0x00587560).
pub fn close(ctx: &mut Ctx<'_>, container: ObjectId, by: ObjectId) {
    if ctx.world.supplies.screen == Some(Screen::Container(container)) {
        hide(ctx.world);
    }
    let contents =
        ctx.world.objects.get_mut(container).and_then(Object::placeable_mut).map(|thing| &mut thing.contents);
    let Some(contents) = contents.filter(|contents| contents.is_open) else { return };
    contents.is_open = false;
    let is_done = contents.is_container && contents.vanishes && contents.items.is_empty();
    touch(ctx.world, container, by, Touch::Closed);
    set_pose(ctx, container, Pose::Closed, Noise::Closed);
    if is_done {
        if let Some(placeable) = ctx.world.objects.get_mut(container).and_then(Object::placeable_mut) {
            placeable.usable = false;
        }
        area::destroy_later(ctx.world, container, 0);
    }
}

/// Shows a shop to the player. Its script hears of it, whoever the customer is (K1 0x00540300).
pub(super) fn open_store(ctx: &mut Ctx<'_>, store: ObjectId) {
    if ctx.world.supplies.screen.is_none() {
        show(ctx.world, Screen::Store(store));
    }
    let customer = ctx.world.party.leader();
    touch(ctx.world, store, customer, Touch::Opened);
}

/// Shows a workbench or a lab to the player, or a data pad. Nothing happens while something else is before him (K1
/// 0x0062e760, K2 0x007cd7e0, 0x007cdaa0, 0x0069c020).
pub(super) fn open_station(ctx: &mut Ctx<'_>, screen: Screen) {
    if ctx.world.supplies.screen.is_some() {
        return;
    }
    if let Screen::Workbench(Workbench { upgrades: true, .. }) = screen {
        bench::gather(ctx.world, ctx.content.game());
    }
    show(ctx.world, screen);
}

/// Does what the player asks for.
pub(crate) fn obey(ctx: &mut Ctx<'_>, command: &ItemCommand) {
    let (leader, screen) = (ctx.world.party.leader(), ctx.world.supplies.screen);
    let (world, content) = (&mut *ctx.world, ctx.content);
    match (command.clone(), screen) {
        (ItemCommand::Upgrade { item, parts }, Some(Screen::Workbench(open @ Workbench { upgrades: true, .. }))) => {
            if open.item.is_none_or(|only| only == item) {
                bench::assemble(world, content, item, &parts);
            }
            if open.item.is_some() {
                hide(world);
            }
        }
        (ItemCommand::UpgradeSwoop(parts), Some(Screen::SwoopWorkshop)) => {
            swoop::build(world, content, parts);
            hide(world);
        }
        (ItemCommand::Make(row), Some(open)) => {
            if open.craft().is_some_and(|(station, craft)| craft::build(world, content, station, &craft, row)) {
                ctx.output.sounds.push(SoundEvent::Interface(BOUGHT));
            }
        }
        (ItemCommand::BreakUp(item), Some(open)) => {
            if open.craft().is_some_and(|(station, craft)| craft::break_up(world, content, station, &craft, item)) {
                ctx.output.sounds.push(SoundEvent::Interface(SOLD));
            }
        }
        (ItemCommand::PutOn { creature, item, slot }, _) if world.party.contains(creature) => {
            put_on(ctx, creature, item, slot);
        }
        (ItemCommand::TakeOff { creature, item }, _) if world.party.contains(creature) => {
            first(ctx, creature, |world, content| task::take_off(world, content, creature, item, When::AtOnce));
        }
        // K2 0x0077da50, 0x00547bb0.
        (ItemCommand::SwitchWeapons(creature), _)
            if content.game() == Game::K2 && world.party.contains(creature) && !world.area.restricted =>
        {
            combat::clear_orders(world, creature);
            task::add(world, creature, Order::SwitchWeapons);
        }
        (ItemCommand::Take(item), Some(Screen::Container(container))) => {
            loot::take(ctx.world, ctx.content, container, leader, item);
        }
        (ItemCommand::TakeAll, Some(Screen::Container(container))) => {
            loot::take_all(ctx.world, ctx.content, container, leader);
            close(ctx, container, leader);
        }
        (ItemCommand::PutIn { item, count }, Some(Screen::Container(container))) => {
            let is_ours = carried(ctx.world, leader).is_some_and(|items| items.contains(item));
            // Nothing that the story needs is on offer (K1 0x006b8410).
            if is_ours && ctx.world.objects.get(item).is_some_and(|item| !item.plot) {
                task::add(ctx.world, leader, Order::Give { item, to: container, count: Some(count) });
            }
        }
        (ItemCommand::Buy(item), Some(Screen::Store(store))) => {
            if store::buy(ctx.world, ctx.content, store, item) {
                ctx.output.sounds.push(SoundEvent::Interface(BOUGHT));
            }
        }
        (ItemCommand::Sell(item), Some(Screen::Store(store))) => {
            if store::sell(ctx.world, ctx.content, store, item) {
                ctx.output.sounds.push(SoundEvent::Interface(SOLD));
            }
        }
        (ItemCommand::Close, Some(Screen::Container(container))) => close(ctx, container, leader),
        (ItemCommand::Close, Some(_)) => hide(ctx.world),
        (ItemCommand::Use(item), _) => usage::use_now(ctx, item),
        (ItemCommand::See(item), _) => {
            if let Some(item) = item_mut(ctx.world, item) {
                item.is_new = false;
            }
        }
        _ => {}
    }
}

/// Somebody puts an item on, and does that before everything else: he forgets what he was to do, but goes on with his fight
/// after that (K1 0x006b5760).
fn put_on(ctx: &mut Ctx<'_>, creature: ObjectId, item: ObjectId, slot: Option<u8>) {
    let fits = |slot: &Slot| wear::fit(ctx.world, ctx.content, creature, item, *slot).is_ok();
    let slot = match slot {
        Some(slot) => Slot::from_number(slot.into()),
        None => Slot::ALL.into_iter().find(fits),
    };
    if let Some(slot) = slot {
        first(ctx, creature, |world, content| task::put_on(world, content, creature, item, slot, When::AtOnce));
    }
}

fn first(ctx: &mut Ctx<'_>, creature: ObjectId, order: impl FnOnce(&mut World, &Content)) {
    let opponent = combat::clear_orders(ctx.world, creature);
    order(ctx.world, ctx.content);
    if let Some(opponent) = opponent {
        combat::order_attack(ctx, creature, Assault::on(opponent));
    }
}
