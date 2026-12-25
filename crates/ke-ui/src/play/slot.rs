use ke_frame::{ActionView, Hindrance, PlayerAction};

use crate::{Both, Sound, Ui};

/// A place on the display that several actions share. One of them is shown, and the arrows and the wheel lead to the others.
#[derive(Debug, Default)]
pub(super) struct Slot {
    /// The action the player went to last. Without one, or when it is gone, the first one is shown (K1 0x00689d80).
    chosen: Option<PlayerAction>,
    /// How many seconds ago the player used the action, until its picture is back.
    used: Option<f32>,
}

/// The controls of a slot.
#[derive(Debug)]
pub(super) struct Controls {
    /// The frame around everything.
    pub frame: &'static str,
    /// The picture of the action, which is its button.
    pub icon: &'static str,
    /// The arrow to the action before.
    pub up: &'static str,
    /// The arrow to the next one.
    pub down: &'static str,
    /// What the slot is for, by its place in the table of all texts.
    pub name: Both<u32>,
    /// The key that uses it, by its row in `keymap.2da`. Those that only K2 has have none.
    pub key: Option<usize>,
}

/// What the player did with a slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Handled {
    /// Nothing.
    Not,
    /// Went to another action with the mouse.
    Turned,
    /// Pressed it, or its key.
    Pressed,
}

/// What the arrows are called.
const UP: Both<u32> = Both(48465, 48784);
const DOWN: Both<u32> = Both(48466, 48802);

/// How long the picture of an action that was used takes to go out, and to come back (K1 0x006858e0).
const FLASH: f32 = 0.1;

/// How much is left of the frame of an empty slot (K1 0x00689280), and of the picture of an action that can't be done
/// (0x00685960).
const EMPTY: f32 = 0.5;
const HINDERED: f32 = 0.25;

impl Controls {
    /// Whether a control belongs to it.
    pub(super) fn has(&self, tag: &str) -> bool {
        [self.frame, self.icon, self.up, self.down].contains(&tag)
    }
}

impl Slot {
    /// The action that is shown.
    pub(super) fn shown<'a>(&self, actions: &'a [ActionView]) -> Option<&'a ActionView> {
        actions.iter().find(|action| Some(action.action) == self.chosen).or(actions.first())
    }

    /// Goes on by one action (1) or back (-1), around the ends (K1 0x00688820, 0x006888e0).
    pub(super) fn turn(&mut self, ui: &mut Ui, actions: &[ActionView], step: isize) {
        if actions.len() < 2 {
            return;
        }
        let now = actions.iter().position(|action| Some(action.action) == self.chosen).unwrap_or(0);
        let next = (now as isize + step).rem_euclid(actions.len() as isize) as usize;
        self.chosen = Some(actions[next].action);
        self.used = None;
        ui.play(Sound::ACTION_TURN);
    }

    /// Goes back to what the leader has switched on, when the player has only looked at something else (K2 0x00751b00). `is_switch`
    /// says which actions switch something.
    pub(super) fn settle(
        &mut self,
        actions: &[ActionView],
        switched_on: &[PlayerAction],
        is_switch: impl Fn(PlayerAction) -> bool,
    ) {
        let on = actions.iter().map(|action| action.action).find(|action| switched_on.contains(action));
        if on.is_some() && self.shown(actions).is_some_and(|shown| is_switch(shown.action)) {
            self.chosen = on;
        }
    }

    /// Lets the picture go out and come back, because its action was used.
    pub(super) fn flash(&mut self) {
        self.used = Some(0.0);
    }

    /// Shows the action and hears what the player does. `is_able` says whether the leader can do anything at all.
    pub(super) fn show(&mut self, ui: &mut Ui, controls: &Controls, actions: &[ActionView], is_able: bool) -> Handled {
        self.used = self.used.map(|seconds| seconds + ui.seconds).filter(|seconds| *seconds < 2.0 * FLASH);
        let mut handled = Handled::Not;
        for (arrow, name, step) in [(controls.up, UP, -1), (controls.down, DOWN, 1)] {
            let name = ui.string(name);
            ui.name(arrow, name.clone());
            ui.tooltip(arrow, name);
            if actions.len() < 2 {
                ui.hide(arrow);
            } else if ui.pressed(arrow) {
                self.turn(ui, actions, step);
                handled = Handled::Turned;
            }
        }
        // The wheel does the same over all of the slot (events 500 and 501 in K1 0x0068b9d0).
        for tag in [controls.frame, controls.icon, controls.up, controls.down] {
            let notches = ui.turned(tag);
            if notches != 0 && actions.len() > 1 {
                self.turn(ui, actions, -notches.signum() as isize);
                handled = Handled::Turned;
            }
        }
        // With the Shift key its key goes on to the next action.
        if controls.key.is_some_and(|key| ui.action(key)) {
            if ui.is_shift_down {
                self.turn(ui, actions, 1);
            } else {
                handled = Handled::Pressed;
            }
        }
        if ui.pressed(controls.icon) || ui.pressed(controls.frame) {
            handled = Handled::Pressed;
        }

        let name = ui.string(controls.name);
        let tip = controls.key.map_or_else(|| name.to_string(), |key| ui.with_key(&name, key));
        ui.tooltip(controls.icon, tip);
        ui.name(controls.frame, name.clone());
        let Some(action) = self.shown(actions) else {
            ui.alpha(controls.frame, EMPTY);
            ui.hide(controls.icon);
            return handled;
        };
        let name = title(ui, action);
        ui.name(controls.icon, name);
        ui.picture(controls.icon, action.icon.as_str());
        let alpha = match self.used {
            Some(seconds) if seconds < FLASH => 1.0 - seconds / FLASH,
            Some(seconds) => seconds / FLASH - 1.0,
            None if is_able && action.hindrance.is_none() => 1.0,
            None => HINDERED,
        };
        ui.alpha(controls.icon, alpha);
        handled
    }
}

/// The name of an action, and how many of it there are (K1 0x00686e20).
pub(super) fn title(ui: &mut Ui, action: &ActionView) -> String {
    let name = ui.words(&action.name);
    if action.count > 1 { format!("{name} ({})", action.count) } else { name.to_string() }
}

/// What a line says when an action can't be done, for five seconds (K1 0x0068ad60, 0x00689610).
#[derive(Debug, Default)]
pub(super) struct Reason {
    text: u32,
    left: f32,
}

const REASON: f32 = 5.0;

impl Reason {
    /// Says it from now on. Some hindrances have no words.
    pub(super) fn say(&mut self, hindrance: Hindrance) {
        let text = match hindrance {
            Hindrance::Unnamed => return,
            Hindrance::NoForcePoints => 38613,
            Hindrance::Armor => 38614,
            Hindrance::MissingItem => 38615,
            Hindrance::TooClose => 42422,
            Hindrance::FullHealth => 42498,
            Hindrance::PlayerFallen => 47936,
        };
        *self = Self { text, left: REASON };
    }

    /// Stops saying it.
    pub(super) fn forget(&mut self) {
        self.left = 0.0;
    }

    /// The text, by its place in the table of all texts, and how strong it is: it fades in the second half.
    pub(super) fn text(&mut self, seconds: f32) -> Option<(u32, f32)> {
        self.left = (self.left - seconds).max(0.0);
        (self.left > 0.0).then(|| (self.text, (2.0 * self.left / REASON).min(1.0)))
    }
}
