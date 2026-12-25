//! Items as rows of a list, and the text about them.

mod facts;

use ke_frame::{ItemView, PropertyView};

use crate::{ItemState, Row, RowLook, Ui};

/// "Equipped".
const WORN: u32 = 32346;
/// What stands where a description is missing.
const NO_DESCRIPTION: u32 = 32172;

/// A row for an item: its picture, its name and how many there are.
pub fn row(ui: &mut Ui, item: &ItemView, state: ItemState) -> Row {
    let name = ui.words(&item.name);
    Row::new(&*name).looking(RowLook::Item { icon: item.icon.clone(), count: item.count, state })
}

/// The same for one that somebody wears, which stands behind its name (K1 0x006b6710).
pub(crate) fn worn_row(ui: &mut Ui, item: &ItemView, state: ItemState) -> Row {
    let row = row(ui, item, state);
    Row { text: format!("{} ({})", row.text, ui.string(WORN)), ..row }
}

/// Whether two items are of the same sort, so that they could lie on one stack.
pub(crate) fn are_alike(one: &ItemView, other: &ItemView) -> bool {
    let sort = |item: &ItemView| (item.base, item.charges);
    sort(one) == sort(other) && (&one.name, &one.icon, &one.properties) == (&other.name, &other.icon, &other.properties)
}

/// What is told about an item: what it takes and does, and then its description (K1 0x0055f340).
pub fn text(ui: &mut Ui, item: &ItemView) -> String {
    let description = ui.words(&item.description);
    let description = if description.is_empty() { ui.string(NO_DESCRIPTION) } else { description };
    facts(ui, item) + &description
}

/// What it takes to use an item, what it does and how good it is. A line is empty behind each part, and one more in any
/// case, as in the original.
pub fn facts(ui: &mut Ui, item: &ItemView) -> String {
    facts::facts(ui, item)
}

/// What an upgrade adds to an item: a title and a line for each property.
pub fn properties(ui: &mut Ui, properties: &[PropertyView]) -> String {
    facts::properties(ui, properties)
}
