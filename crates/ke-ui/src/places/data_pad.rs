use ke_frame::{Command, ItemCommand, VisitView};

use super::leaves;
use crate::message_box::{BAR, fill};
use crate::{Extent, Look, Screen, Ui};

/// K2: what a data pad says (K2 0x0075b370, 0x0075c080).
#[derive(Debug, Default)]
pub struct DataPad {
    /// How much wider the pad is than in its layout, once the text has been measured.
    more: Option<i32>,
}

const TEXT: &str = "LB_MESSAGE";
const ACCEPT: &str = "BTN_OK";

/// A pad with a text that is too long for it gets wider.
const MORE: i32 = 40;

impl Screen for DataPad {
    fn look(&self) -> Look {
        Look { layout: "datapad", first: ACCEPT, unused: &["BTN_CANCEL"], stops_game: true, ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some(VisitView::DataPad(words)) = ui.game.visit.as_deref() else { return ui.close() };
        let text = ui.words(words);
        let (place, button) = (ui.home(TEXT), ui.home(ACCEPT));
        let more = *self.more.get_or_insert_with(|| fit(ui, &text, place));
        let [width, height] = ui.size();
        ui.resize([width + more, height]);
        ui.place(TEXT, Extent { width: place.width + more, ..place });
        ui.place(ACCEPT, Extent { left: (width + more - button.width) / 2, ..button });
        ui.description(TEXT, &*text);
        if leaves(ui, Some(ACCEPT)) {
            ui.command(Command::Item(ItemCommand::Close));
        }
    }
}

/// Makes room for the text: a wider pad, and a scroll bar when that isn't enough. Says how much wider.
fn fit(ui: &mut Ui, text: &str, place: Extent) -> i32 {
    let list = ui.panel.find(TEXT);
    let Some(list) = list.and_then(|list| ui.panel.controls[list].as_list_mut()) else { return 0 };
    let mut is_too_long = |place, bar| fill(list, ui.library, text, place, bar);
    if !is_too_long(place, 0) {
        return 0;
    }
    let wider = Extent { width: place.width + MORE, ..place };
    if is_too_long(wider, 0) {
        is_too_long(wider, BAR);
    }
    MORE
}
