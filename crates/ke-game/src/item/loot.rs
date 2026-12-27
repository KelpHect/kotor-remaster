//! Containers, and what the dead leave behind.

use ke_formats::Game;
use ke_formats::objects::Utp;
use ke_frame::ObjectId;
use ke_reflect::Reflect;

use super::inventory::{
    Inventory, Stow, carried, discard_all, hand_over, item, make_credits, set_holder, stow, take_from, take_out,
};
use super::screen::{self, Screen};
use super::signal::Signal;
use super::{base, kind, purse, purse_mut};
use crate::content::Content;
use crate::event::{self, Event, What};
use crate::object::remains::End;
use crate::object::{Kind, Object, ObjectType, Placeable, template};
use crate::party::summary;
use crate::script::Ctx;
use crate::world::World;

/// What is inside of a placeable.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Contents {
    /// The items. Scripts can put some into any placeable, even into one that nobody can open.
    pub items: Inventory,
    /// Whether it is a container that can be opened.
    pub is_container: bool,
    /// Whether somebody is looking into it.
    pub is_open: bool,
    /// Whether it disappears when it is closed and empty. Its script doesn't hear of what is put in or taken out then.
    pub vanishes: bool,
    /// Whether it is the body of a dead creature, and not a bag.
    pub is_corpse: bool,
    /// The creature whose belongings it holds.
    pub owner: ObjectId,
}

impl Contents {
    /// What a template says about them. The items come later.
    pub(crate) fn read(from: &Utp) -> Self {
        Self {
            is_container: from.has_inventory,
            is_open: from.is_open,
            vanishes: from.dies_when_empty,
            is_corpse: from.is_corpse,
            ..Self::default()
        }
    }
}

/// Settles what becomes of items when an object is taken out of the world. The dead and broken leave theirs behind, others
/// take them along, and an item leaves its holder (K1 0x004fece0, 0x00587ba0, 0x0055ee10). The player hears of an item that
/// a script takes from him in this way.
pub(crate) fn let_go(ctx: &mut Ctx<'_>, id: ObjectId, end: End) {
    if ctx.world.supplies.screen == Some(Screen::Container(id)) {
        // What the player looks at is his (K1 0x00587770).
        let leader = ctx.world.party.leader();
        take_all(ctx, id, leader);
    }
    let (world, content) = (&mut *ctx.world, ctx.content);
    let Some(kind) = world.objects.get(id).map(Object::object_type) else { return };
    if kind == ObjectType::Placeable || kind == ObjectType::Creature && world.is_dead(id) {
        leave_remains(world, content, id);
    }
    if kind == ObjectType::Item {
        let holder = holder(world, id);
        if end == End::Script && world.party.contains(holder) {
            summary::note(world, summary::News::ItemLost);
        }
        if world.objects.contains(holder) && !take_from(world, content, holder, id) {
            take_out(world, holder, id);
            set_holder(world, id, ObjectId::INVALID, true, None);
        }
    } else {
        discard_all(world, id);
    }
}

/// A creature or container leaves behind what is in it, in a bag that appears half a second later (K1 0x004ce220). Gives
/// back the bag. Without anything there is none, unless the creature is of a kind that becomes a container itself.
pub(crate) fn leave_remains(world: &mut World, content: &Content, who: ObjectId) -> Option<ObjectId> {
    let object = world.objects.get(who)?;
    let mut is_corpse = false;
    let look = if let Some(creature) = object.creature() {
        let by_appearance = || {
            let table = content.table("appearance")?;
            table.int(usize::try_from(creature.appearance).ok()?, table.column("body_bag"))
        };
        // Its template can name a row, but the original looks there for the appearance of the bag first.
        let own = creature.goods.body_bag;
        let row = if own == 0 { by_appearance().unwrap_or(0) } else { own.into() };
        is_corpse = bag(content, row, "corpse").is_some_and(|corpse| corpse != 0);
        let has_money = purse(world, who).is_some_and(|purse| purse.credits != 0);
        if !is_corpse && !has_money && left_items(world, content, who).is_empty() {
            return None;
        }
        bag(content, own.into(), "appearance").or_else(|| bag(content, by_appearance().unwrap_or(0), "appearance"))
    } else {
        let contents = &object.placeable()?.contents;
        if !contents.is_container || contents.items.is_empty() {
            return None;
        }
        bag(content, 0, "appearance")
    };
    let is_creature = object.creature().is_some();
    let (place, direction) = (object.position(), object.orientation);
    // The original keeps only the lowest byte of the appearance.
    let appearance = look.unwrap_or(3) as u8 as i32;
    let bearing = template::angle(direction);
    let part = Placeable { appearance, bearing, usable: true, ..Placeable::default() };
    let mut remains = Object::new(Kind::Placeable(Box::new(part)), "Body Bag").at(place);
    remains.orientation = direction;
    remains.faction = 1;
    (remains.hit_points, remains.max_hit_points) = (15, 15);
    remains.plot = !is_corpse;
    let remains = world.add(remains);
    let items = left_items(world, content, who);
    for id in &items {
        hand_over(world, content, *id, holder(world, *id), remains, true);
    }
    let money = purse_mut(world, who).map(|purse| std::mem::take(&mut purse.credits)).filter(|money| *money != 0);
    if let Some(money) = money.and_then(|money| make_credits(world, content, money)) {
        hand_over(world, content, money, ObjectId::INVALID, remains, true);
    }
    let contents = &mut world.objects.get_mut(remains)?.placeable_mut()?.contents;
    contents.is_container = !is_corpse || !contents.items.is_empty();
    (contents.vanishes, contents.is_corpse) = (!is_corpse, is_corpse);
    contents.owner = if is_creature { who } else { ObjectId::INVALID };
    let due = world.clock.now() + 500;
    let what = What::Signal(event::Signal::Item(Signal::Appears));
    world.events.post(Event { due, caller: who, target: remains, what });
    Some(remains)
}

