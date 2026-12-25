use ke_frame::{Command, CreationCommand, DraftView, StepView, Way};

use crate::{Both, PadButton, Sound, Ui};

/// The title of the pages when they are for a new level, by its place in the table of all texts.
const LEVEL_UP: u32 = 1071;

/// What the pages have in common.
impl<'a> Ui<'a> {
    /// The character that the player works on.
    pub(super) fn draft(&self) -> Option<&'a DraftView> {
        let game = self.game;
        game.creation.as_ref()?.draft.as_ref()
    }

    /// What there is to choose in the step that comes next.
    pub(super) fn step_choice(&self) -> Option<&'a StepView> {
        self.draft().map(|draft| &draft.choice)
    }

    /// Asks the game for a change of the character.
    pub(super) fn create(&mut self, command: CreationCommand) {
        self.command(Command::Creation(command));
    }

    /// Says in the title when the page is for a new level.
    pub(super) fn title_level(&mut self) {
        if self.draft().is_some_and(|draft| draft.way == Way::Level) {
            let title = self.string(LEVEL_UP);
            self.text("MAIN_TITLE_LBL", title);
        }
    }

    /// Says why something isn't possible.
    pub(super) fn refuse(&mut self, reason: impl Into<Both<u32>>) {
        let reason = self.string(reason);
        self.tell(reason);
    }

    /// Whether the player leaves the page without what was chosen on it. The key for that is heard like the button.
    pub(super) fn cancels(&mut self, tag: &str) -> bool {
        if self.wants_back() {
            self.play(Sound::CLICK);
        }
        self.goes_back(tag)
    }

    /// Whether the player presses a button, or the one of the controller that does the same.
    pub(super) fn pressed_or(&mut self, tag: &str, button: PadButton) -> bool {
        let by_pad = self.pad_pressed(button);
        if by_pad {
            self.play(Sound::CLICK);
        }
        self.pressed(tag) || by_pad
    }
}
