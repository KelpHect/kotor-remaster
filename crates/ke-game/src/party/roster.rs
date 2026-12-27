//! Who can come along, who is in the world, and who travels with the player.

use std::collections::BTreeMap;
use std::sync::Arc;

use ke_formats::objects::Utc;
use ke_formats::{Game, ResId, ResRef, ResType};
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::{Action, Location, Text};

use super::alignment::{UNKNOWN, follow_player};
use super::{MOST, Party, known, lead, puppets, stealth};
use crate::area::{self, Arrival};
use crate::combat;
use crate::content::Content;
use crate::effect;
use crate::faction;
use crate::growth;
use crate::item::{self, Furnish};
use crate::module::{self, Stage};
use crate::movement::{self, Line, Order};
use crate::object::{Object, Objects, template};
use crate::script::{Ctx, Table};
use crate::task::Task;
use crate::turn::Level;
use crate::world::World;

/// Somebody who can come along.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Companion {
    /// Whether the player has met it and it is on the player's side.
    pub available: bool,
    /// Whether the player can choose it, a number of scripts. 0 means no.
    pub selectable: u8,
    /// The creature, while it is in the world. It stays named here when something else than a script takes it out.
    pub object: ObjectId,
    /// What it is when it comes into the world the next time. A change that nobody stored since then is lost.
    pub stored: Option<Stored>,
    /// K2: what the player means to it, from 0 to 100, or -1 when nothing has asked for that yet.
    pub influence: i32,
}

impl Companion {
    /// Whether the player can choose it.
    pub fn can_be_chosen(&self) -> bool {
        self.available && self.selectable != 0
    }
}

impl Default for Companion {
    fn default() -> Self {
        Self { available: false, selectable: 1, object: ObjectId::INVALID, stored: None, influence: UNKNOWN }
    }
}

/// A creature that isn't in the world, with everything that it carries.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Stored {
    /// The creature.
    pub creature: Box<Object>,
    /// Its items.
    pub items: Vec<Object>,
}

impl Stored {
    /// A copy of a creature of the world, with what it wears and carries itself (K1 0x00500610).
    pub(crate) fn of(objects: &Objects, id: ObjectId) -> Option<Self> {
        let creature = objects.get(id)?;
        let items = own_items(creature).filter_map(|item| objects.get(item)).cloned().collect();
        creature.creature()?;
        Some(Self { creature: Box::new(creature.clone()), items })
    }

    /// Takes a creature out of the world to keep it.
    pub(crate) fn take(world: &mut World, id: ObjectId) -> Option<Self> {
        let stored = Self::of(&world.objects, id);
        take_out(world, id);
        stored
    }

    /// Makes the creature again. It and its items are new objects, which nothing from before knows (K1 0x005026d0).
    pub(super) fn make(&self, world: &mut World) -> ObjectId {
        let mut creature = Object::clone(&self.creature);
        module::start_anew(&mut creature, &mut world.random.turns);
        creature.tasks.clear();
        creature.animation.hurry();
        let id = world.add(creature);
        effect::come_along(world, id);
        let mut numbers = BTreeMap::new();
        for item in &self.items {
            let mut item = item.clone();
            let before = item.id();
            if let Some(part) = item.item_mut() {
                part.holder = id;
            }
            numbers.insert(before, world.add(item));
        }
        if let Some(part) = world.objects.get_mut(id).and_then(Object::creature_mut) {
            part.goods.renumber(|before| numbers.get(&before).copied().unwrap_or_default());
            part.routine.senses.forget(|_| true);
        }
        id
    }
}

/// The items that belong to a creature alone. What a member of the party carries belongs to all of them.
fn own_items(creature: &Object) -> impl Iterator<Item = ObjectId> {
    let goods = creature.creature().map(|creature| &creature.goods);
    let worn = goods.into_iter().flat_map(|goods| goods.worn.iter().map(|(_, item)| item));
    worn.chain(goods.into_iter().flat_map(|goods| goods.carried.items().iter().copied()))
}

/// Keeps what a companion is now for the next time that it comes into the world (K1 0x00563e80).
pub(super) fn store(world: &mut World, companion: u8) {
    let entry = &mut world.party.companions[usize::from(companion)];
    if let Some(stored) = Stored::of(&world.objects, entry.object) {
        entry.stored = Some(stored);
    }
}

/// Keeps what a creature is now, whoever it is. It forgets what it was about to do (K2 0x005f8130, 0x005f8520).
pub(super) fn store_by_order(world: &mut World, id: ObjectId) -> Option<Stored> {
    world.objects.get_mut(id)?.tasks.clear();
    Stored::of(&world.objects, id)
}

