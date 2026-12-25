use std::cell::Cell;
use std::rc::Rc;

use super::map;
use crate::{Extent, Look, Screen, Ui};

/// What somebody says while the game goes on, in a bubble at the top (K1 0x006a9770, 0x006a9ce0).
#[derive(Debug)]
pub(super) struct Bark {
    /// Where the bubble ends on the display, for what lies below it.
    end: Rc<Cell<Option<i32>>>,
}

const TEXT: &str = "LBL_BARKTEXT";

/// How far the text is from the edge of the bubble, and the bubble from the edges of the display when it can take all the
/// room (K1 0x00409ee0).
const INSET: i32 = 5;
const SIDE: i32 = 48;

impl Bark {
    pub(super) fn new(end: Rc<Cell<Option<i32>>>) -> Self {
        Self { end }
    }
}

impl Screen for Bark {
    fn look(&self) -> Look {
        Look { layout: "barkbubble", is_passive: true, ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        self.end.set(None);
        let Some(bark) = ui.game.bark.as_ref().filter(|_| ui.game.conversation.is_none()) else { return ui.close() };
        let [mut left, mut top] = ui.corner();
        for (place, wanted) in [&mut left, &mut top].into_iter().zip(bark.place.unwrap_or([-1; 2])) {
            if wanted >= 0 {
                *place = wanted;
            }
        }
        // Beside the small map it is narrower.
        let all = ui.display[0] - 2 * SIDE;
        let width = if map::is_shown(ui) { ui.size()[0].min(all) } else { all };
        ui.place(TEXT, Extent::new(INSET, INSET, width - 2 * INSET, 0));
        let height = ui.text_height(TEXT, &bark.text);
        ui.place(TEXT, Extent::new(INSET, INSET, width - 2 * INSET, height));
        ui.text(TEXT, &*bark.text);
        let height = height + 2 * INSET;
        ui.resize([width, height]);
        ui.put([left, top]);
        self.end.set(Some(top + height));
    }
}
