use ke_formats::Game;
use ke_frame::{Command, ComputerView, ConversationView};
use ke_math::Vec3;

use super::conversation::{ask, skip};
use super::veil;
use crate::{Adjust, Both, Color, Cursor, Extent, Hum, Learned, Look, Screen, Ui};

/// A computer, which talks like a person but has a display of its own (K1 0x006a8eb0, K2 0x008bc620).
#[derive(Debug)]
pub(super) struct Computer {
    look: u8,
}

const WORDS: &str = "LB_MESSAGE";
const REPLIES: &str = "LB_REPLIES";

/// The color of its texts, which the program gives them, too.
const COLOR: Color = Both(Vec3::new(0.67, 0.56, 0.87), Vec3::new(0.7, 0.7, 0.6));

/// What flickers over its glass in K1, and how much of it is seen.
const STATIC: [&str; 4] = ["LBL_STATIC1", "LBL_STATIC2", "LBL_STATIC3", "LBL_STATIC4"];
const STATIC_ALPHA: f32 = 0.4;

const HUM: Hum = Hum { sound: "computer_lp_04", volume: 30 };

/// The conversation, as long as it runs on such a computer.
fn talk<'a>(ui: &Ui<'a>, shows_camera: bool) -> Option<(&'a ConversationView, ComputerView)> {
    let talk = ui.game.conversation.as_ref()?;
    talk.computer.filter(|computer| computer.shows_camera == shows_camera).map(|computer| (talk, computer))
}

impl Computer {
    /// One with this look: a row of `comptypes.2da`.
    pub(super) fn new(look: u8) -> Self {
        Self { look }
    }
}

impl Screen for Computer {
    fn look(&self) -> Look {
        // K1 0x006a6e20.
        let backdrop = if self.look == 1 { "comp1" } else { "comp0" };
        Look { layout: "computer", first: REPLIES, backdrop: Some(backdrop), ..Look::default() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.uneven(REPLIES);
        layout.hide_idle_bar(REPLIES);
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some((talk, computer)) = talk(ui, false) else { return ui.close() };
        ui.hum(HUM);
        // K1 0x006a8400. K2 has the same table, but only one look (0x008bd7a0).
        if ui.game() == Game::K1
            && let Some(looks) = ui.table("comptypes")
        {
            let row = if usize::from(self.look) < looks.rows() { self.look.into() } else { 0 };
            if let Some(background) = looks.text(row, looks.column("computerbackground")) {
                ui.background(background);
            }
        }
        if ui.game() == Game::K1 {
            STATIC.iter().for_each(|label| ui.alpha(label, STATIC_ALPHA));
        }
        // The rows of the skills say what they are called and what they look like.
        for (skill, name, icon) in
            [(0, "LBL_COMP_SKILL", "LBL_COMP_SKILL_ICON"), (5, "LBL_REP_SKILL", "LBL_REP_SKILL_ICON")]
        {
            let about = ui.about(Learned::Skill(skill));
            ui.text(name, about.name);
            if ui.has(icon) {
                ui.picture(icon, &about.icon);
            }
        }
        for (label, value) in [
            ("LBL_COMP_SKILL_VAL", computer.computer_skill),
            ("LBL_COMP_SPIKES_VAL", computer.spikes),
            ("LBL_REP_SKILL_VAL", computer.repair_skill),
            ("LBL_REP_UNITS_VAL", computer.parts),
        ] {
            ui.text(label, value.to_string());
        }
        ui.description(WORDS, &*talk.line);
        if talk.is_spoken || talk.replies.is_empty() {
            ui.hide(REPLIES);
            ui.cursor(Cursor::Hidden);
            skip(ui, talk, WORDS);
        } else {
            ask(ui, talk, REPLIES, COLOR);
        }
        if let Some(fade) = &ui.game.fade {
            veil(ui, fade.color, fade.opacity, super::OVER_ALL);
        }
    }
}

/// The picture of a camera on a computer, over the whole display (K1 0x006a95f0).
#[derive(Debug)]
pub(super) struct ComputerCamera;

const RETURN: &str = "LBL_RETURN";
/// How far its text is from the lower edge.
const BOTTOM: i32 = 75;

impl Screen for ComputerCamera {
    fn look(&self) -> Look {
        Look { layout: "computercamera", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        let Some((talk, _)) = talk(ui, true) else { return ui.close() };
        ui.put([0, 0]);
        ui.resize(ui.display);
        let [width, height] = ui.display;
        let place = ui.home(RETURN);
        // The height is rounded up in K2.
        let tallest = BOTTOM - 1;
        let place =
            Extent { top: height - BOTTOM, width: place.width.min(width), height: place.height.min(tallest), ..place };
        ui.place(RETURN, Extent { left: (width - place.width) / 2, ..place });
        ui.cursor(Cursor::Hidden);
        // Its only reply leads back to the texts.
        if talk.is_spoken || talk.replies.is_empty() {
            skip(ui, talk, RETURN);
        } else if ui.accepts() || ui.clicked_beside() || ui.pressed(RETURN) {
            ui.command(Command::ChooseReply { index: 0 });
        }
        if let Some(fade) = &ui.game.fade {
            veil(ui, fade.color, fade.opacity, super::OVER_ALL);
        }
    }
}
