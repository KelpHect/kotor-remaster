use std::cell::Cell;
use std::rc::Rc;

use ke_math::Vec3;

use crate::{Both, Color, Frame, Look, Screen, Ui, color};

/// Where the door or trigger leads that the leader stands at (K1 0x006c7d50).
#[derive(Debug)]
pub(super) struct WayOut {
    /// Where somebody's words end on the display. The way out comes below them.
    bark_end: Rc<Cell<Option<i32>>>,
}

const TEXT: &str = "LBL_DESCRIPTION";

/// The look while somebody of the party is too far away to come along (K1 0x006c8050).
const DARK: Color = Both(Vec3::splat(0.35), Vec3::splat(0.35));
const CLOSED: Frame = Frame { plain: DARK, strength: 1.0, lit: DARK };

/// The width that the layout was made for.
const MADE_FOR: i32 = 640;

impl WayOut {
    pub(super) fn new(bark_end: Rc<Cell<Option<i32>>>) -> Self {
        Self { bark_end }
    }
}

impl Screen for WayOut {
    fn look(&self) -> Look {
        Look { layout: "areatransition", is_passive: true, ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        let way_out = ui.game.playing.way_out.as_ref().filter(|_| ui.game.conversation.is_none());
        let Some(way_out) = way_out else { return ui.close() };
        // The planet before the hyphen is left out (K1 0x006c7ec0).
        let name = ui.words(&way_out.name);
        let place = name.split_once('-').map_or(&*name, |(_, place)| place.trim_start());
        ui.text(TEXT, place);
        ui.color(TEXT, if way_out.is_open { color::PLAIN } else { color::DISABLED });
        if !way_out.is_open {
            for tag in ["LBL_ICON", "LBL_TEXTBG"] {
                ui.frame(tag, CLOSED);
            }
        }
        let [left, top] = ui.corner();
        ui.put([left + (ui.display[0] - MADE_FOR) / 2, self.bark_end.get().unwrap_or(top)]);
    }
}