/// Takes a creature and everything it carries out of the world at once.
pub(super) fn take_out(world: &mut World, id: ObjectId) -> Option<Object> {
    area::leave(world, id);
    let items: Vec<ObjectId> = world.objects.get(id).into_iter().flat_map(own_items).collect();
    for item in items {
        world.turns.remove(item);
        world.objects.remove(item);
    }
    world.turns.remove(id);
    world.objects.remove(id)
}

/// The same, but it fades from the picture.
pub(super) fn fade_out(world: &mut World, id: ObjectId) -> bool {
    let Some(gone) = take_out(world, id) else { return false };
    world.ghosts.fade(gone, world.clock.now());
    true
}

/// Takes a companion who doesn't travel along out of the world (K1 0x00563810).
pub(super) fn dismiss(world: &mut World, companion: u8) -> bool {
    if world.party.joined.contains(&companion) {
        return false;
    }
    let id = std::mem::take(&mut world.party.companions[usize::from(companion)].object);
    fade_out(world, id)
}

/// Makes a creature somebody who can come along: a copy of it is kept, on the side of the player. What it carries goes to the
/// party (K1 0x00564300).
fn make_available(world: &mut World, content: &Content, companion: u8, id: ObjectId) -> bool {
    let is_creature = world.objects.get(id).is_some_and(|object| object.creature().is_some());
    if !is_creature || world.party.companions[usize::from(companion)].available {
        return false;
    }
    item::join_party(world, content, id);
    growth::welcome(world, content, companion, id);
    take_side(world, id);
    if content.game() == Game::K2 {
        follow_player(world, content, id);
    }
    let entry = &mut world.party.companions[usize::from(companion)];
    entry.available = true;
    entry.stored = Stored::of(&world.objects, id);
    true
}

/// Puts a creature into the faction of the player's character.
fn take_side(world: &mut World, id: ObjectId) {
    if let Some(player) = world.objects.get(world.party.player) {
        faction::join(world, id, player.faction);
    }
}

/// The same with a creature that nobody ever sees (K1 0x005645f0).
fn make_available_from_template(world: &mut World, content: &Content, companion: u8, name: ResRef) -> bool {
    let Some(from) = content.get::<Utc>(ResId::new(name, ResType::UTC)) else { return false };
    let Some(mut object) = template::creature(from, content, &mut world.random.turns) else { return false };
    object.template = name;
    let id = world.add(object);
    from.furnish(world, content, id);
    let done = make_available(world, content, companion, id);
    take_out(world, id);
    done
}

/// The same for a story that began long ago: the companion has the levels that the player has seen it take.
pub(crate) fn meet(world: &mut World, content: &Content, companion: u8, name: ResRef) -> bool {
    let done = make_available_from_template(world, content, companion, name);
    let id = bring(world, companion);
    growth::level_up_by_itself(world, content, id);
    store(world, companion);
    take_out(world, id);
    world.party.companions[usize::from(companion)].object = ObjectId::INVALID;
    done
}

/// The creature of a companion who is available. When none is in the world, it is made from what was stored, and gets up if
/// it had fallen (K1 0x00564700).
pub(super) fn bring(world: &mut World, companion: u8) -> ObjectId {
    let entry = &mut world.party.companions[usize::from(companion)];
    if entry.object.is_valid() || !entry.available {
        return if entry.available { entry.object } else { ObjectId::INVALID };
    }
    let Some(stored) = entry.stored.take() else { return ObjectId::INVALID };
    let id = stored.make(world);
    combat::resurrect(world, id, 0);
    let entry = &mut world.party.companions[usize::from(companion)];
    (entry.object, entry.stored) = (id, Some(stored));
    id
}

/// Brings the companions into the world whose things the player deals with, without letting them enter the area.
pub(crate) fn bring_all(world: &mut World, is_wanted: impl Fn(&Companion) -> bool) {
    for companion in 0..world.party.companions.len() as u8 {
        if is_wanted(&world.party.companions[usize::from(companion)]) {
            bring(world, companion);
        }
    }
}

/// Stores the companions again who were brought for that.
pub(crate) fn send_back(world: &mut World) {
    for companion in 0..world.party.companions.len() as u8 {
        let id = world.party.companions[usize::from(companion)].object;
        if world.objects.contains(id) && !world.objects.placed().contains(&id) {
            store(world, companion);
            take_out(world, id);
            world.party.companions[usize::from(companion)].object = ObjectId::INVALID;
        }
    }
}

