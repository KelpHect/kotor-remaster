use crate::{Adjust, Alignment, Extent, Look, Placement, Row, RowHeight, Screen, Ui, keys};

/// The names of the people who made the game (K1 0x0068f8d0).
///
/// All but the last text of `credits.2da` fade in and out one after the other. The last one rolls up.
#[derive(Debug, Default)]
pub struct Credits {
    /// The texts, the first of which is on show.
    texts: Vec<String>,
    /// How long it has been on show.
    seconds: f32,
}

pub(crate) const LIST: &str = "LB_CREDITS";

/// K1 0x0068f8d0 gives the list the whole display but 40 pixels at each side.
const PLACE: Extent = Extent { left: 40, top: 40, width: 560, height: 400 };

/// How long a text is there, and how long the display is empty before the next one. Both begin with a second of fading.
const SHOWN: f32 = 3.0;
const EMPTY: f32 = 2.0;

/// How long the last text takes for its whole height (K1 0x007a2670).
const ROLL: f32 = 305.0;

/// What the texts are shown in, here and when a script lets them roll. The original switches the display to 640 by 480.
pub(crate) fn look() -> Look {
    Look { layout: "credits", first: LIST, placement: Placement::Fill, ..Look::default() }
}

pub(crate) fn adjust(layout: &mut Adjust) {
    layout.scroll_by_pixel(LIST);
    layout.row_text(LIST, "fnt_credits", Alignment::CENTER);
}

/// Shows a text in the middle, and only so much of it.
pub(crate) fn show_card(ui: &mut Ui, text: &str, alpha: f32) {
    ui.place(LIST, PLACE);
    ui.list(LIST, &[Row { height: RowHeight::Fixed(PLACE.height), ..Row::new(text) }]);
    ui.alpha(LIST, alpha);
}

/// Fills the list with a text that rolls by, and gives back how far it can be scrolled. Around the text there are enough
/// empty lines to come in from below and to leave at the top.
pub(crate) fn show_long(ui: &mut Ui, text: &str) -> i32 {
    ui.place(LIST, PLACE);
    let around = "\n".repeat(PLACE.height as usize / 19 + 1);
    ui.list(LIST, &[Row { height: RowHeight::Text, ..Row::new(format!("{around}{text}{around}")) }]);
    (ui.row_height(LIST) - PLACE.height).max(0)
}

impl Screen for Credits {
    fn look(&self) -> Look {
        Look { backdrop: Some("back"), ..look() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        adjust(layout);
    }

    fn update(&mut self, ui: &mut Ui) {
        if ui.is_first
            && let Some(table) = ui.table("credits")
        {
            let text = |row| table.int(row, table.column("name")).map(|text| ui.string(text as u32).to_string());
            self.texts = (0..table.rows()).filter_map(text).collect();
        }
        self.seconds += ui.seconds;
        if self.texts.len() > 1 && self.seconds >= SHOWN + EMPTY {
            self.seconds -= SHOWN + EMPTY;
            self.texts.remove(0);
        }
        let is_last = self.texts.len() <= 1;
        let text = self.texts.first().cloned().unwrap_or_default();
        if is_last {
            let way = show_long(ui, &text);
            let place = (self.seconds / ROLL * (way + PLACE.height) as f32) as i32;
            if way > 0 && !ui.scroll_to(LIST, place) {
                ui.close();
            }
        } else {
            let alpha = match self.seconds {
                seconds if seconds < 1.0 => seconds,
                seconds if seconds < SHOWN => 1.0,
                seconds if seconds < SHOWN + 1.0 => 1.0 - (seconds - SHOWN),
                _ => 0.0,
            };
            show_card(ui, &text, alpha);
        }
        if ui.wants_back() || ui.pressed(LIST) || ui.key() == Some(keys::ENTER) {
            ui.close();
        }
    }
}
