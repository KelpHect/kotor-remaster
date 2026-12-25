//! Script actions that only compute: numbers, dice, strings and texts for the log.

use ke_script::{Action, Text};

use super::{Ctx, Table};

pub(crate) fn register(table: &mut Table) {
    table.add(Action::Random, random);
    table.add(Action::d2, |ctx: &mut Ctx<'_>, count: i32| roll(ctx, count, 2));
    table.add(Action::d3, |ctx: &mut Ctx<'_>, count: i32| roll(ctx, count, 3));
    table.add(Action::d4, |ctx: &mut Ctx<'_>, count: i32| roll(ctx, count, 4));
    table.add(Action::d6, |ctx: &mut Ctx<'_>, count: i32| roll(ctx, count, 6));
    table.add(Action::d8, |ctx: &mut Ctx<'_>, count: i32| roll(ctx, count, 8));
    table.add(Action::d10, |ctx: &mut Ctx<'_>, count: i32| roll(ctx, count, 10));
    table.add(Action::d12, |ctx: &mut Ctx<'_>, count: i32| roll(ctx, count, 12));
    table.add(Action::d20, |ctx: &mut Ctx<'_>, count: i32| roll(ctx, count, 20));
    table.add(Action::d100, |ctx: &mut Ctx<'_>, count: i32| roll(ctx, count, 100));
    table.add(Action::PrintString, print_string);
    table.add(Action::PrintInteger, print_integer);
    table.add(Action::IntToString, int_to_string);
    table.add(Action::IntToFloat, int_to_float);
}

/// From 0 up to the limit without it. A negative limit gives a number that isn't positive (K1 0x005419d0).
fn random(ctx: &mut Ctx<'_>, limit: i32) -> i32 {
    let sign = if limit < 0 { -1 } else { 1 };
    sign * ctx.world.random.scripts.below(limit.saturating_abs())
}

/// The sum of some dice (K1 0x005420b0, 0x00550b60). At least one is rolled, and only the lowest byte of a larger number
/// counts.
fn roll(ctx: &mut Ctx<'_>, count: i32, sides: i32) -> i32 {
    (0..count.max(1) as u8).map(|_| 1 + ctx.world.random.scripts.below(sides)).sum()
}

fn print_string(ctx: &mut Ctx<'_>, text: Text) {
    ctx.output.printed.push(text.to_string());
}

fn print_integer(ctx: &mut Ctx<'_>, number: i32) {
    ctx.output.printed.push(number.to_string());
}

fn int_to_string(_: &mut Ctx<'_>, number: i32) -> Text {
    number.to_string().as_str().into()
}

fn int_to_float(_: &mut Ctx<'_>, number: i32) -> f32 {
    number as f32
}