/// A number about a kind of bag.
fn bag(content: &Content, row: i32, column: &str) -> Option<i32> {
    let bags = content.table("bodybag")?;
    bags.int(usize::try_from(row).ok()?, bags.column(column))
}

/// What of the things of a creature stays with its body: first what it wears, then what it carries (K1 0x00588690). Of a
/// container it is everything. The natural weapons of a creature never stay.
fn left_items(world: &World, content: &Content, who: ObjectId) -> Vec<ObjectId> {
    let Some(object) = world.objects.get(who) else { return Vec::new() };
    let places = if content.game() == Game::K1 { 14 } else { 16 };
    let worn = object.creature().into_iter().flat_map(|creature| creature.goods.worn.iter());
    let worn = worn.filter(|(slot, _)| (*slot as usize) < places).map(|(_, id)| id);
    let is_left = |id: &ObjectId| object.creature().is_none() || item(world, *id).is_some_and(|item| item.droppable);
    let carried = carried(world, who).map(Inventory::items).unwrap_or_default();
    worn.chain(carried.iter().copied()).filter(is_left).collect()
}

fn holder(world: &World, id: ObjectId) -> ObjectId {
    item(world, id).map_or(ObjectId::INVALID, |item| item.holder)
}

/// The switch of a data pad that the player has read already.
const WAS_READ: i32 = 94;

/// Gives everything in a container to somebody, the last item first, and closes it (K1 0x00587560). In K2 the player then
/// reads the data pad that came last, unless he has read it before (K2 0x005f5770).
pub(super) fn take_all(ctx: &mut Ctx<'_>, container: ObjectId, by: ObjectId) {
    let items = carried(ctx.world, container).map(|items| items.items().to_vec()).unwrap_or_default();
    let mut pad = None;
    for id in items.into_iter().rev() {
        let is_news = ctx.content.game() == Game::K2 && begins_to_read(ctx.world, ctx.content, container, id);
        let kept = take(ctx.world, ctx.content, container, by, id);
        if is_news {
            pad = kept;
        }
    }
    screen::close(ctx, container, by);
    if let Some(pad) = pad {
        screen::open_station(ctx, Screen::DataPad(pad));
    }
}

/// Whether the player should read an item now: a data pad that is new to him. From now on it isn't. What lies in one certain
/// locker is never shown to him.
fn begins_to_read(world: &mut World, content: &Content, container: ObjectId, id: ObjectId) -> bool {
    let is_pad =
        item(world, id).and_then(|item| base(content, item)).is_some_and(|base| base.item_type == kind::DATA_PAD);
    let is_silent = world
        .objects
        .get(container)
        .is_some_and(|object| object.tag().as_bytes().eq_ignore_ascii_case(b"lockertsfinv"));
    is_pad && mark_read(world, id) && !is_silent
}

/// Notes that the player has read a data pad. Says whether that is new.
pub(super) fn mark_read(world: &mut World, pad: ObjectId) -> bool {
    let Some(pad) = world.objects.get_mut(pad) else { return false };
    let is_new = pad.locals.switch(WAS_READ) == 0;
    pad.locals.set_switch(WAS_READ, true);
    is_new
}

/// Gives one item in a container to somebody, and says which one he has now, since it may join others. The container hears of
/// it.
pub(super) fn take(
    world: &mut World,
    content: &Content,
    container: ObjectId,
    by: ObjectId,
    id: ObjectId,
) -> Option<ObjectId> {
    if !take_out(world, container, id) {
        return None;
    }
    let how = Stow { stacks: true, tells: true, is_new: true };
    let kept = stow(world, content, by, id, how)?;
    set_holder(world, kept, by, true, None);
    Some(kept)
}
