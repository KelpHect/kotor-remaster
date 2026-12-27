use ke_frame::{CreationCommand, StepView, Words};

use crate::{Look, PadButton, Screen, Ui};

/// The page on which the player gives the character a name (K1 0x006f9e70).
#[derive(Debug, Default)]
pub(super) struct Name {
    /// What stands in the box.
    name: String,
    /// The name that the game proposed last.
    suggestion: String,
    /// Whether it is a box over the main page instead of a page, as in K2 (0x00918b10).
    is_box: bool,
}

/// How many letters the box takes, and which it doesn't.
const LIMIT: usize = 18;
const REFUSED: &str = "_/\\";

/// That a character needs a name, by its place in the table of all texts.
const NEEDS_A_NAME: u32 = 42360;

impl Screen for Name {
    fn look(&self) -> Look {
        Look {
            layout: "name",
            first: "NAME_BOX_EDIT",
            fleeting: &["END_BTN", "BTN_RANDOM", "BTN_BACK"],
            backdrop: (!self.is_box).then_some("back"),
            ..Look::default()
        }
    }

    fn in_k2(self) -> Box<dyn Screen> {
        Box::new(Self { is_box: true, ..self })
    }

    fn update(&mut self, ui: &mut Ui) {
        let (Some(StepView::Name(suggestion)), Some(draft)) = (ui.step_choice(), ui.draft()) else {
            return ui.close();
        };
        if ui.is_first {
            // The one that the character has already, or else one that is made up.
            self.suggestion.clone_from(suggestion);
            self.name = match &draft.name {
                Words::Own(name) if !name.is_empty() => name.clone(),
                _ => suggestion.clone(),
            };
        } else if self.suggestion != *suggestion {
            self.suggestion.clone_from(suggestion);
            self.name.clone_from(suggestion);
        }
        ui.edit("NAME_BOX_EDIT", &mut self.name, LIMIT, REFUSED);
        if ui.pressed_or("BTN_RANDOM", PadButton::Y) {
            ui.create(CreationCommand::SuggestName);
        }
        if ui.pressed("END_BTN") || ui.pressed("NAME_BOX_EDIT") {
            // K1 0x006f9cd0.
            let name = self.name.trim_end_matches(' ');
            if name.is_empty() {
                ui.refuse(NEEDS_A_NAME);
            } else {
                ui.create(CreationCommand::TakeName(name.to_owned()));
                ui.close();
            }
        }
        if ui.cancels("BTN_BACK") {
            ui.create(CreationCommand::Forget);
            ui.close();
        }
    }
}
