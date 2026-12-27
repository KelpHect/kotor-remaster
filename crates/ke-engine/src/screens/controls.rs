use ke_frame::Settings;
use ke_math::Vec2;
use ke_platform::{Event, Key, MouseButton, Pad, PadKey};
use ke_ui::{Input, PadButton};

/// Turns what happens to the window and to the controller into what the screens understand.
#[derive(Debug)]
pub struct Controls {
    /// The keys that are down, by their scan codes.
    keys: [bool; 256],
    /// The window has the keyboard.
    is_focused: bool,
    /// Where the pointer is on the display.
    pointer: Option<Vec2>,
    /// How far the mouse has moved since the last frame, in its own counts.
    mouse: [i32; 2],
    /// The main button of the mouse is down.
    is_pressed: bool,
    /// The keys that went down in this frame.
    pressed: Vec<u8>,
    /// Whether the main button of the mouse went down in it, and the other one.
    clicked: [bool; 2],
    /// The controller in the frame before.
    last_pad: Pad,
    pad: Pad,
    /// A controller is there.
    has_pad: bool,
    /// The left stick steers the leader or a swoop.
    pub steers: bool,
    /// The stick did that in the frame before.
    has_steered: bool,
    /// The buttons of the controller that are down, and when each of them repeats.
    held: Vec<(PadButton, f32)>,
}

/// What the player did in a frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deeds {
    /// For the screens.
    pub inputs: Vec<Input>,
    /// The player wants to see no more of a movie.
    pub skips: bool,
    /// The window covers the display since now, or doesn't any more.
    pub covers_display: Option<bool>,
}

/// How long a button of the controller is held until it repeats, and how long between two repetitions, in seconds.
const FIRST_REPEAT: f32 = 0.4;
const NEXT_REPEAT: f32 = 0.1;

/// How far a stick is pushed to count as a button.
const PUSHED: f32 = 0.5;

const ESCAPE: Key = Key(0x01);

/// The buttons of the controller by their names here and there.
const BUTTONS: [(PadKey, PadButton); 14] = [
    (PadKey::A, PadButton::A),
    (PadKey::B, PadButton::B),
    (PadKey::X, PadButton::X),
    (PadKey::Y, PadButton::Y),
    (PadKey::Start, PadButton::Start),
    (PadKey::Back, PadButton::Back),
    (PadKey::LeftShoulder, PadButton::LeftShoulder),
    (PadKey::RightShoulder, PadButton::RightShoulder),
    (PadKey::LeftStick, PadButton::LeftStick),
    (PadKey::RightStick, PadButton::RightStick),
    (PadKey::Up, PadButton::Up),
    (PadKey::Down, PadButton::Down),
    (PadKey::Left, PadButton::Left),
    (PadKey::Right, PadButton::Right),
];

impl Default for Controls {
    fn default() -> Self {
        Self {
            keys: [false; 256],
            is_focused: true,
            pointer: None,
            mouse: [0; 2],
            is_pressed: false,
            pressed: Vec::new(),
            clicked: [false; 2],
            last_pad: Pad::default(),
            pad: Pad::default(),
            has_pad: false,
            steers: false,
            has_steered: false,
            held: Vec::new(),
        }
    }
}

impl Controls {
    /// Whether the player works with another window.
    pub fn is_away(&self) -> bool {
        !self.is_focused
    }

    /// Whether a key is down, by its scan code.
    pub fn is_down(&self, key: u8) -> bool {
        self.keys[usize::from(key)]
    }

    pub fn pointer(&self) -> Option<Vec2> {
        self.pointer
    }

    pub fn mouse(&self) -> [i32; 2] {
        self.mouse
    }

    /// Whether a key has just gone down, by its scan code.
    pub fn went_down(&self, key: u8) -> bool {
        self.pressed.contains(&key)
    }

    /// Whether the main button of the mouse has just gone down, and the other one.
    pub fn is_clicked(&self) -> [bool; 2] {
        self.clicked
    }

    /// Whether a button of the controller has just gone down.
    pub fn pad_went_down(&self, key: PadKey) -> bool {
        self.pad.is_down(key) && !self.last_pad.is_down(key)
    }

    /// Whether the main button of the mouse is down.
    pub fn is_pressed(&self) -> bool {
        self.is_pressed
    }

