//! The screens on which the player deals with items: containers and shops, and what he asks for there.

use ke_formats::Game;
use ke_frame::{ItemCommand, ObjectId, SoundEvent};
use ke_reflect::Reflect;
use ke_rules::Slot;

use super::inventory::{carried, item_mut};
use super::task::{self, Order};
use super::{loot, store, wear};
use crate::area;
use crate::event::Signal;
use crate::object::{Noise, Object, Touch};
use crate::placeable::Pose;
use crate::script::Ctx;
use crate::world::World;

/// What the player has before him.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "ItemScreen")]
pub enum Screen {
    /// The inside of a container.
    Container(ObjectId),
    /// A shop.
    Store(ObjectId),
}

/// Rows of `guisounds.2da`.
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
    world.supplies.screen = None;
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

/// Does what the player asks for.
pub(crate) fn obey(ctx: &mut Ctx<'_>, command: ItemCommand) {
    let (leader, screen) = (ctx.world.party.leader(), ctx.world.supplies.screen);
    match (command, screen) {
        (ItemCommand::PutOn { creature, item, slot }, _) => put_on(ctx, creature, item, slot),
        (ItemCommand::TakeOff { creature, item }, _) => {
            if ctx.world.party.contains(creature) {
                task::take_off(ctx.world, creature, item);
            }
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
        (ItemCommand::Close, Some(Screen::Store(_))) => hide(ctx.world),
        (ItemCommand::See(item), _) => {
            if let Some(item) = item_mut(ctx.world, item) {
                item.is_new = false;
            }
        }
        _ => {}
    }
}

/// The screen puts items on as a script does (K1 0x006b5760), and knows the place.
fn put_on(ctx: &mut Ctx<'_>, creature: ObjectId, item: ObjectId, slot: Option<u8>) {
    if !ctx.world.party.contains(creature) {
        return;
    }
    let fits = |slot: &Slot| wear::fit(ctx.world, ctx.content, creature, item, *slot).is_ok();
    let slot = match slot {
        Some(slot) => Slot::from_number(slot.into()),
        None => Slot::ALL.into_iter().find(fits),
    };
    if let Some(slot) = slot {
        task::put_on(ctx.world, creature, item, slot);
    }
}
