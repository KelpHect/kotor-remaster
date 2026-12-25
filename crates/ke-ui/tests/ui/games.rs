//! What differs between the two games, on layouts made in code.

use ke_formats::Game;
use ke_formats::gff::{Struct, Value};
use ke_frame::{DrawItem, Quad};
use ke_math::{Vec2, Vec3};
use ke_ui::{Both, Interface, Look, Placement, Screen, Ui, color};

use crate::memory::{Memory, control, frame, with, with_text};

/// A page with a text and a color that the games have in different places.
struct Page;

/// What K2 has instead of [`Asked`].
struct Other;

/// A page that K2 has another one for.
struct Asked;

impl Screen for Page {
    fn look(&self) -> Look {
        Look { layout: "page", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        let [shared, own] = [Both::from(1), Both(2, 3)].map(|text| ui.string(text));
        ui.text("LABEL", format!("{shared} {own}"));
        ui.color("LABEL", color::PLAIN);
    }
}

impl Screen for Asked {
    fn look(&self) -> Look {
        Look { layout: "page", unused: &["OF_THE_OTHER_GAME"], ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        ui.text("LABEL", "K1");
    }

    fn in_k2(self) -> Box<dyn Screen> {
        Box::new(Other)
    }
}

impl Screen for Other {
    fn look(&self) -> Look {
        Look { layout: "other", ..Look::default() }
    }

    fn update(&mut self, _: &mut Ui) {}
}

/// A source of a game with a layout of these controls that is as large as a page of K2.
fn page(game: Game, controls: Vec<Struct>) -> Memory {
    let mut memory = Memory { is_k2: game == Game::K2, ..Memory::default() };
    memory.add_layout(Both("page", "page_p").of(game), [800, 600], controls);
    memory
}

fn quads(interface: &mut Interface, size: [u32; 2]) -> Vec<Quad> {
    let (list, _) = frame(interface, &[], 0.0, size);
    let quads =
        list.items.into_iter().filter_map(|item| if let DrawItem::Quad(quad) = item { Some(quad) } else { None });
    quads.collect()
}

/// A page that is painted on a picture.
struct Painted;

impl Screen for Painted {
    fn look(&self) -> Look {
        Look { layout: "page", placement: Placement::Picture, ..Look::default() }
    }

