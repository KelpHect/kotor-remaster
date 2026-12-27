use std::time::{Duration, Instant};

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::UI::Input::XboxController::{
    XINPUT_GAMEPAD, XINPUT_STATE, XINPUT_VIBRATION, XInputGetState, XInputSetState,
};

/// What a game controller says at a moment.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pad {
    /// The buttons that are down, one bit each: see [`PadKey`].
    buttons: u16,
    /// How far the triggers are pulled, from 0 to 1: left and right.
    pub triggers: [f32; 2],
    /// Where the left stick is: to the right and upwards, at most 1 long.
    pub left_stick: [f32; 2],
    /// The same for the right stick.
    pub right_stick: [f32; 2],
}

/// A button of a game controller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[expect(missing_docs, reason = "nothing to add")]
#[repr(u16)]
pub enum PadKey {
    Up = 0x0001,
    Down = 0x0002,
    Left = 0x0004,
    Right = 0x0008,
    Start = 0x0010,
    Back = 0x0020,
    /// The left stick, pressed.
    LeftStick = 0x0040,
    RightStick = 0x0080,
    LeftShoulder = 0x0100,
    RightShoulder = 0x0200,
    A = 0x1000,
    B = 0x2000,
    X = 0x4000,
    Y = 0x8000,
}

/// The game controllers that are connected.
#[derive(Debug, Default)]
pub struct Pads {
    /// The one that is asked, by its number.
    in_use: Option<u32>,
    /// When it was looked last whether there is one.
    searched: Option<Instant>,
    /// How strong its motors are now.
    shaking: [u16; 2],
}

/// How often it is looked for a new controller. Asking for one that isn't there takes up to a millisecond.
const SEARCH: Duration = Duration::from_secs(2);

impl Pad {
    /// Whether a button is down.
    pub fn is_down(&self, key: PadKey) -> bool {
        self.buttons & key as u16 != 0
    }

    /// A controller on which nothing but these buttons is down.
    pub fn holding(keys: &[PadKey]) -> Self {
        Self { buttons: keys.iter().fold(0, |all, key| all | *key as u16), ..Self::default() }
    }

    fn new(pad: &XINPUT_GAMEPAD) -> Self {
        Self {
            buttons: pad.wButtons.0,
            triggers: [pad.bLeftTrigger, pad.bRightTrigger].map(|pull| rest(f32::from(pull) / 255.0, 0.12)),
            left_stick: stick([pad.sThumbLX, pad.sThumbLY], 0.24),
            right_stick: stick([pad.sThumbRX, pad.sThumbRY], 0.27),
        }
    }
}

impl Pads {
    /// What the first connected controller says now. `None` without one.
    pub fn read(&mut self) -> Option<Pad> {
        if let Some(pad) = self.in_use.and_then(ask) {
            return Some(pad);
        }
        self.in_use = None;
        if self.searched.is_some_and(|last| last.elapsed() < SEARCH) {
            return None;
        }
        self.searched = Some(Instant::now());
        let (number, pad) = (0..4).find_map(|number| Some((number, ask(number)?)))?;
        self.in_use = Some(number);
        self.shaking = [0; 2];
        Some(pad)
    }

    /// Lets both motors of the controller run, the heavy one on the left and the light one on the right, each with a strength
    /// from 0 to 1. They run until they are told something else.
    pub fn shake(&mut self, strengths: [f32; 2]) {
        let shaking = strengths.map(|strength| (strength.clamp(0.0, 1.0) * f32::from(u16::MAX)) as u16);
        let Some(number) = self.in_use.filter(|_| self.shaking != shaking) else { return };
        self.shaking = shaking;
        let [left, right] = shaking;
        let vibration = XINPUT_VIBRATION { wLeftMotorSpeed: left, wRightMotorSpeed: right };
        // SAFETY: `vibration` is valid for the call. One that is gone meanwhile says so, and nothing depends on that.
        unsafe { XInputSetState(number, &vibration) };
    }
}

impl Drop for Pads {
    /// Nothing shakes on after the program.
    fn drop(&mut self) {
        self.shake([0.0; 2]);
    }
}

fn ask(number: u32) -> Option<Pad> {
    let mut state = XINPUT_STATE::default();
    // SAFETY: `state` is valid for the call.
    let result = unsafe { XInputGetState(number, &mut state) };
    (result == ERROR_SUCCESS.0).then(|| Pad::new(&state.Gamepad))
}

/// Leaves out the first part of a way, in which worn sticks and triggers never quite rest.
fn rest(value: f32, dead: f32) -> f32 {
    ((value - dead) / (1.0 - dead)).clamp(0.0, 1.0)
}

/// The place of a stick from its two axes. The dead part in the middle is a circle, as the way of the stick is.
fn stick(axes: [i16; 2], dead: f32) -> [f32; 2] {
    let axes = axes.map(|axis| f32::from(axis) / 32767.0);
    let length = axes[0].hypot(axes[1]);
    if length <= dead { [0.0; 2] } else { axes.map(|axis| axis / length * rest(length, dead)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_worn_stick_rests_and_a_full_one_is_1_long() {
        assert_eq!(stick([3000, -5000], 0.24), [0.0; 2]);
        assert_eq!(stick([0, i16::MAX], 0.24), [0.0, 1.0]);
        let corner = stick([i16::MIN, i16::MIN], 0.24);
        assert!((corner[0].hypot(corner[1]) - 1.0).abs() < 1e-5 && corner[0] < -0.7, "{corner:?}");
        let near = stick([9000, 0], 0.24);
        assert!((0.0..0.1).contains(&near[0]), "it starts slowly: {near:?}");
    }

    #[test]
    fn buttons_have_their_bits() {
        let pad = Pad { buttons: 0x9001, ..Pad::default() };
        let down = [PadKey::Up, PadKey::A, PadKey::Y, PadKey::B].map(|key| pad.is_down(key));
        assert_eq!(down, [true, true, true, false]);
    }
}
