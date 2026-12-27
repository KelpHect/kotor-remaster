use std::sync::Arc;

use ke_formats::Game;

use crate::control::{Kind, List};
use crate::source::Library;
use crate::{Adjust, Answer, Color, Extent, Look, Row, Screen, Sound, Ui, color};

/// A box with a text and one or two buttons that has to be answered first (K1 0x00626df0).
#[derive(Debug)]
pub(crate) struct MessageBox {
    message: Message,
    stops_game: bool,
    /// K2: the color of its frames.
    frame: Color,
}

/// What a box says, and where its parts go for that.
#[derive(Debug)]
pub(crate) struct Message {
    text: Arc<str>,
    /// Whether it has the second button.
    pub can_decline: bool,
    /// What the first button says, if not what the layout has.
    pub accept: Option<Arc<str>>,
    /// The same for the second button.
    pub decline: Option<Arc<str>>,
    /// A picture over the text.
    pub icon: Option<String>,
    /// Where the box is on the display.
    pub place: BoxPlace,
    /// Whether it follows another one in the same box, which the player is reading already.
    pub is_next_page: bool,
    places: Option<Places>,
}

/// Where a box is on the display, in units.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum BoxPlace {
    /// In the middle.
    #[default]
    Middle,
    /// To the right of a point, which lies at half of its height (K1 0x0067d110).
    RightOf([i32; 2]),
    /// On a point, which is its lower left corner (K1 0x0067d1c0).
    Above([i32; 2]),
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
pub(crate) const BAR: i32 = 16;

/// The side of the picture over the text, for which the box has to be taller, and how far it is from the upper edge.
const ICON: i32 = 32;
const ABOVE_ICON: i32 = 10;

impl MessageBox {
    pub(crate) fn new(text: Arc<str>, can_decline: bool) -> Self {
        Self { message: Message { can_decline, ..Message::new(text) }, stops_game: false, frame: color::FRAME }
    }

    /// The same box with frames of another color in K2.
    pub(crate) fn framed(self, frame: Option<Color>) -> Self {
        Self { frame: frame.unwrap_or(self.frame), ..self }
    }

    /// The same box, for which the game waits.
    pub(crate) fn stopping_game(self) -> Self {
        Self { stops_game: true, ..self }
    }

    /// The same box with a picture over the text, if there is one.
    pub(crate) fn with_icon(self, icon: Option<&str>) -> Self {
        Self { message: Message { icon: icon.map(str::to_owned), ..self.message }, ..self }
    }
}

impl Message {
    /// Something that the player only has to accept.
    pub(crate) fn new(text: Arc<str>) -> Self {
        Self {
            text,
            can_decline: false,
            accept: None,
            decline: None,
            icon: None,
            place: BoxPlace::Middle,
            is_next_page: false,
            places: None,
        }
    }

    fn fill(&self, list: &mut List, library: &mut Library, place: Extent, bar_width: i32) -> bool {
        fill(list, library, &self.text, place, bar_width)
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
        if self.icon.is_some() {
            text.top += ICON;
            height += ICON;
        }
        accept.width = button_width(ui, "BTN_OK", self.accept.clone())?;
        width = width.max(accept.width - 2);
        if self.can_decline {
            decline.width = button_width(ui, "BTN_CANCEL", self.decline.clone())?;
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

    /// Fills the box, and makes a sound when it is new.
    pub(crate) fn show(&mut self, ui: &mut Ui) {
        if self.places.is_none() {
            self.places = self.arrange(ui);
            if !self.is_next_page {
                // K1 0x00627130, 0x006258f0.
                ui.play(if self.can_decline { Sound::PROMPT } else { Sound::ERROR });
                ui.point_at(if self.can_decline { "BTN_CANCEL" } else { "BTN_OK" });
            }
        }
        if let Some(places) = self.places {
            ui.panel.resize(places.size[0], places.size[1]);
            ui.place("LB_MESSAGE", places.text);
            ui.place("BTN_OK", places.accept);
            ui.place("BTN_CANCEL", places.decline);
            if let Some(icon) = &self.icon {
                ui.draw(icon, Extent::new((places.size[0] - ICON) / 2, ABOVE_ICON, ICON, ICON).into());
            }
            let [width, height] = places.size;
            let corner = match self.place {
                BoxPlace::Middle => None,
                BoxPlace::RightOf([x, y]) => Some([x, y - height / 2]),
                BoxPlace::Above([x, y]) => Some([x, y - height]),
            };
            if let Some([x, y]) = corner {
                let along = |place: i32, size, display: i32| place.min(display - size).max(0);
                ui.put([along(x, width, ui.display[0]), along(y, height, ui.display[1])]);
            }
        }
        for (tag, label) in [("BTN_OK", &self.accept), ("BTN_CANCEL", &self.decline)] {
            if let Some(label) = label {
                ui.text(tag, label.clone());
            }
        }
        if !self.can_decline {
            ui.hide("BTN_CANCEL");
        }
    }
}

/// Fills a list at a place with a text. Says whether that is too tall for it (K1 0x006252f0).
pub(crate) fn fill(list: &mut List, library: &mut Library, text: &str, place: Extent, bar_width: i32) -> bool {
    list.list.place_with_bar(place, bar_width);
    list.row_extent.width = list.list.inside().width - 2 * list.list.padding;
    list.content.clear();
    list.show(&[Row::fitting(text)], library);
    list.list.select(Some(0));
    list.list.is_oversized()
}

/// How wide a button is for its text in one line.
fn button_width(ui: &mut Ui, tag: &str, own_text: Option<Arc<str>>) -> Option<i32> {
    let control = ui.panel.find(tag)?;
    let control = &mut ui.panel.controls[control];
    let Kind::Face(face) = &mut control.kind else { return None };
    let mut text = face.text.clone();
    text.set(own_text.as_ref().unwrap_or(&control.own_text));
    let line = face.text.font.as_ref()?.line_height();
    let mut place = Extent { width: 100, ..control.home };
    while text.height(face.text_place(place).width) != line && place.width < MOST[0] {
        place.width += 10;
    }
    Some(place.width + 2 * face.plain.inner_offset[0])
}

impl Screen for MessageBox {
    fn look(&self) -> Look {
        Look { layout: "confirm", first: "BTN_OK", stops_game: self.stops_game, ..Look::default() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        // K2 0x0075bbe0.
        if layout.game() == Game::K2 {
            layout.tint(self.frame, color::LIT);
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        self.message.show(ui);
        // Whoever has gone to the text with the keys can still end a box with one button.
        if ui.pressed("BTN_OK") || !self.message.can_decline && ui.accepts() {
            ui.close_with(Answer::Yes);
        } else if ui.goes_back("BTN_CANCEL") {
            ui.close_with(if self.message.can_decline { Answer::No } else { Answer::Yes });
        }
    }
}