    fn update(&mut self, _: &mut Ui) {}
}

#[test]
fn a_picture_that_a_page_is_painted_on_keeps_its_shape() {
    let mut memory = page(Game::K2, vec![with_text(control(6, 0, "BUTTON", [100, 100, 200, 30]), "Go")]);
    let layout = memory.layouts.get_mut("page_p").expect("the page");
    *layout = with(layout.clone(), "BORDER", "FILL", Value::ResRef(b"painting".into()));
    *layout = with(layout.clone(), "BORDER", "FILLSTYLE", Value::I32(2));
    memory.images.insert("painting".into(), [1024, 512]);
    let painting = memory.id("painting");
    let mut interface = Interface::new(memory);
    interface.open(Painted);
    let mut look = |size| {
        let quads = quads(&mut interface, size);
        let parts = quads.iter().filter(|quad| quad.image == Some(painting));
        let parts: Vec<_> = parts.map(|quad| [quad.corners[0].x, quad.corners[2].x, quad.uv[0].x]).collect();
        let button = interface.describe().into_iter().find(|node| node.tag == "BUTTON").expect("the button");
        (parts, button.place.min)
    };
    // At the sizes of the original it is stretched with the page.
    assert_eq!(look([1600, 1200]), (vec![[0.0, 1600.0, 0.0]], Vec2::new(200.0, 200.0)));
    // Otherwise it lies in the middle, and goes on at both sides as in a mirror. So does what lies on it.
    let (parts, button) = look([2000, 1200]);
    assert_eq!(parts, [[200.0, 1800.0, 0.0], [-1400.0, 200.0, 1.0], [1800.0, 3400.0, 1.0]]);
    assert_eq!(button, Vec2::new(400.0, 200.0));
}

#[test]
fn a_text_and_a_color_may_differ_between_the_games() {
    for (game, words, ink) in [(Game::K1, "A B", [0, 168, 250]), (Game::K2, "A C", [26, 178, 140])] {
        let mut memory = page(game, vec![with_text(control(4, 0, "LABEL", [0, 0, 200, 20]), "")]);
        memory.texts = [(1, "A"), (2, "B"), (3, "C")].map(|(number, text)| (number, text.to_owned())).into();
        let mut interface = Interface::new(memory);
        interface.open(Page);
        let letters = quads(&mut interface, [800, 600]);
        assert_eq!(interface.describe()[0].name, words);
        assert_eq!(letters[0].color[..3], ink);
    }
}

#[test]
fn k2_has_a_screen_of_its_own_in_the_place_of_another() {
    for (game, layout) in [(Game::K1, "page"), (Game::K2, "other")] {
        let mut memory = page(game, vec![with_text(control(4, 0, "LABEL", [0, 0, 200, 20]), "")]);
        memory.add_layout("other_p", [800, 600], vec![]);
        let mut interface = Interface::new(memory);
        interface.open(Asked);
        frame(&mut interface, &[], 0.0, [800, 600]);
        assert_eq!(interface.open_layouts().collect::<Vec<_>>(), [layout]);
        assert!(interface.unknown_tags().is_empty(), "a control that only one game has is no fault");
    }
}

/// Where the controls are on a display, in its pixels.
fn places(interface: &mut Interface, size: [u32; 2]) -> Vec<[f32; 4]> {
    frame(interface, &[], 0.0, size);
    let nodes = interface.describe().into_iter();
    nodes.map(|node| [node.place.min.x, node.place.min.y, node.place.max.x, node.place.max.y]).collect()
}

#[test]
fn a_page_of_k2_covers_the_display() {
    let controls = || {
        vec![
            // Two columns, and a picture with a bar beside it.
            control(6, 0, "LEFT", [78, 134, 318, 364]),
            control(6, 1, "RIGHT", [410, 134, 313, 364]),
            control(6, 2, "PICTURE", [100, 500, 76, 76]),
            control(6, 3, "BAR", [176, 500, 38, 76]),
        ]
    };
    let mut interface = Interface::new(page(Game::K2, controls()));
    interface.open(Page);
    // At a size of the original every number is cut to a whole one, and 1.28 is a little less than that in 32 bits (K2
    // 0x0040f620).
    let at_original = [
        [99.0, 171.0, 506.0, 636.0],
        [524.0, 171.0, 924.0, 636.0],
        [127.0, 639.0, 224.0, 736.0],
        [225.0, 639.0, 273.0, 736.0],
    ];
    assert_eq!(places(&mut interface, [1024, 768]), at_original);
    // On a wider display the columns grow with it. The picture and its bar keep their shape and stay together.
    let [left, right, picture, bar] = places(&mut interface, [1600, 900])[..] else { panic!("four controls") };
    assert_eq!((left[0], left[2] - left[0]), (156.0, 636.0));
    assert_eq!((right[0], right[2] - right[0]), (819.0, 625.5));
    assert_eq!((picture[2] - picture[0], bar[2] - bar[0]), (114.0, 57.0));
    assert_eq!((picture[2], picture[3] - picture[1]), (bar[0], 114.0));

    let mut interface = Interface::new(page(Game::K1, controls()));
    interface.open(Page);
    assert_eq!(places(&mut interface, [1024, 768])[0], [190.0, 218.0, 508.0, 582.0], "K1 only moves its pages");
}

#[test]
fn k2_mirrors_the_corners_of_a_frame_that_k1_turns() {
    let corner = |game| {
        let framed = with(control(4, 0, "LABEL", [0, 0, 100, 40]), "BORDER", "CORNER", Value::ResRef(b"corner".into()));
        let framed = with(framed, "BORDER", "COLOR", Value::Vec3(Vec3::ONE));
        let mut memory = page(game, vec![framed]);
        memory.images.insert("corner".into(), [8, 8]);
        let mut interface = Interface::new(memory);
        interface.open(Page);
        // The four corners come first: upper left, lower left, lower right, upper right.
        quads(&mut interface, [800, 600])[..4].iter().map(|quad| quad.uv[0]).collect::<Vec<_>>()
    };
    let (zero, one) = (0.0, 1.0);
    let points = |points: [[f32; 2]; 4]| points.map(|[x, y]| Vec2::new(x, y));
    // Which corner of the picture lies at the upper left of each.
    assert_eq!(corner(Game::K1), points([[zero, zero], [one, zero], [one, one], [zero, one]]));
    assert_eq!(corner(Game::K2), points([[zero, zero], [zero, one], [one, one], [one, zero]]));
}

#[test]
fn a_text_of_k2_may_reach_further_into_its_frame_upwards() {
    let framed = with_text(control(4, 0, "LABEL", [0, 0, 100, 40]), "A");
    let framed = ["DIMENSION", "INNEROFFSET"].into_iter().fold(framed, |framed, label| {
        with(framed, "BORDER", label, Value::I32(if label == "DIMENSION" { 10 } else { 4 }))
    });
    let top = |framed: Struct| {
        let framed = with(framed, "TEXT", "ALIGNMENT", Value::I32(9));
        let mut interface = Interface::new(page(Game::K2, vec![framed]));
        interface.open(AsIs);
        quads(&mut interface, [800, 600])[0].corners[0]
    };
    assert_eq!(top(framed.clone()), Vec2::new(6.0, 6.0));
    assert_eq!(top(with(framed, "BORDER", "INNEROFFSETY", Value::I32(9))), Vec2::new(6.0, 1.0));
}

/// Shows the page as it is.
struct AsIs;

impl Screen for AsIs {
    fn look(&self) -> Look {
        Look { layout: "page", ..Look::default() }
    }

    fn update(&mut self, _: &mut Ui) {}
}
