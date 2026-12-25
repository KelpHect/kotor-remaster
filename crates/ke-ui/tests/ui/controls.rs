//! What controls do, on layouts made in code.

use std::ops::Range;

use ke_frame::{DrawItem, ProgramCommand};
use ke_math::{Vec2, Vec3};
use ke_ui::{Adjust, Direction, Extent, Input, Interface, Look, Screen, Sound, Ui};

use crate::memory::{self, Memory, control, linked, with_text};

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
            ui.send(ProgramCommand::NewGame);
        }
        if ui.goes_back("TWO") {
            ui.send(ProgramCommand::Quit);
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
    let (list, _) = memory::frame(interface, inputs, 0.0, [640, 480]);
    let lit = |side: Range<f32>| {
        list.items.iter().any(|item| {
            matches!(item, DrawItem::Quad(quad) if side.contains(&quad.corners[0].x) && quad.color[..3] == [250, 255, 0])
        })
    };
    [lit(0.0..250.0), lit(250.0..640.0)]
}

fn frame(interface: &mut Interface, inputs: &[Input]) -> ke_ui::Output {
    memory::frame(interface, inputs, 0.0, [640, 480]).1
}

fn at(x: f32, y: f32) -> Input {
    Input::PointerMoved(Vec2::new(x, y))
}

#[test]
fn a_click_presses_the_button_under_the_pointer() {
    let mut interface = buttons();
    let output = frame(&mut interface, &[at(110.0, 110.0), Input::ButtonDown, Input::ButtonUp]);
    assert_eq!(output.program, [ProgramCommand::NewGame]);
    assert_eq!(output.sounds, [Sound::CLICK], "it was lit already when the screen opened");
    let output = frame(&mut interface, &[at(310.0, 110.0), Input::ButtonDown, at(500.0, 400.0), Input::ButtonUp]);
    assert_eq!(output.program, [], "the button came up somewhere else");
    assert_eq!(output.sounds, [Sound::ENTER]);
}

#[test]
fn arrows_follow_the_links_and_enter_presses() {
    const RIGHT: u8 = 0xCD;
    const ENTER: u8 = 0x1C;
    let mut interface = buttons();
    let key = |key| Input::KeyDown { key, is_repeat: false };
    let output = frame(&mut interface, &[key(RIGHT), key(RIGHT), key(ENTER)]);
    assert_eq!(output.program, [ProgramCommand::Quit]);
    assert_eq!(output.sounds, [Sound::ENTER, Sound::CLICK], "there is nothing to the right of the second button");
    assert!(!interface.is_open());
}

#[test]
fn escape_goes_back() {
    let mut interface = buttons();
    let output = frame(&mut interface, &[Input::KeyDown { key: 0x01, is_repeat: false }]);
    assert_eq!(output.program, [ProgramCommand::Quit]);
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
    assert_eq!(output.program, [ProgramCommand::NewGame]);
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

/// Two buttons that lead to each other in a circle, the first of which can't be used after a while.
#[derive(Default)]
struct Circle {
    beyond: Option<Direction>,
    is_dead: bool,
    place: Option<Extent>,
}

impl Screen for Circle {
    fn look(&self) -> Look {
        Look { layout: "buttons", first: "ONE", ..Look::default() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.connect("TWO", Direction::Right, "ONE");
        layout.press_sound("TWO", Sound::PROMPT);
    }

    fn update(&mut self, ui: &mut Ui) {
        self.beyond = ui.beyond("TWO").or(self.beyond);
        self.is_dead |= ui.pressed("TWO");
        self.place = ui.place_on_display("TWO");
        ui.name("ONE", format!("{:?} {:?}", self.beyond, self.place));
        if self.is_dead {
            ui.disable("ONE");
            ui.disable("TWO");
            ui.color("ONE", Vec3::new(0.0, 0.0, 1.0));
        }
    }
}

fn circle() -> Interface {
    let mut interface = Interface::new(two_buttons());
    interface.open(Circle::default());
    interface
}

#[test]
fn a_screen_can_connect_its_controls_anew_and_hears_of_arrows_that_lead_nowhere() {
    const RIGHT: Input = Input::KeyDown { key: 0xCD, is_repeat: false };
    const UP: Input = Input::KeyDown { key: 0xC8, is_repeat: false };
    let mut interface = circle();
    let mut active = |inputs: &[Input]| {
        frame(&mut interface, inputs);
        let nodes = interface.describe();
        let active = nodes.iter().find(|node| node.is_active).map(|node| node.tag.clone());
        (active, nodes[0].name.starts_with("Some(Up)"))
    };
    assert_eq!(active(&[RIGHT]), (Some("TWO".into()), false));
    assert_eq!(active(&[RIGHT]), (Some("ONE".into()), false));
    assert_eq!(active(&[UP]), (Some("ONE".into()), false), "only the second button was asked for");
    assert_eq!(active(&[RIGHT, UP]), (Some("TWO".into()), true));
}

#[test]
fn a_button_can_sound_differently() {
    let mut interface = circle();
    let output = frame(&mut interface, &[at(310.0, 110.0), Input::ButtonDown, Input::ButtonUp]);
    assert_eq!(output.sounds, [Sound::ENTER, Sound::PROMPT]);
}

#[test]
fn a_dead_button_is_dim_unless_its_screen_gives_it_a_color() {
    let mut interface = circle();
    let (list, _) = memory::frame(
        &mut interface,
        &[at(310.0, 110.0), Input::ButtonDown, Input::ButtonUp, at(110.0, 110.0)],
        0.0,
        [640, 480],
    );
    let mut colors: Vec<[u8; 4]> = Vec::new();
    for item in &list.items {
        if let DrawItem::Quad(quad) = item {
            colors.push(quad.color);
        }
    }
    colors.dedup();
    assert_eq!(colors, [[0, 0, 255, 255], [0, 84, 125, 255]], "and none of them is lit");
}

#[test]
fn a_screen_knows_where_its_controls_are_on_the_display() {
    let mut interface = circle();
    // 1280 by 720 units; the page of 640 by 480 lies in the middle.
    memory::frame(&mut interface, &[], 0.0, [2560, 1440]);
    let place = Extent::new(320 + 300, 120 + 100, 80, 20);
    assert_eq!(interface.describe()[0].name, format!("None {:?}", Some(place)));
}

#[test]
fn a_fleeting_button_can_have_the_keys_without_being_lit() {
    let mut interface = Interface::new(two_buttons());
    interface.open(Buttons { fleeting: &["ONE", "TWO"] });
    let key = |key| Input::KeyDown { key, is_repeat: false };
    assert_eq!(lit(&mut interface, &[]), [false, false]);
    assert_eq!(frame(&mut interface, &[key(0x1C)]).program, [ProgramCommand::NewGame]);
    assert_eq!(lit(&mut interface, &[key(0xCD)]), [false, true], "the player has come to it with the keys");
}

/// A page over which the two buttons lie for as long as it says so.
struct Page;

impl Screen for Page {
    fn look(&self) -> Look {
        Look { layout: "page", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        ui.open_once(Buttons::default());
    }
}

#[test]
fn a_screen_can_say_again_and_again_that_another_one_is_open() {
    let mut files = two_buttons();
    files.add_layout("page", [640, 480], vec![]);
    let mut interface = Interface::new(files);
    interface.open(Page);
    for _ in 0..2 {
        frame(&mut interface, &[]);
        assert_eq!(interface.open_layouts().collect::<Vec<&str>>(), ["page", "buttons"]);
    }
}
