//! Script actions that need nothing of the world: numbers, dice, strings and texts for the log.

use ke_script::{Action, Text};

use super::{Ctx, Table};

pub(crate) fn register(table: &mut Table) {
    table.add_calculated();
    table.add(Action::PrintString, print_string);
    table.add(Action::PrintInteger, print_integer);
}

fn print_string(ctx: &mut Ctx<'_>, text: Text) {
    ctx.output.printed.push(text.to_string());
}

fn print_integer(ctx: &mut Ctx<'_>, number: i32) {
    ctx.output.printed.push(number.to_string());
}
