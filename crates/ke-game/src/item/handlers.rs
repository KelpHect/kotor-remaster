//! The script actions about items and money.

use std::sync::Arc;

use ke_formats::objects::Source;
use ke_formats::{Game, ResId, ResRef, ResType};
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_rules::{Hand, Slot};
use ke_script::{Action, Event, Location, Text};

use super::inventory::{carried, carried_mut, hand_over, item, item_mut, make, make_credits, most_in_stack};
use super::task::{self, Order, When};
use super::{
    Coin, Craft, Item, News, Screen, Workbench, base, choice, cost, kind, loot, purse, purse_mut, screen, store, wear,
};
use crate::area::{self, Arrival};
use crate::content::Content;
use crate::movement::{Gait, Walk};
use crate::object::{Object, ObjectType};
use crate::party::summary::{News as Gain, note};
use crate::script::{Ctx, Table};
use crate::task::Task;
use crate::world::World;

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetItemPossessor, |ctx: &mut Ctx<'_>, id: ObjectId| of(ctx, id).map(|item| item.holder));
    table.add(Action::GetItemPossessedBy, |ctx: &mut Ctx<'_>, who: ObjectId, tag: Text| {
        super::find(ctx.world, who, tag.as_bytes())
    });
    table.add(Action::CreateItemOnObject, create_item_on_object);
    table.add(Action::ActionEquipItem, action_equip_item);
    table.add(Action::ActionUnequipItem, |ctx: &mut Ctx<'_>, item: ObjectId, _: bool| {
        task::take_off(ctx.world, ctx.content, ctx.caller(), item, When::InRound);
    });
    table.add(Action::ActionPickUpItem, |ctx: &mut Ctx<'_>, item: ObjectId| {
        add(ctx, item, Order::PickUp { item, has_stooped: false });
    });
    table.add(Action::ActionPutDownItem, |ctx: &mut Ctx<'_>, item: ObjectId| {
        let place = ctx.world.objects.get(ctx.caller()).map(Object::position).unwrap_or_default();
        add(ctx, item, Order::PutDown { item, place, has_stooped: false });
    });
    table.add(Action::ActionGiveItem, action_give_item);
    table.add(Action::ActionTakeItem, action_take_item);
    table.add(Action::GiveItem, give_item);
    table.add(Action::GetItemInSlot, |ctx: &mut Ctx<'_>, slot: i32, who: ObjectId| {
        let creature = ctx.world.objects.get(who)?.creature()?;
        creature.goods.worn.get(Slot::from_number(slot)?)
    });
    table.add(Action::GetFirstItemInInventory, |ctx: &mut Ctx<'_>, who: ObjectId| next_item(ctx, who, true));
    table.add(Action::GetNextItemInInventory, |ctx: &mut Ctx<'_>, who: ObjectId| next_item(ctx, who, false));
    table.add(Action::GetHasInventory, get_has_inventory);

    table.add(Action::GetItemStackSize, |ctx: &mut Ctx<'_>, id: ObjectId| of(ctx, id).map_or(0, |item| item.count));
    table.add(Action::GetNumStackedItems, |ctx: &mut Ctx<'_>, id: ObjectId| of(ctx, id).map_or(-1, |item| item.count));
    table.add(Action::SetItemStackSize, set_item_stack_size);
    // Anything but an item has a type that no item has (K1 0x005369b0).
    table.add(Action::GetBaseItemType, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).map_or(256, |item| i32::from(item.base.0))
    });
    table.add(Action::GetWeaponRanged, |ctx: &mut Ctx<'_>, id: ObjectId| {
        of(ctx, id).and_then(|item| base(ctx.content, item)).is_some_and(|base| base.is_ranged)
    });
    // The original has forgotten to look whether it is identified (K1 0x00539310).
    table.add(Action::GetIdentified, |ctx: &mut Ctx<'_>, id: ObjectId| of(ctx, id).is_some());
    table.add(Action::SetIdentified, |ctx: &mut Ctx<'_>, id: ObjectId, identified: bool| {
        if let Some(item) = item_mut(ctx.world, id) {
            item.identified = identified;
        }
    });
    table.add(Action::SetItemNonEquippable, |ctx: &mut Ctx<'_>, id: ObjectId, forbidden: bool| {
        if let Some(item) = item_mut(ctx.world, id) {
            item.forbidden = forbidden;
        }
    });
    table.add(Action::GetItemHasItemProperty, get_item_has_item_property);
    table.add(Action::GetItemACValue, |ctx: &mut Ctx<'_>, id: ObjectId| {
        // Also what upgrades would bring that aren't built in (K1 0x0053a130).
        of(ctx, id).map_or(0, |item| wear::armor_value(ctx.content, item, item.properties.iter()))
    });

    table.add(Action::GetGoldPieceValue, get_gold_piece_value);
    table.add(Action::ChangeItemCost, change_item_cost);
    table.add(Action::GetGold, |ctx: &mut Ctx<'_>, who: ObjectId| count_coins(ctx, who, Coin::Credits));
    table.add(Action::GiveGoldToCreature, give_gold_to_creature);
    table.add(Action::TakeGoldFromCreature, take_gold_from_creature);
    // The names promise components, but the original runs the handlers for money (K2 0x0067de50, 0x0067df50).
    table.k2(Action::GetItemComponent, |ctx: &mut Ctx<'_>, who: ObjectId| count_coins(ctx, who, Coin::Credits));
    table.k2(Action::GetItemComponentPieceValue, get_gold_piece_value);
    table.k2(Action::GetChemicals, |ctx: &mut Ctx<'_>, who: ObjectId| count_coins(ctx, who, Coin::Chemicals));
    // K2 0x0067e100.
    table.k2(Action::GetChemicalPieceValue, |ctx: &mut Ctx<'_>, item: ObjectId| get_gold_piece_value(ctx, item) / 20);

    table.add(Action::ActionEquipMostDamagingMelee, |ctx: &mut Ctx<'_>, target: ObjectId, off_hand: bool| {
        let hand = if off_hand { Hand::Off } else { Hand::Main };
        choice::take_melee_weapon(ctx.world, ctx.content, ctx.caller(), hand, target);
    });
    table.add(Action::ActionEquipMostDamagingRanged, |ctx: &mut Ctx<'_>, target: ObjectId| {
        let who = ctx.caller();
        if !choice::take_gun(ctx.world, ctx.content, who, target) {
            choice::take_melee_weapon(ctx.world, ctx.content, who, Hand::Main, target);
        }
    });
    table.add(Action::ActionEquipMostEffectiveArmor, |ctx: &mut Ctx<'_>| {
        choice::put_on_armor(ctx.world, ctx.content, ctx.caller());
    });
    table.add(Action::GetIsWeaponEffective, |ctx: &mut Ctx<'_>, target: ObjectId, off_hand: bool| {
        let hand = if off_hand { Hand::Off } else { Hand::Main };
        choice::can_hurt(ctx.world, ctx.content, ctx.caller(), hand, target)
    });
    table.k2(Action::ActionSwitchWeapons, |ctx: &mut Ctx<'_>| {
        if let Some(object) = ctx.world.objects.get_mut(ctx.caller()).filter(|object| object.commandable) {
            object.tasks.push(Task::Item(Order::SwitchWeapons));
        }
    });

    table.add(Action::OpenStore, open_store);
    table.k1(Action::ShowUpgradeScreen, |ctx: &mut Ctx<'_>, item: ObjectId| {
        show_workbench(ctx, item, Workbench { item: None, upgrades: true, craft: None });
    });
    table.k2(Action::ShowUpgradeScreen, show_upgrade_screen);
    table.k2(Action::ShowChemicalUpgradeScreen, |ctx: &mut Ctx<'_>, worker: ObjectId| {
        let craft = Craft { worker: worker_or_player(ctx, worker), table: None };
        screen::open_station(ctx, Screen::Lab(craft));
    });
    table.k2(Action::ShowSwoopUpgradeScreen, |ctx: &mut Ctx<'_>| screen::open_station(ctx, Screen::SwoopWorkshop));
    table.k2(Action::DisplayDatapad, |ctx: &mut Ctx<'_>, item: ObjectId| {
        if of(ctx, item).is_some() {
            loot::mark_read(ctx.world, item);
            screen::open_station(ctx, Screen::DataPad(item));
        }
    });
    table.add(Action::CreateItemOnFloor, create_item_on_floor);
    table.add(Action::EventActivateItem, event_activate_item);
    table.add(Action::GetItemActivated, |ctx: &mut Ctx<'_>| news(ctx).activated);
    table.add(Action::GetItemActivator, |ctx: &mut Ctx<'_>| news(ctx).activator);
    table.add(Action::GetItemActivatedTarget, |ctx: &mut Ctx<'_>| news(ctx).target);
    table.add(Action::GetItemActivatedTargetLocation, get_item_activated_target_location);
    table.add(Action::GetModuleItemAcquired, |ctx: &mut Ctx<'_>| news(ctx).acquired);
    table.add(Action::GetModuleItemAcquiredFrom, |ctx: &mut Ctx<'_>| news(ctx).acquired_by);
    table.add(Action::GetModuleItemLost, |ctx: &mut Ctx<'_>| news(ctx).lost);
    table.add(Action::GetModuleItemLostBy, |ctx: &mut Ctx<'_>| news(ctx).lost_by);
    table.add(Action::GetLastItemEquipped, |ctx: &mut Ctx<'_>| news(ctx).put_on);
    table.add(Action::GetInventoryDisturbItem, |ctx: &mut Ctx<'_>| {
        ctx.world.objects.get(ctx.caller())?.last.disturbance.map(|change| change.item)
    });
    table.add(Action::GetLastDisturbed, |ctx: &mut Ctx<'_>| {
        ctx.world.objects.get(ctx.caller())?.last.disturbance.map(|change| change.by)
    });
    // 0 added, 1 removed.
    table.add(Action::GetInventoryDisturbType, |ctx: &mut Ctx<'_>| {
        let last = ctx.world.objects.get(ctx.caller()).and_then(|object| object.last.disturbance);
        last.map_or(0, |change| i32::from(!change.was_added))
    });
}

fn of<'a>(ctx: &'a Ctx<'_>, id: ObjectId) -> Option<&'a Item> {
    item(ctx.world, id)
}

fn news(ctx: &Ctx<'_>) -> News {
    ctx.world.module.news
}

/// Adds an order about an item that exists to what the object does that runs the script.
fn add(ctx: &mut Ctx<'_>, item: ObjectId, order: Order) {
    let who = ctx.caller();
    if of(ctx, item).is_some() && ctx.world.objects.get(who).is_some_and(|object| object.creature().is_some()) {
        task::add(ctx.world, who, order);
    }
}

/// Makes some of an item for a creature, a container or a shop (K1 0x0052f570). Gives back the item, or the stack that it
/// joined.
fn create_item_on_object(
    ctx: &mut Ctx<'_>,
    template: Text,
    owner: ObjectId,
    count: i32,
    hides: Option<i32>,
) -> Option<ObjectId> {
    let (world, content) = (&mut *ctx.world, ctx.content);
    let kind = world.objects.get(owner).map(Object::object_type);
    if !matches!(kind, Some(ObjectType::Creature | ObjectType::Placeable | ObjectType::Store)) {
        return None;
    }
    let template = Source::Template(ResRef::from_bytes(template.as_bytes())?);
    let id = make(world, content, &template)?;
    let most = most_in_stack(content, item(world, id)?);
    if count.min(most) < 1 {
        super::inventory::discard(world, id);
        return None;
    }
    let new = item_mut(world, id)?;
    (new.count, new.droppable) = (count.min(most), true);
    if kind == Some(ObjectType::Store) {
        return store::acquire(world, content, owner, id);
    }
    let name = super::name(world, content, id);
    let made = hand_over(world, content, id, ObjectId::INVALID, owner, true);
    // Scripts of K2 can hide it from the player.
    if world.party.contains(owner) && hides.is_none_or(|hides| hides == 0) {
        note(world, Gain::ItemReceived(name));
    }
    made
}

/// Opens a workbench for one item, or for everything when the script names none (K1 0x0062e760).
fn show_workbench(ctx: &mut Ctx<'_>, item: ObjectId, open: Workbench) {
    if !item.is_valid() || of(ctx, item).is_some() {
        screen::open_station(
            ctx,
            Screen::Workbench(Workbench { item: Some(item).filter(|item| item.is_valid()), ..open }),
        );
    }
}

/// K2 0x007cd7e0.
fn show_upgrade_screen(
    ctx: &mut Ctx<'_>,
    item: ObjectId,
    worker: ObjectId,
    no_crafts: bool,
    no_upgrades: bool,
    table: Text,
) {
    let table = ResRef::from_bytes(table.as_bytes()).filter(|name| !name.is_empty());
    let craft = Craft { worker: worker_or_player(ctx, worker), table };
    show_workbench(ctx, item, Workbench { item: None, upgrades: !no_upgrades, craft: (!no_crafts).then_some(craft) });
}

/// Who works at a station: whom the script names, or the player's character (K2 0x008d1020).
fn worker_or_player(ctx: &Ctx<'_>, worker: ObjectId) -> ObjectId {
    let is_creature = ctx.world.objects.get(worker).is_some_and(|object| object.creature().is_some());
    if is_creature { worker } else { ctx.world.party.player }
}

/// K1 0x005355f0.
fn action_equip_item(ctx: &mut Ctx<'_>, item: ObjectId, slot: i32, _instant: bool) {
    let last = if ctx.content.game() == Game::K1 { 17 } else { 19 };
    if of(ctx, item).is_some()
        && let Some(slot) = Slot::from_number(slot).filter(|slot| *slot as i32 <= last)
    {
        task::put_on(ctx.world, ctx.content, ctx.caller(), item, slot, When::InRound);
    }
}

/// Only what one has can be given, but members of the party have everything together (K1 0x0057c870).
fn action_give_item(ctx: &mut Ctx<'_>, item: ObjectId, to: ObjectId) {
    let (who, party) = (ctx.caller(), &ctx.world.party);
    let Some(holder) = of(ctx, item).map(|item| item.holder) else { return };
    if ctx.world.objects.contains(to) && (holder == who || party.contains(holder) && party.contains(who)) {
        task::add(ctx.world, who, Order::Give { item, to, count: None });
    }
}

/// A creature goes to whoever has the item first, and runs when that is more than five metres (K1 0x0057c980).
fn action_take_item(ctx: &mut Ctx<'_>, item: ObjectId, from: ObjectId) {
    let who = ctx.caller();
    let is_own = of(ctx, item).is_none_or(|item| item.holder == who);
    let Some(goal) = ctx.world.objects.get(from).map(Object::position).filter(|_| !is_own) else { return };
    let taker = ctx.world.objects.get_mut(who).filter(|taker| taker.commandable && taker.creature().is_some());
    if let Some(taker) = taker {
        let gait = if taker.position().distance(goal) > 5.0 { Gait::Run } else { Gait::Walk };
        taker.tasks.push(Task::Walk(Walk::to(goal).toward(from).at(gait)));
    }
    task::add(ctx.world, who, Order::Take { item, from });
}

/// Gives an item at once, whoever has it (K1 0x0053e830).
fn give_item(ctx: &mut Ctx<'_>, item: ObjectId, to: ObjectId) {
    let kind = ctx.world.objects.get(to).map(Object::object_type);
    let holder = of(ctx, item).map(|item| item.holder);
    if let (Some(ObjectType::Creature | ObjectType::Placeable), Some(from)) = (kind, holder) {
        hand_over(ctx.world, ctx.content, item, from, to, false);
    }
}

/// The items one after the other. A shop keeps to itself what it has (K1 0x00549b50).
fn next_item(ctx: &mut Ctx<'_>, who: ObjectId, from_start: bool) -> Option<ObjectId> {
    let item = carried_mut(ctx.world, who)?.next(from_start);
    item.filter(|_| ctx.world.objects.get(who).is_some_and(|object| object.store().is_none()))
}

/// K1 0x005392d0.
fn get_has_inventory(ctx: &mut Ctx<'_>, who: ObjectId) -> bool {
    let Some(object) = ctx.world.objects.get(who) else { return false };
    match object.placeable() {
        Some(placeable) => placeable.contents.is_container,
        None => object.creature().is_some() || object.store().is_some(),
    }
}

/// The player hears of it, and in K1 also when the item isn't his (K1 0x00546630).
fn set_item_stack_size(ctx: &mut Ctx<'_>, id: ObjectId, count: i32) {
    let Some(most) = of(ctx, id).map(|item| most_in_stack(ctx.content, item)) else { return };
    let Some(item) = item_mut(ctx.world, id) else { return };
    let (before, holder) = (std::mem::replace(&mut item.count, count.min(most).max(1)), item.holder);
    let now = item.count;
    if now != before && (ctx.content.game() == Game::K1 || ctx.world.party.contains(holder)) {
        let name = super::name(ctx.world, ctx.content, id);
        note(ctx.world, if now > before { Gain::ItemReceived(name) } else { Gain::ItemLost });
    }
}

/// Whether an item has a property, by the row of `itempropdef.2da`. A power counts only once the upgrade is built in that
/// brings it, anything else also before (K1 0x0053a1d0).
fn get_item_has_item_property(ctx: &mut Ctx<'_>, id: ObjectId, property: i32) -> bool {
    let Some(item) = of(ctx, id) else { return false };
    let is_it = |other: &&super::Property| i32::from(other.what.name) == property;
    let is_used = item.active().filter(is_it).any(super::Property::is_used);
    is_used || item.properties.iter().filter(is_it).any(|property| !property.is_used())
}

/// What an item is worth, 0 for anything else (K1 0x005390e0).
fn get_gold_piece_value(ctx: &mut Ctx<'_>, item: ObjectId) -> i32 {
    ctx.world.objects.get(item).map_or(0, |item| cost(ctx.world, item))
}

/// Changes the price of all items of the kind that a template has (K1 0x00547970).
fn change_item_cost(ctx: &mut Ctx<'_>, template: Text, factor: f32) {
    let template = ResRef::from_bytes(template.as_bytes());
    let from = template.and_then(|name| ctx.content.get::<ke_formats::objects::Uti>(ResId::new(name, ResType::UTI)));
    if let Some(from) = from {
        ctx.world.supplies.price_factors.insert(Item::read(from).base, factor);
    }
}

/// How much somebody has. In a container it is the first item with credits, whatever is asked for (K1 0x00539030,
/// K2 0x0067e000).
fn count_coins(ctx: &mut Ctx<'_>, who: ObjectId, coin: Coin) -> i32 {
    if let Some(purse) = purse(ctx.world, who) {
        return purse.get(coin);
    }
    let is_container = ctx.world.objects.get(who).is_some_and(|object| object.placeable().is_some());
    let items = carried(ctx.world, who).filter(|_| is_container).map(|items| items.items()).unwrap_or_default();
    let mut credits = items
        .iter()
        .filter_map(|id| of(ctx, *id))
        .filter(|item| base(ctx.content, item).is_some_and(|base| base.item_type == kind::CREDITS));
    credits.next().map_or(0, |item| item.count)
}

/// K1 0x0053e690.
/// Gives somebody new items of a kind, in as many stacks as it takes, without a word to the player.
pub(crate) fn give(world: &mut World, content: &Content, who: ObjectId, template: ResRef, count: i32) -> bool {
    let mut left = count;
    while left > 0 {
        let Some(id) = make(world, content, &Source::Template(template)) else { return false };
        let Some(most) = item(world, id).map(|item| most_in_stack(content, item).max(1)) else { return false };
        if let Some(item) = item_mut(world, id) {
            item.count = left.min(most);
        }
        left -= most;
        hand_over(world, content, id, ObjectId::INVALID, who, false);
    }
    true
}

/// Gives somebody money without a word to the player.
pub(crate) fn give_credits(world: &mut World, who: ObjectId, amount: i32) {
    if let Some(purse) = purse_mut(world, who) {
        purse.add(Coin::Credits, amount);
    }
}

fn give_gold_to_creature(ctx: &mut Ctx<'_>, creature: ObjectId, amount: i32) {
    if let Some(purse) = purse_mut(ctx.world, creature).filter(|_| amount > 0) {
        purse.add(Coin::Credits, amount);
        if ctx.world.party.contains(creature) {
            note(ctx.world, Gain::Credits(amount));
        }
    }
}

/// The object that runs the script gets it, unless it is to vanish. A container gets it as an item (K1 0x00544970).
fn take_gold_from_creature(ctx: &mut Ctx<'_>, amount: i32, from: ObjectId, vanishes: bool) {
    let caller = ctx.caller();
    let (world, content) = (&mut *ctx.world, ctx.content);
    let Some(kind) = world.objects.get(caller).map(Object::object_type) else { return };
    let Some(purse) = purse_mut(world, from).filter(|_| amount > 0) else { return };
    let amount = amount.min(purse.credits);
    if amount <= 0 {
        return;
    }
    purse.take(Coin::Credits, amount);
    if world.party.contains(from) {
        note(world, Gain::Credits(-amount));
    }
    match kind {
        _ if vanishes => {}
        ObjectType::Creature => {
            if let Some(purse) = purse_mut(world, caller) {
                purse.add(Coin::Credits, amount);
            }
        }
        ObjectType::Placeable => {
            let is_container = world.objects.get(caller).and_then(Object::placeable);
            if is_container.is_some_and(|placeable| placeable.contents.is_container)
                && let Some(credits) = make_credits(world, content, amount)
            {
                hand_over(world, content, credits, ObjectId::INVALID, caller, true);
            }
        }
        _ => {}
    }
}

/// The shop's prices change by some hundredths, at most by 100 (K1 0x00540300).
fn open_store(ctx: &mut Ctx<'_>, store: ObjectId, _customer: ObjectId, bonus_up: i32, bonus_down: i32) {
    if let Some(part) = ctx.world.objects.get_mut(store).and_then(|object| object.store_mut()) {
        (part.bonus_up, part.bonus_down) = (bonus_up.clamp(-100, 100), bonus_down.clamp(-100, 100));
        screen::open_store(ctx, store);
    }
}

/// K1 0x00547f60.
fn create_item_on_floor(ctx: &mut Ctx<'_>, template: Text, place: Arc<Location>, _: i32) -> Option<ObjectId> {
    let template = Source::Template(ResRef::from_bytes(template.as_bytes())?);
    let id = make(ctx.world, ctx.content, &template)?;
    ctx.world.objects.set_position(id, place.position);
    ctx.world.objects.get_mut(id)?.orientation = place.orientation;
    area::enter(ctx.world, id, Arrival::Quiet);
    Some(id)
}

/// The number of the event for a used item among the kinds of events.
pub(crate) const ACTIVATED: u16 = 0x12;

/// The event that the module gets when somebody uses an item (K1 0x00535710). A script sends it with `SignalEvent`.
fn event_activate_item(ctx: &mut Ctx<'_>, item: ObjectId, place: Arc<Location>, target: ObjectId) -> Event {
    let Vec3 { x, y, z } = place.position;
    let area = if ctx.world.objects.placed().contains(&item) { ctx.world.area.object } else { ObjectId::INVALID };
    Event {
        kind: ACTIVATED,
        objects: vec![item, ctx.caller(), area, target],
        floats: vec![x, y, z],
        ..Event::default()
    }
}

/// What the module hears of an event that a script has made with `EventActivateItem`.
pub(crate) fn activated(event: &Arc<Event>) -> Option<super::Signal> {
    let ([item, by, _, target], [x, y, z]) = (event.objects.as_slice(), event.floats.as_slice()) else { return None };
    let place = Vec3::new(*x, *y, *z);
    Some(super::Signal::Activated { item: *item, by: *by, target: *target, place })
}

/// The place looks away from whoever used the item (K1 0x0053f220).
fn get_item_activated_target_location(ctx: &mut Ctx<'_>) -> Location {
    let News { activator, place, .. } = news(ctx);
    let from = ctx.world.objects.get(activator).map(Object::position).filter(|from| *from != place);
    let orientation = from.map_or(Location::default().orientation, |from| (place - from).normalize_or_zero());
    Location { position: place, orientation }
}
