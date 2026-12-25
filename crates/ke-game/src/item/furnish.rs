//! What objects have according to their templates.

use ke_formats::objects::{HeldItem, Source, Utc, Utd, Ute, Uti, Utm, Utp, Uts, Utt};
use ke_frame::ObjectId;
use ke_rules::{Grip, Slot};

use super::inventory::{Stow, discard, hand_over, item_mut, make, set_holder, stow};
use super::{Purse, cost, purse_mut, store, wear};
use crate::content::{Content, Template};
use crate::world::World;

/// A template of something that can have items.
///
/// Whoever makes an object of it calls this after `World::add` and before `area::enter`: the module hears of the items
/// before it hears of their owner, as in the original.
pub(crate) trait Furnish: Template {
    /// Makes the items that belong to the object `id`.
    fn furnish(&self, _world: &mut World, _content: &Content, _id: ObjectId) {}

    /// The numbers that these items have in a saved game, in the order in which they are made.
    fn numbers(&self) -> Vec<u32> {
        Vec::new()
    }
}

impl Furnish for Utd {}
impl Furnish for Ute {}
impl Furnish for Uti {}
impl Furnish for Uts {}
impl Furnish for Utt {}

impl Furnish for Utc {
    /// K1 0x004ffda0, K2 0x00573950. What it can't wear it carries.
    fn furnish(&self, world: &mut World, content: &Content, id: ObjectId) {
        if let Some(purse) = purse_mut(world, id) {
            let (components, chemicals) = (self.k2.components, self.k2.chemicals);
            *purse = Purse { credits: self.gold as i32, components: components as i32, chemicals: chemicals as i32 };
        }
        for held in &self.equipment {
            let Some(item) = held_item(world, content, held) else { continue };
            set_holder(world, item, id, true, None);
            let slot = Slot::from_mask(held.slot);
            let grip = slot.and_then(|slot| wear::fit(world, content, id, item, slot).ok());
            let place = grip.map(|grip| match grip {
                Grip::Free(slot) | Grip::Swaps(slot) => slot,
                Grip::SwapsBoth => Slot::RightWeapon,
            });
            match place {
                Some(slot) => {
                    // Of two items for one place the original loses the first.
                    if let Some(lost) = worn(world, id, slot) {
                        wear::undress(world, content, id, lost);
                        discard(world, lost);
                    }
                    wear::dress(world, content, id, item, slot);
                }
                None => {
                    if slot == Some(Slot::Body)
                        && let Some(creature) = world.objects.get_mut(id).and_then(|object| object.creature_mut())
                    {
                        creature.goods.needs_clothes = true;
                    }
                    stow(world, content, id, item, Stow { stacks: true, tells: false, is_new: false });
                }
            }
        }
        for held in &self.inventory {
            let Some(item) = held_item(world, content, held) else { continue };
            let how = Stow { stacks: false, tells: false, is_new: true };
            if let Some(kept) = stow(world, content, id, item, how) {
                set_holder(world, kept, id, true, None);
            }
        }
    }

    fn numbers(&self) -> Vec<u32> {
        self.equipment.iter().chain(&self.inventory).map(|held| held.object).collect()
    }
}

impl Furnish for Utp {
    /// K1 0x00585670.
    fn furnish(&self, world: &mut World, content: &Content, id: ObjectId) {
        for held in &self.inventory {
            if let Some(item) = make(world, content, &held.item) {
                hand_over(world, content, item, ObjectId::INVALID, id, true);
            }
        }
    }

    fn numbers(&self) -> Vec<u32> {
        self.inventory.iter().map(|held| held.object).collect()
    }
}

impl Furnish for Utm {
    /// The dearest item comes first, and those of the same price in the order of the template (K1 0x005c7180).
    fn furnish(&self, world: &mut World, content: &Content, id: ObjectId) {
        let mut stock: Vec<(i32, ObjectId)> = Vec::new();
        for entry in &self.items {
            let Some(item) = make(world, content, &entry.item) else { continue };
            if let Some(item) = item_mut(world, item) {
                item.endless = entry.is_infinite;
            }
            let price = world.objects.get(item).map_or(0, |item| cost(world, item));
            let place = stock.partition_point(|(other, _)| *other >= price);
            stock.insert(place, (price, item));
        }
        for (_, item) in stock.into_iter().rev() {
            if let Some(kept) = store::shelve(world, content, id, item) {
                set_holder(world, kept, id, true, None);
            }
        }
    }

    fn numbers(&self) -> Vec<u32> {
        self.items.iter().map(|entry| entry.object).collect()
    }
}

/// Gives the party what a saved game says that it has together, in the same order (K1 0x00565d20). Its player's character
/// has to be there already.
pub(crate) fn supply(world: &mut World, content: &Content, items: &[HeldItem]) {
    for held in items {
        let Some(id) = held_item(world, content, held) else { continue };
        set_holder(world, id, world.party.player, false, None);
        let last = world.supplies.items.items().len();
        world.supplies.items.insert(last, id);
    }
}

fn worn(world: &World, who: ObjectId, slot: Slot) -> Option<ObjectId> {
    world.objects.get(who)?.creature()?.goods.worn.get(slot)
}

/// An item that somebody has. His template says whether it stays behind when he dies.
fn held_item(world: &mut World, content: &Content, held: &HeldItem) -> Option<ObjectId> {
    let item = make(world, content, &held.item)?;
    if let Source::Template(_) = held.item {
        item_mut(world, item)?.droppable = held.droppable;
    }
    Some(item)
}
