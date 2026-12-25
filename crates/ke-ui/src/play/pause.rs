use ke_frame::Command;

use crate::{Extent, Look, Screen, Ui};

/// Why the game is paused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum PauseReason {
    /// The player wanted it.
    #[default]
    Player,
    /// An enemy came into sight.
    Enemy,
    /// A mine came into sight.
    Mine,
    /// A round of a fight is over.
    RoundOver,
    /// The player went to another action of a slot.
    Menu,
    /// The player has another target.
    Target,
    /// Somebody of the party has fallen.
    MemberFallen,
}

impl PauseReason {
    /// The text for it, by its place in the table of all texts (K1 0x006c00c0). The original has another one for an action
    /// that waits in the queue, which it never shows.
    fn text(self) -> u32 {
        match self {
            Self::Player => 1508,
            Self::Enemy => 48212,
            Self::Mine => 49118,
            Self::RoundOver => 42432,
            Self::Menu => 42482,
            Self::Target => 42481,
            Self::MemberFallen => 42397,
        }
    }

    /// Whether its text says how to go on.
    fn says_how(self) -> bool {
        matches!(self, Self::Enemy | Self::Mine)
    }
}

/// When the game pauses by itself (K1 0x005f3f10, 0x00602eb0).
#[derive(Debug, Default)]
pub(super) struct ByItself {
    /// For how long the leader has just opened a door. Meanwhile the next pause comes later, so that the player sees what is
    /// behind the door (K1 0x005f4100).
    door: f32,
    /// The pause that comes later, and when.
    late: Option<(PauseReason, f32)>,
    /// For how long nobody else who falls pauses the game.
    fall: f32,
}

const DOOR: f32 = 5.0;
const LATER: f32 = 1.0;
const FALL: f32 = 2.0;

impl ByItself {
    /// Something happened for which the player wants a pause. Says whether it comes now.
    pub(super) fn hear(&mut self, reason: PauseReason) -> bool {
        if self.door > 0.0 {
            (self.door, self.late) = (0.0, Some((reason, LATER)));
            return false;
        }
        let is_new = reason != PauseReason::MemberFallen || self.fall <= 0.0;
        if is_new && reason == PauseReason::MemberFallen {
            self.fall = FALL;
        }
        is_new
    }

    /// The leader goes to a door to open it.
    pub(super) fn open_door(&mut self) {
        if self.late.is_none() {
            self.door = DOOR;
        }
    }

    /// Time passes. Says for which reason the game has to pause now.
    pub(super) fn wait(&mut self, seconds: f32) -> Option<PauseReason> {
        self.fall = (self.fall - seconds).max(0.0);
        self.door = (self.door - seconds).max(0.0);
        let (reason, left) = self.late.take()?;
        if left > seconds {
            self.late = Some((reason, left - seconds));
            return None;
        }
        Some(reason)
    }
}

/// The box that says that the game is paused, and why. A click on it lets the game go on.
#[derive(Debug)]
pub(super) struct Pause {
    reason: PauseReason,
    /// Where the row of buttons at the top of the display ends.
    top: i32,
}

impl Pause {
    pub(super) fn new(reason: PauseReason, top: i32) -> Self {
        Self { reason, top }
    }
}

const REASON: &str = "LBL_PAUSEREASON";
const HOW: &str = "LBL_PRESS";
const BUTTON: &str = "BTN_UNPAUSE";

/// How far its parts are from each other and from its lower edge (K1 0x006c00c0), and how far it is from the edges of the
/// display (0x00688db0).
const BETWEEN: i32 = 2;
const BELOW: i32 = 5;
const MARGIN: i32 = 3;

impl Screen for Pause {
    fn look(&self) -> Look {
        Look { layout: "pause", is_beside: true, fleeting: &[BUTTON], ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        if !ui.is_paused {
            return ui.close();
        }
        let text = ui.string(self.reason.text());
        let text = ui.with_keys(&text);
        ui.name(BUTTON, text.clone());
        let mut part = ui.home(REASON);
        part.height = ui.text_height(REASON, &text);
        ui.place(REASON, part);
        ui.text(REASON, text);
        if self.reason.says_how() {
            ui.hide(HOW);
        } else {
            let how = ui.home(HOW);
            let text = ui.own_text(HOW);
            let height = ui.text_height(HOW, &text);
            part = Extent { top: part.top + part.height + BETWEEN, height, ..how };
            ui.place(HOW, part);
        }
        let [width, _] = ui.size();
        let height = part.top + part.height + BELOW;
        ui.resize([width, height]);
        let button = ui.home(BUTTON);
        ui.place(BUTTON, Extent { height: height - button.top, ..button });
        ui.put([ui.display[0] - width - MARGIN, MARGIN + self.top]);
        if ui.pressed(BUTTON) {
            ui.command(Command::SetPaused(false));
        }
    }
}
