//! How texts are broken into lines and put into their boxes.
//!
//! Letters are 10 wide and 16 tall, but the first one of a line counts as 9: the original drops what is behind the point
//! when it adds up widths, and 100 times 0.0999999 is not quite 10.

use ke_formats::gff::Value;
use ke_frame::{DrawItem, Filter, ImageId, InterfaceView, ProgramView};
use ke_ui::{Interface, Look, Screen, Ui, View};

use crate::memory::{self, Memory, control, with, with_text};

/// Shows a text in a label.
struct Label(&'static str);

impl Screen for Label {
    fn look(&self) -> Look {
        Look { layout: "label", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        ui.text("LABEL", self.0);
    }
}

/// A line of letters: where it begins, how tall it is, and what it says.
type Line = (f32, f32, f32, String);

const CENTER: i32 = 18;
const TOP_LEFT: i32 = 9;

/// The lines of a text in a box at (0, 0), and how the letters are read.
fn lines(text: &'static str, size: [i32; 2], alignment: i32, display: [u32; 2]) -> (Vec<Line>, Vec<Filter>) {
    let label = with_text(control(4, 0, "LABEL", [0, 0, size[0], size[1]]), "");
    let label = with(label, "TEXT", "ALIGNMENT", Value::I32(alignment));
    let mut interface = Interface::new(Memory::with_layout("label", [640, 480], vec![label]));
    interface.open(Label(text));
    let (list, _) = memory::frame(&mut interface, &[], 0.0, display);
    let (mut lines, mut filters): (Vec<Line>, Vec<Filter>) = Default::default();
    for item in list.items {
        let DrawItem::Quad(quad) = item else { continue };
        assert_eq!(quad.image, Some(ImageId(0)));
        let place = quad.uv[0] * 16.0;
        let letter = char::from(place.y.round() as u8 * 16 + place.x.round() as u8);
        let [left, top] = [quad.corners[0].x, quad.corners[0].y].map(|place| (place * 10.0).round() / 10.0);
        let height = ((quad.corners[1].y - quad.corners[0].y) * 10.0).round() / 10.0;
        match lines.last_mut().filter(|line| line.1 == top) {
            Some(line) => line.3.push(letter),
            None => lines.push((left, top, height, letter.into())),
        }
        filters.push(quad.filter);
    }
    filters.dedup();
    (lines, filters)
}

fn words(lines: &[Line]) -> Vec<&str> {
    lines.iter().map(|line| &*line.3).collect()
}

const DISPLAY: [u32; 2] = [640, 480];

#[test]
fn lines_end_at_spaces_and_hyphens() {
    let (found, _) = lines("one two-three four", [99, 200], TOP_LEFT, DISPLAY);
    assert_eq!(words(&found), ["one two-", "three", "four"]);
    assert_eq!(found.iter().map(|line| line.1).collect::<Vec<f32>>(), [0.0, 16.0, 32.0]);
    let (found, _) = lines("one\n\ntwo", [100, 200], TOP_LEFT, DISPLAY);
    assert_eq!(found.iter().map(|line| line.1).collect::<Vec<f32>>(), [0.0, 32.0], "a line can be empty");
}

#[test]
fn a_word_that_is_too_long_is_cut_with_a_hyphen() {
    let (found, _) = lines("abcdefghijklmnop", [100, 200], TOP_LEFT, DISPLAY);
    assert_eq!(words(&found), ["abcdefghi-", "jklmnop"]);
}

#[test]
fn a_letter_that_the_font_does_not_have_is_a_question_mark() {
    let (found, _) = lines("a\u{4e00}b", [100, 200], TOP_LEFT, DISPLAY);
    assert_eq!(words(&found), ["a?b"]);
}

#[test]
fn a_text_lies_in_the_middle_of_its_box() {
    let (found, _) = lines("abc de", [51, 50], CENTER, DISPLAY);
    assert_eq!(words(&found), ["abc", "de"]);
    // As in the original they may lie between two pixels.
    assert_eq!(found.iter().map(|line| (line.0, line.1)).collect::<Vec<_>>(), [(10.5, 9.0), (16.0, 25.0)]);
}

#[test]
fn a_text_that_is_too_long_for_its_box_gets_smaller_letters() {
    let (found, filters) = lines("a translation", [100, 20], CENTER, DISPLAY);
    // 13 letters of 7 fit into 100, and 0.7 times 16 is 11.2.
    assert_eq!((words(&found), found[0].2), (vec!["a translation"], 11.2));
    assert_eq!(filters, [Filter::Linear]);
    // At the top a text can go on below its box, but its lines have to begin inside.
    let (found, _) = lines("one two three", [60, 20], TOP_LEFT, DISPLAY);
    assert_eq!((words(&found), found[0].2), (vec!["one two", "three"], 12.8));
    let (found, _) = lines("one two", [60, 20], TOP_LEFT, DISPLAY);
    assert_eq!((words(&found), found[0].2), (vec!["one", "two"], 16.0));
}

#[test]
fn enlarged_letters_are_sharp() {
    let (found, filters) = lines("abc", [100, 20], CENTER, DISPLAY);
    assert_eq!((found[0].2, filters), (16.0, vec![Filter::Linear]), "as the picture of the letters says");
    let (found, filters) = lines("abc", [100, 20], CENTER, [1920, 1080]);
    assert_eq!((found[0].2, filters), (24.0, vec![Filter::Sharp]));
}

#[test]
fn an_option_makes_the_letters_of_open_screens_small_and_large_again() {
    let label = with_text(control(4, 0, "LABEL", [0, 0, 100, 20]), "");
    let source = Memory { has_small_letters: true, ..Memory::with_layout("label", [640, 480], vec![label]) };
    let mut interface = Interface::new(source);
    interface.open(Label("abc"));
    let mut height = |small| {
        let (mut program, game) = (ProgramView::default(), InterfaceView::default());
        program.settings.feedback.small_font = small;
        let view = View::new(&program, &game);
        let (list, _) = interface.frame(view, &[], 0.0, DISPLAY);
        let DrawItem::Quad(quad) = &list.items[0] else { panic!("no letter") };
        assert_eq!(list.items.len(), 3);
        quad.corners[1].y - quad.corners[0].y
    };
    assert_eq!([height(false), height(true), height(false)], [16.0, 8.0, 16.0]);
}
