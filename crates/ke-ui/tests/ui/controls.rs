//! What controls do, on layouts made in code.

use ke_frame::ProgramView;
use ke_math::Vec2;
use ke_ui::{Input, Interface, Look, Screen, Sound, Ui};

use crate::memory::{Memory, control, linked, with_text};

/// Two buttons beside each other and a label between them that lies on the first.
struct Buttons;

impl Screen for Buttons {
    fn look(&self) -> Look {
        Look { layout: "buttons", first: "ONE", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        if ui.pressed("ONE") {
            ui.send(ke_frame::ProgramCommand::NewGame);
        }
        if ui.goes_back("TWO") {
            ui.send(ke_frame::ProgramCommand::Quit);
            ui.close();
        }
    }
}

fn buttons() -> Interface {
    let one = with_text(linked(control(6, 0, "ONE", [100, 100, 80, 20]), [-1, -1, -1, 1]), "One");
    let two = with_text(linked(control(6, 1, "TWO", [300, 100, 80, 20]), [-1, -1, 0, -1]), "Two");
    let mut interface = Interface::new(Memory::with_layout("buttons", [640, 480], vec![one, two]));
    interface.open(Buttons);
    interface
}

fn frame(interface: &mut Interface, inputs: &[Input]) -> ke_ui::Output {
    interface.frame(&ProgramView::default(), inputs, 0.0, [640, 480]).1
}

fn at(x: f32, y: f32) -> Input {
    Input::PointerMoved(Vec2::new(x, y))
}

#[test]
fn a_click_presses_the_button_under_the_pointer() {
    let mut interface = buttons();
    let output = frame(&mut interface, &[at(110.0, 110.0), Input::ButtonDown, Input::ButtonUp]);
    assert_eq!(output.commands, [ke_frame::ProgramCommand::NewGame]);
    assert_eq!(output.sounds, [Sound::CLICK], "it was lit already when the screen opened");
    let output = frame(&mut interface, &[at(310.0, 110.0), Input::ButtonDown, at(500.0, 400.0), Input::ButtonUp]);
    assert_eq!(output.commands, [], "the button came up somewhere else");
    assert_eq!(output.sounds, [Sound::ENTER]);
}

#[test]
fn arrows_follow_the_links_and_enter_presses() {
    const RIGHT: u8 = 0xCD;
    const ENTER: u8 = 0x1C;
    let mut interface = buttons();
    let key = |key| Input::KeyDown { key, is_repeat: false };
    let output = frame(&mut interface, &[key(RIGHT), key(RIGHT), key(ENTER)]);
    assert_eq!(output.commands, [ke_frame::ProgramCommand::Quit]);
    assert_eq!(output.sounds, [Sound::ENTER, Sound::CLICK], "there is nothing to the right of the second button");
    assert!(!interface.is_open());
}

#[test]
fn escape_goes_back() {
    let mut interface = buttons();
    let output = frame(&mut interface, &[Input::KeyDown { key: 0x01, is_repeat: false }]);
    assert_eq!(output.commands, [ke_frame::ProgramCommand::Quit]);
}