/// Brings a companion into the area, at a place or where it was last. It forgets what it was about to do, and catches up on
/// the experience that it missed (K1 0x00565130, K2 0x005fd480).
pub(super) fn spawn(world: &mut World, content: &Content, companion: u8, place: Option<Location>) -> ObjectId {
    let id = bring(world, companion);
    if content.game() == Game::K2 {
        take_side(world, id);
    }
    let Some(object) = world.objects.get_mut(id) else { return id };
    object.tasks.clear();
    let place = place.unwrap_or(Location { position: object.position(), orientation: object.orientation });
    object.orientation = place.orientation;
    let position = movement::safe_place(world, content, id, place.position, 20.0, Line::Free);
    world.objects.set_position(id, position.unwrap_or(place.position));
    area::enter(world, id, Arrival::Quiet);
    growth::catch_up(world, content, companion, id);
    if content.game() == Game::K2 {
        follow_player(world, content, id);
    }
    id
}

/// Lets a creature travel along as a companion. There is room for two (K1 0x00565620, K2 0x005f8d80).
pub(crate) fn add_member(world: &mut World, content: &Content, companion: u8, id: ObjectId) -> bool {
    let Party { joined, companions, played, .. } = &world.party;
    let is_other = |(other, number): (&Companion, u8)| number != companion && other.object == id;
    if content.game() == Game::K1 && played.is_some()
        || joined.len() >= MOST
        || joined.contains(&companion)
        || !companions[usize::from(companion)].available
        || world.objects.get(id).and_then(Object::creature).is_none()
        || companions.iter().zip(0..).any(is_other)
    {
        return false;
    }
    // Who hides goes on alone.
    if joined.is_empty() && stealth::is_hidden(world, world.party.leader()) {
        world.party.solo = true;
    }
    item::join_party(world, content, id);
    world.party.companions[usize::from(companion)].object = id;
    world.party.joined.push(companion);
    enlist(world, content, id);
    if content.game() == Game::K2 {
        follow_player(world, content, id);
        puppets::come_with(world, content, id);
    }
    true
}

/// Puts a creature behind the others of the party, and lets it follow the leader (K1 0x004fdb20, 0x006364c0).
pub(super) fn enlist(world: &mut World, content: &Content, id: ObjectId) {
    world.party.join(id);
    let leads = world.party.leader() == id;
    lead::set_range(world, content, id, if leads { lead::LEADER_RANGE } else { lead::MEMBER_RANGE });
    // While a module opens, nobody follows yet: the player's side doesn't know the party before it is there.
    if !leads && world.module.stage != Stage::Opening {
        follow_leader(world, id);
    }
    world.turns.set(id, Level::Party);
}

/// Lets a member of the party follow whoever leads (K1 0x006364c0).
pub(super) fn follow_leader(world: &mut World, id: ObjectId) {
    if let Some(object) = world.objects.get_mut(id) {
        object.tasks.push(Task::Move(Order::FollowLeader));
    }
}

