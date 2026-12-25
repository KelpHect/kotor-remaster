//! Who hides.

use ke_frame::ObjectId;

use crate::object::Object;
use crate::world::World;

/// Whether a creature hides from others. They can notice it all the same.
pub fn is_hidden(world: &World, id: ObjectId) -> bool {
    world.objects.get(id).and_then(Object::creature).is_some_and(|creature| creature.membership.hidden)
}

/// Ends the hiding of a creature (K1 0x0050ee50).
pub fn end(world: &mut World, id: ObjectId) {
    if let Some(creature) = world.objects.get_mut(id).and_then(Object::creature_mut) {
        creature.membership.hidden = false;
    }
}

/// Ends the hiding of everybody in the party (K1 0x00563c60).
pub fn end_all(world: &mut World) {
    for id in world.party.members().to_vec() {
        end(world, id);
    }
}
