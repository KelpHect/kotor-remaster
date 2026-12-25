//! What the mouse can do with buttons besides pressing them, on a layout made in code.

use ke_formats::gff::{Struct, Value};
use ke_frame::{DrawItem, DrawList, ImageId, Rect};
use ke_math::Vec2;
use ke_ui::{Adjust, Input, Interface, Look, Screen, Ui};

use crate::memory::{self, Memory, control, with, with_text};

/// A card with a number on it that can be taken away, one that can't, and a table to put them on.
#[derive(Default)]
struct Cards {
    seen: Vec<String>,
}

impl Screen for Cards {
    fn look(&self) -> Look {
        Look { layout: "cards", ..Look::default() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        layout.lay_on("NUMBER", "CARD");
        layout.loosen("CARD");
        layout.glow("CARD");
        layout.glow("OTHER");
    }

    fn update(&mut self, ui: &mut Ui) {
        for tag in ["CARD", "OTHER"] {
            if ui.pressed_twice(tag) {
                self.seen.push(format!("{tag} twice"));
            }
            if ui.pressed(tag) {
                self.seen.push(tag.to_owned());
            }
            if ui.right_pressed(tag) {
                self.seen.push(format!("{tag} right"));
            }
            if let Some(over) = ui.dropped(tag) {
                self.seen.push(format!("{tag} on {over}"));
            }
        }
        ui.name("TABLE", self.seen.join(", "));
    }
}

const TABLE: [i32; 4] = [300, 100, 200, 200];

fn cards() -> Memory {
    let filled =
        |card: Struct, state, picture: &str| with(card, state, "FILL", Value::ResRef(picture.as_bytes().into()));
    let card = filled(control(6, 0, "CARD", [100, 100, 60, 60]), "BORDER", "card");
    let other = filled(control(6, 1, "OTHER", [200, 100, 60, 60]), "BORDER", "other");
    let other = filled(other, "HILIGHT", "light");
    let number = with_text(control(4, 2, "NUMBER", [110, 110, 40, 40]), "7");
    let mut files = Memory::with_layout("cards", [640, 480], vec![card, other, number, control(4, 3, "TABLE", TABLE)]);
    for picture in ["card", "other", "light"] {
        files.images.insert(picture.into(), [60, 60]);
    }
    files
}

fn open() -> Interface {
    let mut interface = Interface::new(cards());
    interface.open(Cards::default());
    interface
}

fn frame(interface: &mut Interface, inputs: &[Input]) -> DrawList {
    memory::frame(interface, inputs, 0.0, [640, 480]).0
}

fn at(x: f32, y: f32) -> Input {
    Input::PointerMoved(Vec2::new(x, y))
}

/// What the screen has seen so far.
fn seen(interface: &Interface) -> String {
    interface.describe().into_iter().find(|node| node.tag == "TABLE").map(|node| node.name).unwrap_or_default()
}

/// Where a picture is drawn.
fn places(list: &DrawList, image: ImageId) -> Vec<Rect> {
    let place = |item: &DrawItem| match item {
        DrawItem::Quad(quad) if quad.image == Some(image) => Some(Rect::new(quad.corners[0], quad.corners[2])),
        _ => None,
    };
    list.items.iter().filter_map(place).collect()
}

#[test]
fn the_second_of_two_quick_clicks_is_told() {
    let mut interface = open();
    let click = [Input::ButtonDown, Input::ButtonUp];
    frame(&mut interface, &[at(230.0, 130.0)]);
    frame(&mut interface, &click);
    assert_eq!(seen(&interface), "OTHER");
    frame(&mut interface, &click);
    assert_eq!(seen(&interface), "OTHER, OTHER twice, OTHER");
}

#[test]
fn the_right_button_and_a_label_act_on_the_button_below() {
    let mut interface = open();
    frame(&mut interface, &[at(130.0, 130.0), Input::RightButtonDown]);
    assert_eq!(seen(&interface), "CARD right", "the number lies on the card");
    frame(&mut interface, &[at(400.0, 150.0), Input::RightButtonDown]);
    assert_eq!(seen(&interface), "CARD right", "the table is no button");
}

#[test]
fn a_loose_button_follows_the_mouse_and_is_let_go_over_something() {
    let mut interface = open();
    let card = cards().id("card");
    let home = Rect::new(Vec2::new(100.0, 100.0), Vec2::new(160.0, 160.0));
    // A hand that shakes a little doesn't take it.
    let list = frame(&mut interface, &[at(130.0, 130.0), Input::ButtonDown, at(142.0, 118.0)]);
    assert_eq!(places(&list, card), [home]);
    let list = frame(&mut interface, &[at(143.0, 130.0)]);
    let copy = Rect::new(Vec2::new(113.0, 100.0), Vec2::new(173.0, 160.0));
    assert_eq!(places(&list, card), [home, copy], "the pointer is in the middle of the copy");
    assert_eq!(places(&list, ImageId(0)).len(), 2, "its number goes with it");
    frame(&mut interface, &[at(400.0, 150.0), Input::ButtonUp]);
    assert_eq!(seen(&interface), "CARD on TABLE", "and it isn't pressed");
    let list = frame(&mut interface, &[]);
    assert_eq!(places(&list, card), [home]);
    // Over nothing, nothing happens. The other button stays where it is.
    memory::frame(&mut interface, &[], 1.0, [640, 480]);
    frame(&mut interface, &[at(130.0, 130.0), Input::ButtonDown, at(20.0, 20.0), Input::ButtonUp]);
    frame(&mut interface, &[at(230.0, 130.0), Input::ButtonDown, at(400.0, 150.0), Input::ButtonUp]);
    assert_eq!(seen(&interface), "CARD on TABLE");
}

#[test]
fn a_button_can_glow_over_its_usual_look() {
    let mut interface = open();
    let (other, light) = (cards().id("other"), cards().id("light"));
    let list = frame(&mut interface, &[]);
    assert_eq!((places(&list, other).len(), places(&list, light).len()), (1, 0));
    let list = frame(&mut interface, &[at(230.0, 130.0)]);
    assert_eq!((places(&list, other).len(), places(&list, light).len()), (1, 1));
}
