use ke_reflect::Reflect;
use ke_script::Action;

use crate::script::{Ctx, Table};

/// What belongs to the whole campaign and to no family.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Campaign {
    /// Whether the party is in this module because a saved game was loaded, and not because it went there
    /// (K1 0x004af050).
    pub is_loaded: bool,
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::GetLoadFromSaveGame, |ctx: &mut Ctx<'_>| ctx.world.campaign.is_loaded);
}
