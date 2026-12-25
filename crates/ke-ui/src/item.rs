//! Items as rows of a list, and the text about them.

use ke_frame::ItemView;

use crate::{ItemState, Row, RowLook, Ui};

/// "Equipped".
const WORN: u32 = 32346;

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

/// What is told about an item.
pub fn text(ui: &mut Ui, item: &ItemView) -> String {
    ui.words(&item.description).to_string()
}
