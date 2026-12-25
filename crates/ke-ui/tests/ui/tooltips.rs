//! When a control is explained, and where.

use ke_formats::gff::Value;
use ke_frame::{DrawItem, InterfaceView, ProgramView, Rect};
use ke_math::Vec2;
use ke_ui::{Input, Interface, Look, Row, Screen, Ui, View};

use crate::memory::{Memory, control, list, with, with_text};

/// Two buttons with an explanation, one without, and a label on the first.
struct Buttons;

impl Screen for Buttons {
    fn look(&self) -> Look {
        Look { layout: "buttons", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        ui.tooltip("ONE", "Help");
        ui.tooltip("CORNER", "Help");
    }
}

fn buttons() -> Interface {
    open(buttons_of())
}

fn open(files: Memory) -> Interface {
    let mut interface = Interface::new(files);
    interface.open(Buttons);
    interface
}

fn buttons_of() -> Memory {
    let one = control(6, 0, "ONE", [100, 100, 80, 20]);
    let two = control(6, 1, "TWO", [300, 100, 80, 20]);
    let corner = control(6, 3, "CORNER", [560, 460, 80, 20]);
    let mut label = control(4, 2, "LABEL", [100, 100, 20, 20]);
    label.set("Obj_ParentID", Value::I32(0));
    with_box(Memory::with_layout("buttons", [640, 480], vec![one, two, label, corner]))
}

/// Adds the box that explains something.
fn with_box(mut files: Memory) -> Memory {
    let text = with(with_text(control(4, 0, "tooltip", [0, 0, 146, 29]), ""), "BORDER", "DIMENSION", Value::I32(4));
    files.add_layout("tooltip8x6", [800, 600], vec![text]);
    files
}

/// Where the text on the display is. The buttons have none.
fn text(interface: &mut Interface, view: &ProgramView, inputs: &[Input], seconds: f32) -> Option<Rect> {
    let game = InterfaceView::default();
    let (list, _) = interface.frame(View::new(view, &game), inputs, seconds, [640, 480]);
    let letters = list.items.iter().filter_map(|item| match item {
        DrawItem::Quad(quad) => Some(Rect::new(quad.corners[0], quad.corners[2])),
        DrawItem::Stage(_) => None,
    });
    letters.reduce(|all, letter| Rect::new(all.min.min(letter.min), all.max.max(letter.max)))
}

fn at(x: f32, y: f32) -> Input {
    Input::PointerMoved(Vec2::new(x, y))
}

#[test]
fn a_control_is_explained_when_the_pointer_rests_on_it() {
    let (mut interface, view) = (buttons(), ProgramView::default());
    assert_eq!(text(&mut interface, &view, &[at(150.0, 110.0)], 0.9), None);
    assert_eq!(text(&mut interface, &view, &[at(151.0, 110.0)], 0.9), None, "it moved again");
    let place = text(&mut interface, &view, &[], 0.1).expect("an explanation");
    // Four letters begin 15 and a frame of 4 away from the pointer. The box is 10 wider than it has to be at most.
    assert_eq!((place.max - place.min, place.min.y), (Vec2::new(40.0, 16.0), 110.0 + 15.0 + 4.0));
    assert!((151.0 + 15.0 + 4.0..=151.0 + 15.0 + 4.0 + 10.0).contains(&place.min.x), "{place:?}");
    // It stays where it is while the pointer moves on the control, and goes away with it.
    assert_eq!(text(&mut interface, &view, &[at(170.0, 112.0)], 0.0), Some(place));
    assert_eq!(text(&mut interface, &view, &[at(400.0, 300.0)], 2.0), None);
    assert_eq!(text(&mut interface, &view, &[at(310.0, 110.0)], 2.0), None, "the other button has no explanation");
}

#[test]
fn a_held_key_explains_at_once() {
    // Row 25 is the action, and number 90 the key Pause.
    let table: String = (0..26).map(|row| format!("{row} {} 0\n", if row == 25 { 90 } else { 9 })).collect();
    let mut files = buttons_of();
    files.tables.insert("keymap", Box::leak(format!("language0 disabled\n{table}").into_boxed_str()));
    let (mut interface, view) = (open(files), ProgramView::default());
    let key = Input::KeyDown { key: 0xC5, is_repeat: false };
    assert_eq!(text(&mut interface, &view, &[at(150.0, 110.0)], 0.01), None);
    assert!(text(&mut interface, &view, &[key], 0.01).is_some());
}

#[test]
fn a_label_is_explained_like_the_button_it_lies_on() {
    let (mut interface, view) = (buttons(), ProgramView::default());
    assert!(text(&mut interface, &view, &[at(105.0, 110.0)], 1.0).is_some());
}

#[test]
fn after_a_click_there_is_no_explanation() {
    let (mut interface, view) = (buttons(), ProgramView::default());
    text(&mut interface, &view, &[at(150.0, 110.0)], 1.0);
    assert_eq!(text(&mut interface, &view, &[Input::ButtonDown, Input::ButtonUp], 0.0), None);
    assert_eq!(text(&mut interface, &view, &[at(151.0, 110.0)], 2.0), None);
    text(&mut interface, &view, &[at(400.0, 300.0)], 0.0);
    assert!(text(&mut interface, &view, &[at(151.0, 110.0)], 1.0).is_some());
}

#[test]
fn an_explanation_stays_on_the_display() {
    let (mut interface, view) = (buttons(), ProgramView::default());
    let place = text(&mut interface, &view, &[at(630.0, 470.0)], 1.0).expect("an explanation");
    // The frame of 4 around it ends 2 before the edge.
    assert_eq!(place.max.y, 480.0 - 2.0 - 4.0);
    assert!((640.0 - 2.0 - 4.0 - 10.0..=640.0 - 2.0 - 4.0).contains(&place.max.x), "{place:?}");
}

#[test]
fn explanations_can_be_switched_off() {
    let (mut interface, mut view) = (buttons(), ProgramView::default());
    view.settings.feedback.tooltips = false;
    assert_eq!(text(&mut interface, &view, &[at(150.0, 110.0)], 5.0), None);
}

/// A list of rows without any text, whose explanation is as long as the row is far down.
struct Rows;

impl Screen for Rows {
    fn look(&self) -> Look {
        Look { layout: "list", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        ui.list("LIST", &[Row::new(""), Row::new(""), Row::new("")]);
        if let Some(row) = ui.hovered_row("LIST") {
            ui.tooltip("LIST", "x".repeat(row + 1));
        }
    }
}

#[test]
fn every_row_of_a_list_has_an_explanation_of_its_own() {
    let rows = list(0, "LIST", [100, 100, 210, 60], 4);
    let mut interface = Interface::new(with_box(Memory::with_layout("list", [640, 480], vec![rows])));
    interface.open(Rows);
    let view = ProgramView::default();
    let width = |place: Option<Rect>| place.map(|place| place.max.x - place.min.x);
    assert_eq!(width(text(&mut interface, &view, &[at(150.0, 110.0)], 1.0)), Some(10.0));
    assert_eq!(width(text(&mut interface, &view, &[at(152.0, 112.0)], 0.0)), Some(10.0));
    assert_eq!(width(text(&mut interface, &view, &[at(152.0, 150.0)], 0.5)), None, "it is another row");
    assert_eq!(width(text(&mut interface, &view, &[], 0.5)), Some(30.0));
}