/// Lets a companion go. All effects on it end, whether it travels along or not. When it led, the player's character leads
/// (K1 0x00565560, 0x00541c00, K2 0x005f8b00).
pub(crate) fn remove_member(ctx: &mut Ctx<'_>, companion: u8) -> bool {
    let (party, game) = (&ctx.world.party, ctx.content.game());
    let Companion { available, object: id, .. } = party.companions[usize::from(companion)];
    if party.joined.is_empty() || !available || game == Game::K1 && party.played.is_some() {
        return false;
    }
    effect::clear(ctx, id);
    if game == Game::K2 {
        puppets::leave_with(ctx, id);
        store(ctx.world, companion);
    }
    let world = &mut *ctx.world;
    let Some(place) = world.party.joined.iter().position(|joined| *joined == companion) else { return false };
    world.party.joined.remove(place);
    if world.party.joined.is_empty() {
        world.party.solo = false;
    }
    if !world.objects.contains(id) {
        return true;
    }
    world.turns.set(id, Level::Alert);
    if world.party.leader() == id {
        super::lead_own(ctx);
    }
    ctx.world.party.leave(id);
    true
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::AddAvailableNPCByObject, |ctx: &mut Ctx<'_>, number: i32, creature: ObjectId| {
        known(ctx, number).is_some_and(|companion| make_available(ctx.world, ctx.content, companion, creature))
    });
    table.add(Action::AddAvailableNPCByTemplate, |ctx: &mut Ctx<'_>, number: i32, template: Text| {
        let name = ResRef::from_bytes(template.as_bytes()).filter(|name| !name.is_empty());
        let (Some(companion), Some(name)) = (known(ctx, number), name) else { return false };
        make_available_from_template(ctx.world, ctx.content, companion, name)
    });
    // It stays in the party, if it is there.
    table.add(Action::RemoveAvailableNPC, |ctx: &mut Ctx<'_>, number: i32| {
        available(ctx, number).is_some_and(|companion| std::mem::take(&mut companion.available))
    });
    table.add(Action::IsAvailableCreature, |ctx: &mut Ctx<'_>, number: i32| available(ctx, number).is_some());
    table.add(Action::SpawnAvailableNPC, spawn_available_npc);
    table.add(Action::AddPartyMember, |ctx: &mut Ctx<'_>, number: i32, creature: ObjectId| {
        known(ctx, number).is_some_and(|companion| add_member(ctx.world, ctx.content, companion, creature))
    });
    table.add(Action::RemovePartyMember, |ctx: &mut Ctx<'_>, number: i32| {
        known(ctx, number).is_some_and(|companion| remove_member(ctx, companion))
    });
    table.add(Action::IsNPCPartyMember, |ctx: &mut Ctx<'_>, number: i32| {
        known(ctx, number).is_some_and(|companion| ctx.world.party.joined.contains(&companion))
    });
    table.add(Action::SaveNPCState, |ctx: &mut Ctx<'_>, number: i32| {
        if let Some(companion) = known(ctx, number) {
            store(ctx.world, companion);
        }
    });
    table.k2(Action::SaveNPCByObject, |ctx: &mut Ctx<'_>, number: i32, creature: ObjectId| {
        if let (Some(companion), Some(stored)) = (known(ctx, number), store_by_order(ctx.world, creature)) {
            ctx.world.party.companions[usize::from(companion)].stored = Some(stored);
        }
    });
    // K2 0x0069b840.
    table.k2(Action::RemoveNPCFromPartyToBase, |ctx: &mut Ctx<'_>, number: i32| {
        known(ctx, number).is_some_and(|companion| {
            remove_member(ctx, companion);
            dismiss(ctx.world, companion)
        })
    });
    table.k2(Action::RebuildPartyTable, |ctx: &mut Ctx<'_>| find_all_by_tag(ctx.world));
    // Nobody checks what the object is (K1 0x005636f0).
    table.add(Action::SetAvailableNPCId, |ctx: &mut Ctx<'_>, number: i32, creature: ObjectId| {
        if let Some(companion) = available(ctx, number) {
            companion.object = creature;
        }
    });
    table.add(Action::GetNPCSelectability, |ctx: &mut Ctx<'_>, number: i32| {
        available(ctx, number).map_or(255, |companion| i32::from(companion.selectable))
    });
    table.add(Action::SetNPCSelectability, |ctx: &mut Ctx<'_>, number: i32, selectable: i32| {
        if let Some(companion) = available(ctx, number) {
            companion.selectable = selectable as u8;
        }
    });
}

/// Those who stand in the module are the companions with their tags again, if they are available (K2 0x0069c460).
fn find_all_by_tag(world: &mut World) {
    const TAGS: [&[u8]; 12] = [
        b"atton",
        b"baodur",
        b"mand",
        b"g0t0",
        b"handmaiden",
        b"hk47",
        b"kreia",
        b"mira",
        b"t3m4",
        b"visasmarr",
        b"hanharr",
        b"disciple",
    ];
    for (tag, companion) in TAGS.iter().zip(&mut world.party.companions) {
        if let (true, Some(id)) = (companion.available, world.objects.by_tag(tag).first()) {
            companion.object = *id;
        }
    }
    let remote = &mut world.party.puppets[0];
    if let (true, Some(id)) = (remote.available, world.objects.by_tag(b"remote").first()) {
        remote.object = *id;
    }
}

/// The companion with this number, if it is available.
fn available<'a>(ctx: &'a mut Ctx<'_>, number: i32) -> Option<&'a mut Companion> {
    let companion = known(ctx, number)?;
    Some(&mut ctx.world.party.companions[usize::from(companion)]).filter(|companion| companion.available)
}

fn spawn_available_npc(ctx: &mut Ctx<'_>, number: i32, place: Arc<Location>) -> ObjectId {
    let Some(companion) = known(ctx, number) else { return ObjectId::INVALID };
    spawn(ctx.world, ctx.content, companion, Some(*place))
}