    pub fn pad(&self) -> Pad {
        self.pad
    }

    /// Takes in what happened since the last frame, `seconds` ago.
    pub fn take_in(&mut self, events: &[Event], pad: Option<Pad>, settings: &Settings, seconds: f32) -> Deeds {
        let mut deeds = Deeds::default();
        self.mouse = [0; 2];
        (self.clicked, self.last_pad) = ([false; 2], self.pad);
        self.pressed.clear();
        // The player may have exchanged the two main buttons.
        let (main, other) = match settings.mouse.reverse_buttons {
            true => (MouseButton::Right, MouseButton::Left),
            false => (MouseButton::Left, MouseButton::Right),
        };
        for event in events {
            let input = match *event {
                Event::PointerMoved([x, y]) => {
                    let place = Vec2::new(x as f32, y as f32);
                    self.pointer = Some(place);
                    Some(Input::PointerMoved(place))
                }
                Event::PointerLeft => {
                    self.pointer = None;
                    Some(Input::PointerLeft)
                }
                Event::MouseMoved([x, y]) => {
                    self.mouse = [self.mouse[0] + x, self.mouse[1] + y];
                    None
                }
                Event::ButtonDown(button) if button == main => {
                    (self.is_pressed, self.clicked[0]) = (true, true);
                    Some(Input::ButtonDown)
                }
                Event::ButtonDown(button) if button == other => {
                    self.clicked[1] = true;
                    Some(Input::RightButtonDown)
                }
                Event::ButtonUp(button) if button == main => {
                    self.is_pressed = false;
                    // K1 0x00405190: a movie ends when the button comes up.
                    deeds.skips = true;
                    Some(Input::ButtonUp)
                }
                Event::ButtonUp(button) if button == other => Some(Input::RightButtonUp),
                Event::Wheel(notches) => Some(Input::Wheel(notches)),
                Event::KeyDown(key) => {
                    self.keys[usize::from(key.0)] = true;
                    self.pressed.push(key.0);
                    deeds.skips |= key == ESCAPE;
                    Some(Input::KeyDown { key: key.0, is_repeat: false })
                }
                Event::KeyRepeat(key) => Some(Input::KeyDown { key: key.0, is_repeat: true }),
                Event::KeyUp(key) => {
                    self.keys[usize::from(key.0)] = false;
                    Some(Input::KeyUp(key.0))
                }
                Event::Letter(letter) => Some(Input::Letter(letter)),
                Event::Focused(is_focused) => {
                    self.is_focused = is_focused;
                    if !is_focused {
                        // Nobody tells when they come up while another window is in front.
                        (self.keys, self.is_pressed) = ([false; 256], false);
                    }
                    None
                }
                Event::CoversDisplay(covers) => {
                    deeds.covers_display = Some(covers);
                    None
                }
                Event::ButtonDown(_)
                | Event::ButtonUp(_)
                | Event::Resized(_)
                | Event::Rescaled(_)
                | Event::CloseRequested => None,
            };
            deeds.inputs.extend(input);
        }
        if self.has_pad && pad.is_none() {
            deeds.inputs.push(Input::PadGone);
        }
        self.has_pad = pad.is_some();
        // A controller acts on this program alone while its window is in front.
        self.pad = pad.filter(|_| self.is_focused).unwrap_or_default();
        let mut sticks = self.pad.left_stick.into_iter().chain(self.pad.right_stick);
        if self.steers && sticks.any(|way| way.abs() > PUSHED) {
            deeds.inputs.push(Input::PadSteers);
        }
        self.press_pad(seconds, &mut deeds);
        deeds
    }

    /// The buttons and pushed sticks of the controller that are down now.
    fn pad_buttons(&self) -> impl Iterator<Item = PadButton> {
        // While somebody walks with the stick it isn't a cross.
        let [x, y] = if self.steers { [0.0; 2] } else { self.pad.left_stick };
        let [left, right] = self.pad.triggers;
        let sticks = [
            (left > PUSHED, PadButton::LeftTrigger),
            (right > PUSHED, PadButton::RightTrigger),
            (y > PUSHED, PadButton::Up),
            (y < -PUSHED, PadButton::Down),
            (x < -PUSHED, PadButton::Left),
            (x > PUSHED, PadButton::Right),
            (self.pad.right_stick[1] > PUSHED, PadButton::ScrollUp),
            (self.pad.right_stick[1] < -PUSHED, PadButton::ScrollDown),
        ];
        let buttons = BUTTONS.map(|(key, button)| (self.pad.is_down(key), button));
        buttons.into_iter().chain(sticks).filter(|(is_down, _)| *is_down).map(|(_, button)| button)
    }

