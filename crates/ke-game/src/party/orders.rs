//! What the player asks for on the pages about the party.

use ke_frame::PartyCommand;

use super::choice;
use crate::object::Object;
use crate::script::Ctx;
use crate::{growth, journal};

/// Does what the player asks for.
pub(crate) fn obey(ctx: &mut Ctx<'_>, command: &PartyCommand) {
    match command {
        PartyCommand::Choose(wanted) => choice::choose(ctx, wanted),
        PartyCommand::Keep => choice::keep(ctx),
        PartyCommand::SetStyle { creature, style } => {
            if let Some(creature) = ctx.world.objects.get_mut(*creature).and_then(Object::creature_mut) {
                creature.membership.style = *style;
            }
        }
        PartyCommand::LevelUp(creature) => growth::level_up_by_itself(ctx.world, ctx.content, *creature),
        PartyCommand::SetAutoLevelUp(by_themselves) => {
            ctx.world.party.auto_level_up = *by_themselves;
            // Those who can do it at once (K1 0x00563b90).
            for companion in ctx.world.party.joined.clone() {
                let id = ctx.world.party.companions[usize::from(companion)].object;
                if *by_themselves {
                    growth::level_up_by_itself(ctx.world, ctx.content, id);
                }
            }
        }
        PartyCommand::SortQuests { ended, order } => journal::sort(ctx.world, ctx.content, *ended, *order),
        PartyCommand::ReadQuest(tag) => journal::mark_read(ctx.world, tag),
    }
}
