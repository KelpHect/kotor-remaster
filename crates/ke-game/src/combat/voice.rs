//! What creatures call out in a fight.

use ke_frame::{Maker, ObjectId, Role, SoundEvent, Voice};

use crate::object::Object;
use crate::script::Ctx;

/// What a creature calls out: an entry of its sound set, from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Call {
    /// It dies (K1 0x004e0ac0).
    Death = 15,
    /// It has hit somebody badly (K1 0x005bb440).
    CriticalHit = 16,
    /// It has laid a mine (K1 0x00519e30).
    LaysMine = 18,
    /// It hides (K1 0x00613930).
    Hides = 21,
    /// It begins to pick a lock (K1 0x0057d9d0).
    Unlocks = 22,
    /// The lock was too hard.
    FailsToUnlock = 23,
    /// The lock is open.
    HasUnlocked = 24,
}

/// One of the five battle cries of a creature, which are the first entries of a sound set (K1 0x004ec8e0).
pub(super) fn battle_cry(ctx: &mut Ctx<'_>, id: ObjectId) {
    let cry = ctx.world.random.combat.below(5);
    play(ctx, id, cry as u8);
}

/// Lets a creature call something.
pub(crate) fn call(ctx: &mut Ctx<'_>, id: ObjectId, what: Call) {
    play(ctx, id, what as u8);
}

/// Not everybody has a voice.
fn play(ctx: &mut Ctx<'_>, id: ObjectId, entry: u8) {
    let world = &*ctx.world;
    let Some(object) = world.objects.get(id) else { return };
    let Some(creature) = object.creature() else { return };
    let Some(set) = creature.sound_set else { return };
    let role = if world.party.leader() == id {
        Role::Controlled
    } else if world.party.contains(id) {
        Role::Companion
    } else {
        Role::Other
    };
    let maker = Maker { role, size: ctx.content.bodies().body(creature.appearance).size };
    ctx.output.sounds.push(SoundEvent::Voice(Voice {
        speaker: id,
        place: Object::position(object),
        set,
        entry,
        maker,
    }));
}
