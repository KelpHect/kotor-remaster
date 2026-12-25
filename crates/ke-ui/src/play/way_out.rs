use std::cell::Cell;
use std::rc::Rc;

use ke_formats::Game;
use ke_math::Vec3;

use crate::{Both, Color, Extent, Frame, Look, Screen, Ui, color};

/// Where the door or trigger leads that the leader stands at (K1 0x006c7d50, K2 0x008b82e0).
#[derive(Debug)]
pub(super) struct WayOut {
    /// Where somebody's words end on the display. The way out comes below them.
    bark_end: Rc<Cell<Option<i32>>>,
}

const TEXT: &str = "LBL_DESCRIPTION";
const ICON: &str = "LBL_ICON";
const GROUND: &str = "LBL_TEXTBG";

/// Where everything lies in K2, which doesn't stretch it like its other layouts.
const SIZE: [i32; 2] = [400, 82];
const PLACES: [(&str, Extent); 3] =
    [(ICON, Extent::new(175, 27, 50, 50)), (GROUND, Extent::new(0, 0, 400, 32)), (TEXT, Extent::new(26, 6, 348, 20))];

/// The look while somebody of the party is too far away to come along (K1 0x006c8050, K2 0x008b8ae0).
const DARK: Color = Both(Vec3::splat(0.35), Vec3::splat(0.35));
const CLOSED: Frame = Frame { plain: DARK, strength: 1.0, lit: DARK };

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
        // K2 leaves the color of its layout.
        let plain = Both(color::PLAIN.0, color::LIT.1);
        ui.color(TEXT, if way_out.is_open { plain } else { color::DISABLED });
        if !way_out.is_open {
            for tag in [ICON, GROUND] {
                ui.frame(tag, CLOSED);
            }
        }
        if ui.game() == Game::K2 {
            ui.resize(SIZE);
            PLACES.iter().for_each(|(tag, place)| ui.place(tag, *place));
        }
        let ([_, top], [width, _]) = (ui.corner(), ui.size());
        ui.put([(ui.display[0] - width) / 2, self.bark_end.get().unwrap_or(top)]);
    }
}
