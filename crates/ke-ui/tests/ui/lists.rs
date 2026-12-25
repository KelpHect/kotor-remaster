//! How lists spread, choose and scroll their rows, on a layout made in code.

use ke_frame::{DrawItem, ImageId, Rect};
use ke_math::Vec2;
use ke_ui::{Adjust, Input, Interface, Look, Row, Screen, Sound, Ui};

use crate::memory::{self, Memory, list};

/// Button and label, by their numbers in layouts.
const BUTTON: i32 = 6;
const LABEL: i32 = 4;

const DOWN: u8 = 0xD0;
const UP: u8 = 0xC8;

/// Shows rows in a list, and says in its name what was pressed and what is chosen.
#[derive(Default)]
struct Rows {
    rows: Vec<Row>,
    pressed: String,
    needs_click: bool,
    is_uneven: bool,
    whole_rows: bool,
    /// Whether the row that is pressed goes away.
    shrinks: bool,
}

impl Screen for Rows {
    fn look(&self) -> Look {
        Look { layout: "list", first: "LIST", ..Look::default() }
    }

    fn adjust(&self, layout: &mut Adjust) {
        if self.needs_click {
            layout.choose_by_click("LIST");
        }
        if self.is_uneven {
            layout.uneven("LIST");
        }
        if self.whole_rows {
            layout.whole_rows("LIST");
        }
        if self.shrinks {
            layout.stay("LIST");
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        if let Some(row) = ui.list("LIST", &self.rows) {
            self.pressed.push_str(&row.to_string());
            if self.shrinks {
                self.rows.remove(row);
                ui.list("LIST", &self.rows);
            }
        }
        let chosen = ui.chosen("LIST").map_or("none".into(), |row| row.to_string());
        ui.name("LIST", format!("pressed {}, chosen {chosen}", self.pressed));
    }
}

/// A list 210 wide and `height` tall at (0, 0), whose rows are 20 tall.
fn open(kind: i32, height: i32, rows: Vec<Row>) -> Interface {
    open_with(kind, height, Rows { rows, ..Rows::default() })
}

fn open_with(kind: i32, height: i32, rows: Rows) -> Interface {
    let mut files = Memory::with_layout("list", [640, 480], vec![list(0, "LIST", [0, 0, 210, height], kind)]);
    files.images.insert("arrow".into(), [10, 10]);
    let mut interface = Interface::new(files);
    interface.open(rows);
    interface
}

fn frame(interface: &mut Interface, inputs: &[Input], seconds: f32) -> (Vec<Rect>, Vec<Sound>) {
    let (list, output) = memory::frame(interface, inputs, seconds, [640, 480]);
    let place = |item: &DrawItem| {
        let DrawItem::Quad(quad) = item else { return None };
        // The last digits differ from letter to letter.
        let round = |corner: Vec2| Vec2::new((corner.x * 100.0).round(), (corner.y * 100.0).round()) / 100.0;
        (quad.image == Some(ImageId(0))).then(|| Rect::new(round(quad.corners[0]), round(quad.corners[2])))
    };
    (list.items.iter().filter_map(place).collect(), output.sounds)
}

fn numbered(count: usize) -> Vec<Row> {
    (0..count).map(|number| Row::new((number % 10).to_string())).collect()
}

fn state(interface: &Interface) -> String {
    interface.describe()[0].name.clone()
}

fn key(key: u8) -> Input {
    Input::KeyDown { key, is_repeat: false }
}

fn at(x: f32, y: f32) -> Input {
    Input::PointerMoved(Vec2::new(x, y))
}

/// Tops of the rows' texts, less the 2 pixels by which a letter of 16 is centred in a row of 20.
fn tops(places: &[Rect]) -> Vec<f32> {
    places.iter().map(|place| place.min.y).collect()
}

#[test]
fn what_is_left_over_is_shared_among_the_rows_of_a_page() {
    // Three rows of 20 fit into 71; 11 are left, 3 for each row and one more for the first two.
    let (places, _) = frame(&mut open(BUTTON, 71, numbered(3)), &[], 0.0);
    assert_eq!(tops(&places), [4.0, 28.0, 51.5], "rows 24, 24 and 23 tall, their letters in the middle");
}

#[test]
fn keys_choose_rows_and_scroll_to_them() {
    let mut interface = open(BUTTON, 60, numbered(10));
    frame(&mut interface, &[], 0.0);
    assert_eq!(state(&interface), "pressed , chosen 0", "a list that has the keys has a chosen row");
    let (_, sounds) = frame(&mut interface, &[key(DOWN), key(DOWN), key(DOWN)], 0.0);
    assert_eq!(sounds, [Sound::ENTER; 3]);
    let (places, _) = frame(&mut interface, &[key(0x1C)], 0.0);
    assert_eq!(state(&interface), "pressed 3, chosen 3");
    // The row above and the row below the page touch it, and are cut off by it.
    assert_eq!(tops(&places), [2.0, 22.0, 42.0], "the rows 1 to 3");
    frame(&mut interface, &[key(UP); 5], 0.0);
    assert_eq!(state(&interface), "pressed 3, chosen 0", "a list that doesn't loop stops at its first row");
}

#[test]
fn the_pointer_chooses_and_a_click_presses() {
    let mut interface = open(BUTTON, 60, numbered(10));
    frame(&mut interface, &[at(50.0, 45.0)], 0.0);
    assert_eq!(state(&interface), "pressed , chosen 2");
    frame(&mut interface, &[Input::ButtonDown, at(50.0, 5.0), Input::ButtonUp], 0.0);
    assert_eq!(
        state(&interface),
        "pressed , chosen 2",
        "the button came up over another row, which isn't chosen by it"
    );
    frame(&mut interface, &[at(50.0, 6.0), Input::ButtonDown, Input::ButtonUp], 0.0);
    assert_eq!(state(&interface), "pressed 0, chosen 0");
}

#[test]
fn a_list_can_want_a_click_to_choose_and_two_to_press() {
    let rows = Rows { rows: numbered(3), needs_click: true, ..Rows::default() };
    let mut interface = open_with(BUTTON, 60, rows);
    let click = [Input::ButtonDown, Input::ButtonUp];
    frame(&mut interface, &[at(50.0, 45.0)], 0.0);
    assert_eq!(state(&interface), "pressed , chosen 0");
    frame(&mut interface, &click, 0.0);
    assert_eq!(state(&interface), "pressed , chosen 2");
    // Too late for a double click, and then in time.
    frame(&mut interface, &[], 0.6);
    frame(&mut interface, &click, 0.0);
    assert_eq!(state(&interface), "pressed , chosen 2");
    frame(&mut interface, &[], 0.4);
    frame(&mut interface, &click, 0.0);
    assert_eq!(state(&interface), "pressed 2, chosen 2");
    // The third click begins anew, and two clicks far from each other are none.
    frame(&mut interface, &click, 0.0);
    frame(&mut interface, &[at(80.0, 45.0)], 0.0);
    frame(&mut interface, &click, 0.0);
    assert_eq!(state(&interface), "pressed 2, chosen 2");
}

#[test]
fn the_wheel_and_the_bar_scroll() {
    let mut interface = open(BUTTON, 60, numbered(10));
    frame(&mut interface, &[at(50.0, 5.0), Input::Wheel(-1.0), Input::Wheel(-0.5), Input::Wheel(-0.5)], 0.0);
    assert_eq!(state(&interface), "pressed , chosen 2", "two notches, and the pointer is over the third row now");
    // The lower arrow of the bar, held: once at once, then after half a second and every tenth of one.
    frame(&mut interface, &[at(205.0, 55.0), Input::ButtonDown], 0.0);
    frame(&mut interface, &[], 0.45);
    frame(&mut interface, &[], 0.1);
    frame(&mut interface, &[], 0.1);
    frame(&mut interface, &[Input::ButtonUp, at(50.0, 5.0)], 0.0);
    assert_eq!(state(&interface), "pressed , chosen 5");
    frame(&mut interface, &[Input::Wheel(-100.0)], 0.0);
    assert_eq!(state(&interface), "pressed , chosen 7", "three rows fit, so the last page starts there");
}

#[test]
fn a_list_from_which_things_are_taken_can_stay_where_it_is() {
    let taken = |shrinks| {
        let mut interface = open_with(BUTTON, 60, Rows { rows: numbered(10), shrinks, ..Rows::default() });
        frame(&mut interface, &[], 0.0);
        frame(&mut interface, &[key(DOWN); 9], 0.0);
        frame(&mut interface, &[key(0x1C)], 0.0);
        interface
    };
    let mut interface = taken(true);
    assert_eq!(state(&interface), "pressed 9, chosen 8", "the last row is the one before now");
    let (places, _) = frame(&mut interface, &[key(UP)], 0.0);
    assert_eq!(state(&interface), "pressed 9, chosen 7");
    assert_eq!(tops(&places), [2.0, 22.0, 42.0], "the last page, without scrolling");
    frame(&mut interface, &[key(0x1C)], 0.0);
    assert_eq!(state(&interface), "pressed 97, chosen 7", "and the row after it takes its place");
}

#[test]
fn a_text_that_is_too_tall_is_scrolled_line_by_line() {
    // Words of five letters; three fit into the 200 pixels of a line, so 20 words take 7 lines of 16.
    let text = ["words"; 20].join(" ");
    let mut interface = open(LABEL, 60, vec![Row::fitting(text)]);
    let (places, _) = frame(&mut interface, &[], 0.0);
    assert_eq!(places.first().map(|place| place.min.y), Some(0.0));
    let (places, sounds) = frame(&mut interface, &[key(DOWN)], 0.0);
    assert_eq!(sounds, [Sound::ENTER]);
    let first_seen = places.iter().map(|place| place.min.y).fold(f32::MAX, f32::min);
    assert_eq!(first_seen, 0.0, "one line further");
    let (places, _) = frame(&mut interface, &[key(DOWN); 20], 0.0);
    let last = places.iter().map(|place| place.max.y).fold(0.0, f32::max);
    assert_eq!(last, 60.0, "the end of the text lies at the end of the box");
}

/// Where each line of text begins from the top.
fn lines(places: &[Rect]) -> Vec<f32> {
    let mut tops: Vec<f32> = places.iter().map(|place| place.min.y).collect();
    tops.dedup();
    tops
}

#[test]
fn rows_can_have_heights_of_their_own() {
    // Three words fit into a line, and a line is 16 tall.
    let text = |lines: usize| Row::fitting(vec!["words"; 3 * lines].join(" "));
    let rows = || Rows { rows: [1, 2, 1, 3, 1].map(text).to_vec(), is_uneven: true, ..Rows::default() };
    let mut interface = open_with(LABEL, 100, rows());
    let (places, _) = frame(&mut interface, &[], 0.0);
    // The fourth row begins at 64 and goes on to 112.
    assert_eq!(lines(&places), [0.0, 16.0, 32.0, 48.0, 64.0, 80.0, 96.0]);
    let (places, _) = frame(&mut interface, &[key(DOWN), key(DOWN), key(DOWN)], 0.0);
    assert_eq!(state(&interface), "pressed , chosen 3");
    assert_eq!(lines(&places), [-12.0, 4.0, 20.0, 36.0, 52.0, 68.0, 84.0], "the fourth row ends where the box ends");
    let (places, _) = frame(&mut interface, &[key(DOWN), key(UP), key(UP), key(UP)], 0.0);
    assert_eq!(state(&interface), "pressed , chosen 1");
    assert_eq!(lines(&places)[0], 0.0, "the second row begins where the box begins");
    // The wheel goes from one row to the next, and stops when the last ones fit.
    frame(&mut interface, &[at(50.0, 5.0), Input::Wheel(10.0)], 0.0);
    assert_eq!(state(&interface), "pressed , chosen 0");
    frame(&mut interface, &[Input::Wheel(-1.0)], 0.0);
    assert_eq!(state(&interface), "pressed , chosen 1");
    frame(&mut interface, &[Input::Wheel(-10.0)], 0.0);
    assert_eq!(state(&interface), "pressed , chosen 2");

    let mut interface = open_with(LABEL, 100, Rows { whole_rows: true, ..rows() });
    let (places, _) = frame(&mut interface, &[], 0.0);
    assert_eq!(lines(&places), [0.0, 16.0, 32.0, 48.0], "without the row that is cut off");
}

#[test]
fn a_click_presses_a_row_of_labels_without_a_sound() {
    let mut interface = open(LABEL, 60, numbered(3));
    let (_, sounds) = frame(&mut interface, &[at(50.0, 30.0), Input::ButtonDown, Input::ButtonUp], 0.0);
    assert_eq!(state(&interface), "pressed 1, chosen 1");
    assert_eq!(sounds, [Sound::ENTER], "a label makes no sound when it is clicked");
}
