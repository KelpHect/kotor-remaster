//! Script actions that need little or nothing of the world: numbers, dice, strings and texts.

use ke_formats::gff::Gender;
use ke_script::{Action, Text};

use super::{Ctx, Table};

pub(crate) fn register(table: &mut Table) {
    table.add_calculated();
    table.add(Action::PrintString, |ctx: &mut Ctx<'_>, text: Text| ctx.output.printed.push(text.to_string()));
    table.add(Action::PrintInteger, |ctx: &mut Ctx<'_>, number: i32| ctx.output.printed.push(number.to_string()));
    table.add(Action::PrintFloat, |ctx: &mut Ctx<'_>, number: f32, _: i32, _: i32| {
        ctx.output.printed.push(number.to_string());
    });
    table.add(Action::GetStringByStrRef, get_string_by_str_ref);
}

/// A text of the game, in the words for the player's character.
fn get_string_by_str_ref(ctx: &mut Ctx<'_>, number: i32) -> Text {
    let player = ctx.world.objects.get(ctx.world.party.player).and_then(|object| object.creature());
    let gender = if player.is_some_and(|creature| creature.is_female()) { Gender::Female } else { Gender::Male };
    ctx.content.text(number as u32, gender)
}
