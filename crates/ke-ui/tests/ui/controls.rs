//! What controls do, on layouts made in code.

use std::ops::Range;

use ke_frame::{DrawItem, ProgramView};
use ke_math::Vec2;
use ke_ui::{Input, Interface, Look, Screen, Sound, Ui};

use crate::memory::{Memory, control, linked, with_text};

/// Two buttons beside each other.
#[derive(Default)]
struct Buttons {
    fleeting: &'static [&'static str],
}

impl Screen for Buttons {
    fn look(&self) -> Look {
        Look { layout: "buttons", first: "ONE", fleeting: self.fleeting, ..Look::default() }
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
    let mut interface = Interface::new(two_buttons());
    interface.open(Buttons::default());
    interface
}

fn two_buttons() -> Memory {
    let one = with_text(linked(control(6, 0, "ONE", [100, 100, 80, 20]), [-1, -1, -1, 1]), "One");
    let two = with_text(linked(control(6, 1, "TWO", [300, 100, 80, 20]), [-1, -1, 0, -1]), "Two");
    Memory::with_layout("buttons", [640, 480], vec![one, two])
}

/// Whether the texts of the two buttons have the color of a lit one.
fn lit(interface: &mut Interface, inputs: &[Input]) -> [bool; 2] {
    let (list, _) = interface.frame(&ProgramView::default(), inputs, 0.0, [640, 480]);
    let lit = |side: Range<f32>| {
        list.items.iter().any(|item| {
            matches!(item, DrawItem::Quad(quad) if side.contains(&quad.corners[0].x) && quad.color[..3] == [250, 255, 0])
        })
    };
    [lit(0.0..250.0), lit(250.0..640.0)]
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

#[test]
fn a_button_stays_lit_when_the_pointer_leaves_it() {
    let mut interface = buttons();
    assert_eq!(lit(&mut interface, &[]), [true, false]);
    assert_eq!(lit(&mut interface, &[at(310.0, 110.0)]), [false, true]);
    assert_eq!(lit(&mut interface, &[at(500.0, 400.0)]), [false, true]);
}

#[test]
fn a_fleeting_button_is_lit_only_under_the_pointer() {
    let mut interface = Interface::new(two_buttons());
    interface.open(Buttons { fleeting: &["TWO"] });
    assert_eq!(lit(&mut interface, &[at(310.0, 110.0)]), [true, true]);
    // The keys still act on the first one.
    let output = frame(&mut interface, &[Input::KeyDown { key: 0x1C, is_repeat: false }]);
    assert_eq!(output.commands, [ke_frame::ProgramCommand::NewGame]);
    assert_eq!(lit(&mut interface, &[at(500.0, 400.0)]), [true, false]);
}

#[test]
fn a_button_that_comes_up_under_the_pointer_is_the_only_lit_one() {
    let mut interface = Interface::new(two_buttons());
    frame(&mut interface, &[at(310.0, 110.0)]);
    interface.open(Buttons::default());
    frame(&mut interface, &[Input::ButtonDown, at(500.0, 400.0), Input::ButtonUp]);
    assert_eq!(lit(&mut interface, &[]), [false, true]);
    assert_eq!(lit(&mut interface, &[at(110.0, 110.0)]), [true, false]);
}
