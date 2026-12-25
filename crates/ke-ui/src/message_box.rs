use std::sync::Arc;

use crate::control::{Kind, List};
use crate::source::Library;
use crate::{Answer, Extent, Look, Row, Screen, Sound, Ui};

/// A box with a text and one or two buttons that has to be answered first (K1 0x00626df0).
#[derive(Debug)]
pub(crate) struct MessageBox {
    text: Arc<str>,
    can_decline: bool,
    places: Option<Places>,
}

/// Where the parts go for the text at hand.
#[derive(Clone, Copy, Debug)]
struct Places {
    size: [i32; 2],
    text: Extent,
    accept: Extent,
    decline: Extent,
}

/// How large the box can become, and the width of the scroll bar when that isn't enough.
const MOST: [i32; 2] = [440, 280];
const BAR: i32 = 16;

impl MessageBox {
    pub(crate) fn new(text: Arc<str>, can_decline: bool) -> Self {
        Self { text, can_decline, places: None }
    }

    /// Fills the list at a place. Says whether the text is too tall for it (K1 0x006252f0).
    fn fill(&self, list: &mut List, library: &mut Library, place: Extent, bar_width: i32) -> bool {
        list.list.place_with_bar(place, bar_width);
        list.row_extent.width = list.list.inside().width - 2 * list.list.padding;
        list.content.clear();
        list.show(&[Row::fitting(&*self.text)], library);
        list.list.select(Some(0));
        list.list.is_oversized()
    }

    /// Makes the box as large as its text needs, first wider, then taller by whole lines (K1 0x006253a0).
    fn arrange(&self, ui: &mut Ui) -> Option<Places> {
        let home = |tag| ui.panel.find(tag).map(|control| ui.panel.controls[control].home);
        let (mut text, mut accept, mut decline) = (home("LB_MESSAGE")?, home("BTN_OK")?, home("BTN_CANCEL")?);
        let Extent { mut width, mut height, .. } = ui.panel.extent();
        let first_width = width;
        if !self.can_decline {
            height -= decline.height + 2;
        }
        accept.width = button_width(ui, "BTN_OK")?;
        width = width.max(accept.width - 2);
        if self.can_decline {
            decline.width = button_width(ui, "BTN_CANCEL")?;
            width = width.max(decline.width - 2);
        }
        text.width += width - first_width;

        let list = ui.panel.find("LB_MESSAGE")?;
        let list = ui.panel.controls[list].as_list_mut()?;
        let line = list.face.text.font.as_ref()?.line_height();
        while self.fill(list, ui.library, text, 0) && (width < MOST[0] || height < MOST[1]) {
            if height > 160 && width < MOST[0] {
                text.width += 40;
                width += 40;
                if !self.fill(list, ui.library, text, 0) {
                    break;
                }
            }
            if height < MOST[1] {
                height += line;
                text.height += line;
            }
        }
        if self.fill(list, ui.library, text, 0) {
            self.fill(list, ui.library, text, BAR);
        }
        accept.left = width / 2 - accept.width / 2;
        accept.top = text.top + text.height + 4;
        decline.left = width / 2 - decline.width / 2;
        decline.top = accept.top + accept.height + 2;
        Some(Places { size: [width, height], text, accept, decline })
    }
}

/// How wide a button is for its text in one line.
fn button_width(ui: &mut Ui, tag: &str) -> Option<i32> {
    let control = ui.panel.find(tag)?;
    let control = &mut ui.panel.controls[control];
    let Kind::Face(face) = &mut control.kind else { return None };
    let mut text = face.text.clone();
    text.set(&control.own_text);
    let line = face.text.font.as_ref()?.line_height();
    let mut place = Extent { width: 100, ..control.home };
    while text.height(face.text_place(place).width) != line && place.width < MOST[0] {
        place.width += 10;
    }
    Some(place.width + 2 * face.plain.inner_offset)
}

impl Screen for MessageBox {
    fn look(&self) -> Look {
        Look { layout: "confirm", first: "BTN_OK", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        if self.places.is_none() {
            self.places = self.arrange(ui);
            // K1 0x00627130, 0x006258f0.
            ui.play(if self.can_decline { Sound::PROMPT } else { Sound::ERROR });
            ui.point_at(if self.can_decline { "BTN_CANCEL" } else { "BTN_OK" });
        }
        if let Some(places) = self.places {
            ui.panel.resize(places.size[0], places.size[1]);
            ui.place("LB_MESSAGE", places.text);
            ui.place("BTN_OK", places.accept);
            ui.place("BTN_CANCEL", places.decline);
        }
        if !self.can_decline {
            ui.hide("BTN_CANCEL");
        }
        if ui.pressed("BTN_OK") {
            ui.close_with(Answer::Yes);
        } else if ui.goes_back("BTN_CANCEL") {
            ui.close_with(if self.can_decline { Answer::No } else { Answer::Yes });
        }
    }
}
