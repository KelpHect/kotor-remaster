//! Fights: what they do to creatures and things, death, and lying on the ground until it is over.
//!
//! Everybody who causes damage, heals, kills or brings back to life goes through `harm.rs`.

mod harm;

use ke_frame::ObjectId;
use ke_reflect::Reflect;

pub(crate) use harm::recover;
pub use harm::{Cause, Harm, Hurt, Recovery, blame, damage, heal, is_down, is_out, kill, resurrect};

use crate::object::Hook;
use crate::script::Ctx;

/// What fights keep for the whole game, beside what each creature keeps.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "CombatField")]
pub struct Field {
    /// How hard fights are: the row in `difficultyopt.2da`. It only changes how much damage the party takes.
    pub difficulty: u8,
    /// When members of the party get up who lie on the ground.
    pub recovery: Recovery,
    /// Whether the whole party lies on the ground, which ends the game.
    pub is_lost: bool,
    /// The member of the party that fell last.
    pub fallen: ObjectId,
}

impl Default for Field {
    fn default() -> Self {
        Self { difficulty: 1, recovery: Recovery::default(), is_lost: false, fallen: ObjectId::INVALID }
    }
}

/// What an object hears of in a fight.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "CombatNews")]
pub enum News {
    /// It is hurt. Bolts and mines take a while to get there.
    Hurt(Hurt),
    /// A door or a placeable has lost hit points. Creatures run their script at once instead.
    Damaged,
    /// A door or a placeable is broken.
    Broken,
    /// The module hears that a member of the party has fallen.
    MemberFell(ObjectId),
}

/// An object hears of something in a fight.
pub(crate) fn hear(ctx: &mut Ctx<'_>, from: ObjectId, id: ObjectId, news: News) {
    match news {
        News::Hurt(hurt) => damage(ctx, id, from, &hurt),
        News::Damaged => {
            ctx.run_hook(id, Hook::Damaged);
        }
        News::Broken => {
            ctx.run_hook(id, Hook::Death);
        }
        News::MemberFell(member) => {
            ctx.world.combat.fallen = member;
            ctx.run_hook(id, Hook::PlayerDeath);
        }
    }
}
