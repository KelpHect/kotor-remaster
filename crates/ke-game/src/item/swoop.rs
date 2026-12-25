//! K2: the workshop where the party's swoop gets better parts (K2 0x008db630).
//!
//! The parts are items that the party carries. What is built in is no item any more but a row of `swoopupgrade.2da`, and
//! the scripts of the races ask how good that is.

use ke_formats::ResRef;
use ke_frame::{SwoopFitting, SwoopPart, SwoopSlot, SwoopWorkshopView};

use super::bench::{Shelf, give_back, in_stock, spend};
use crate::content::Content;
use crate::world::World;

/// A row of the table.
struct Part {
    template: ResRef,
    /// The place it is for: 0 the engine, 1 the accelerator, 2 the frame.
    slot: i32,
    /// How good it is. The first row is none and has 0.
    level: i32,
    /// The words before that number.
    words: u32,
}

fn parts(content: &Content) -> Vec<Part> {
    let Some(table) = content.table("swoopupgrade") else { return Vec::new() };
    let number = |row, column| table.int(row, table.column(column)).unwrap_or_default();
    let part = |row| Part {
        template: table.text(row, table.column("template")).and_then(ResRef::new).unwrap_or_default(),
        slot: number(row, "group"),
        level: number(row, "level"),
        words: number(row, "desc_strref") as u32,
    };
    // A command names a row with a byte.
    (0..table.rows().min(256)).map(part).collect()
}

/// What the workshop shows (K2 0x008dd520, 0x008dea60).
pub(super) fn view(world: &World, content: &Content) -> SwoopWorkshopView {
    let table = parts(content);
    let shelf = Shelf::new(table.iter().map(|part| part.template));
    let slot = |slot: usize| {
        let now = world.minigame.swoop[slot];
        let is_now = |row: usize| i32::try_from(row) == Ok(now);
        let of_slot: Vec<(usize, &Part)> =
            table.iter().enumerate().filter(|(_, part)| part.slot == slot as i32 && part.level != 0).collect();
        let shown = of_slot.iter().filter_map(|(row, part)| {
            let item = shelf.get(world, content, *row as u16)?.seen.clone();
            let is_shown = item.count > 0 || is_now(*row);
            is_shown.then_some(SwoopPart { item, row: *row as u8, level: part.level, words: part.words })
        });
        let parts: Vec<SwoopPart> = shown.collect();
        let built_in = parts.iter().position(|part| is_now(part.row.into()));
        let has_best = of_slot.last().is_some_and(|(row, _)| parts.iter().any(|part| usize::from(part.row) == *row));
        SwoopSlot { is_dim: built_in.is_none() && !has_best, built_in, parts }
    };
    SwoopWorkshopView { slots: [slot(0), slot(1), slot(2)] }
}

/// Builds in what the player has chosen. What was there before goes back to the party, and what the party doesn't have is
/// left out. A part that he has taken out again goes back, too, but the swoop stays as good as with it (K2 0x008ddf20,
/// 0x008df5b0).
pub(super) fn build(world: &mut World, content: &Content, wanted: [SwoopFitting; 3]) {
    let table = parts(content);
    for (slot, SwoopFitting { row, is_in }) in wanted.into_iter().enumerate() {
        let now = world.minigame.swoop[slot];
        let Some(part) = table.get(usize::from(row)).filter(|part| part.slot == slot as i32 && part.level != 0) else {
            continue;
        };
        let is_new = i32::from(row) != now;
        if !is_new && is_in {
            continue;
        }
        let stock = in_stock(world, part.template);
        if is_new && stock.is_none() {
            continue;
        }
        if let Some(stock) = stock.filter(|_| is_new && is_in) {
            spend(world, stock);
        }
        if let Some(before) = usize::try_from(now).ok().and_then(|now| table.get(now)).filter(|part| part.level != 0) {
            give_back(world, content, before.template);
        }
        world.minigame.swoop[slot] = row.into();
    }
}