    fn press_pad(&mut self, seconds: f32, deeds: &mut Deeds) {
        let down: Vec<PadButton> = self.pad_buttons().collect();
        self.held.retain(|(button, _)| down.contains(button));
        if std::mem::replace(&mut self.has_steered, self.steers) && !self.steers {
            // A screen has opened while the player walks. The stick means nothing there until it has been let go.
            let cross = [PadButton::Up, PadButton::Down, PadButton::Left, PadButton::Right];
            let pushed = down.iter().filter(|button| cross.contains(button)).map(|button| (*button, f32::INFINITY));
            self.held.extend(pushed);
        }
        for button in down {
            if let Some((_, wait)) = self.held.iter_mut().find(|(held, _)| *held == button) {
                *wait -= seconds;
                if *wait <= 0.0 {
                    *wait = NEXT_REPEAT;
                    deeds.inputs.push(Input::PadDown { button, is_repeat: true });
                }
            } else {
                self.held.push((button, FIRST_REPEAT));
                deeds.inputs.push(Input::PadDown { button, is_repeat: false });
                deeds.skips |= matches!(button, PadButton::A | PadButton::B | PadButton::Start);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn take_in(controls: &mut Controls, events: &[Event], settings: &Settings) -> Deeds {
        controls.take_in(events, None, settings, 0.0)
    }

    #[test]
    fn the_buttons_of_the_mouse_can_change_places() {
        let click = |button| [Event::ButtonDown(button), Event::ButtonUp(button)];
        let (mut controls, mut settings) = (Controls::default(), Settings::default());
        let main = Deeds { inputs: vec![Input::ButtonDown, Input::ButtonUp], skips: true, ..Deeds::default() };
        let other = Deeds { inputs: vec![Input::RightButtonDown, Input::RightButtonUp], ..Deeds::default() };
        assert_eq!(take_in(&mut controls, &click(MouseButton::Left), &settings), main);
        assert_eq!(take_in(&mut controls, &click(MouseButton::Right), &settings), other);
        settings.mouse.reverse_buttons = true;
        assert_eq!(take_in(&mut controls, &click(MouseButton::Right), &settings), main);
        assert_eq!(take_in(&mut controls, &click(MouseButton::Left), &settings), other);
    }

    #[test]
    fn a_stick_that_steered_chooses_nothing_on_a_new_screen_until_it_is_let_go() {
        let (mut controls, settings) = (Controls { steers: true, ..Controls::default() }, Settings::default());
        let mut up = Pad::default();
        up.left_stick = [0.0, 1.0];
        let frame = |controls: &mut Controls, pad| controls.take_in(&[], Some(pad), &settings, 1.0).inputs;
        assert_eq!(frame(&mut controls, up), [Input::PadSteers]);
        controls.steers = false;
        assert_eq!([up, up, Pad::default()].map(|pad| frame(&mut controls, pad)), [[]; 3]);
        assert_eq!(frame(&mut controls, up), [Input::PadDown { button: PadButton::Up, is_repeat: false }]);
    }

    #[test]
    fn a_held_stick_repeats_and_rests_while_another_window_is_in_front() {
        let (mut controls, settings) = (Controls::default(), Settings::default());
        let mut up = Pad::default();
        up.left_stick = [0.1, 0.9];
        let mut frame = |events: &[Event]| controls.take_in(events, Some(up), &settings, 0.05).inputs;
        let press = |is_repeat| vec![Input::PadDown { button: PadButton::Up, is_repeat }];
        assert_eq!(frame(&[]), press(false));
        let later: Vec<Input> = (0..12).flat_map(|_| frame(&[])).collect();
        assert_eq!(later, [press(true), press(true), press(true)].concat(), "after 0.4, 0.5 and 0.6 seconds");
        assert_eq!(frame(&[Event::Focused(false)]), []);
        assert_eq!(frame(&[Event::Focused(true)]), press(false), "it begins anew");
    }
}
