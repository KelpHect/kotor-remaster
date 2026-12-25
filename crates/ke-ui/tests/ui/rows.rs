//! What the rows with pictures look like, on a layout made in code.

use ke_frame::{DrawItem, Quad, Rect};
use ke_math::{Vec2, Vec3};
use ke_ui::{Ability, AbilityState, Input, Interface, ItemState, Look, Row, RowLook, Screen, Sound, Ui, color};

use crate::memory::{self, Memory, list};

/// Shows rows in a list, and says in its name which ability is chosen.
struct Rows(Vec<Row>);

impl Screen for Rows {
    fn look(&self) -> Look {
        Look { layout: "list", first: "LIST", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        ui.list("LIST", &self.0);
        let (row, column) = (ui.chosen("LIST"), ui.column("LIST"));
        ui.name("LIST", format!("row {}, ability {column}", row.unwrap_or(99)));
    }
}

const PICTURES: [(&str, [u32; 2]); 9] = [
    ("sword", [64, 64]),
    ("persuade", [32, 32]),
    ("lbl_hex_3", [64, 64]),
    ("lbl_hex_6", [64, 64]),
    ("lbl_hex_7", [64, 64]),
    ("lbl_indent", [64, 64]),
    ("lbl_skarr", [32, 32]),
    ("border2d", [8, 8]),
    ("border1d", [8, 8]),
];

/// A list 250 wide and `height` tall, which is 240 wide without its bar, and the names of the pictures in it.
fn open(height: i32, rows: Vec<Row>) -> (Interface, impl Fn(&Quad) -> &'static str) {
    let mut files = Memory::with_layout("list", [640, 480], vec![list(0, "LIST", [0, 0, 250, height], 6)]);
    files.images.extend(PICTURES.map(|(name, size)| (name.to_owned(), size)));
    let ids = PICTURES.map(|(name, _)| (files.id(name), name));
    let name = move |quad: &Quad| ids.iter().find(|(id, _)| Some(*id) == quad.image).map_or("", |(_, name)| *name);
    let mut interface = Interface::new(files);
    interface.open(Rows(rows));
    (interface, name)
}

/// After 0.75 seconds everything that pulses is at its darkest, which is 0.4.
fn quads(interface: &mut Interface, inputs: &[Input], seconds: f32) -> (Vec<Quad>, Vec<Sound>) {
    let (list, output) = memory::frame(interface, inputs, seconds, [640, 480]);
    let quad = |item| if let DrawItem::Quad(quad) = item { Some(quad) } else { None };
    (list.items.into_iter().filter_map(quad).collect(), output.sounds)
}

fn rect([left, top, right, bottom]: [f32; 4]) -> Rect {
    Rect::new(Vec2::new(left, top), Vec2::new(right, bottom))
}

/// Color and alpha as they are in the drawing list.
fn ink(color: Vec3, alpha: f32) -> [u8; 4] {
    [color.x, color.y, color.z, alpha].map(|part| (part * 255.0).round_ties_even() as u8)
}

#[test]
fn a_thing_has_its_picture_in_a_hexagon() {
    let thing = |count, state| Row::new("Sword").looking(RowLook::Item { icon: "sword".into(), count, state });
    let rows = vec![thing(1, ItemState::Usual), thing(12, ItemState::New), thing(100, ItemState::Refused)];
    let (mut interface, name) = open(168, rows);
    let (quads, _) = quads(&mut interface, &[], 0.75);
    let hexagons: Vec<(&str, Rect, [u8; 4])> = quads
        .iter()
        .filter(|quad| name(quad).starts_with("lbl_hex"))
        .map(|quad| (name(quad), Rect::new(quad.corners[0], quad.corners[2]), quad.color))
        .collect();
    let expected = [
        ("lbl_hex_3", rect([0.0, 0.0, 56.0, 56.0]), ink(color::LIT, 0.4)),
        ("lbl_hex_6", rect([0.0, 56.0, 56.0, 112.0]), ink(color::CHANGED, 0.5)),
        ("lbl_hex_7", rect([0.0, 112.0, 56.0, 168.0]), ink(color::REFUSED, 1.0)),
    ];
    assert_eq!(hexagons, expected, "the first row is lit and pulses");
    let icons = quads.iter().filter(|quad| name(quad) == "sword");
    assert_eq!(icons.map(|quad| quad.corners[2]).next(), Some(Vec2::new(56.0, 56.0)), "as large as the hexagon");
}

#[test]
fn a_picture_of_a_skill_keeps_its_size() {
    let (mut interface, name) = open(42, vec![Row::new("Persuade").looking(RowLook::Skill("persuade".into()))]);
    let (quads, _) = quads(&mut interface, &[], 0.75);
    let place = |wanted: &str| {
        let quad = quads.iter().find(|quad| name(quad) == wanted).expect("a picture");
        Rect::new(quad.corners[0], quad.corners[2])
    };
    assert_eq!(place("lbl_hex_3"), rect([0.0, 0.0, 42.0, 42.0]));
    assert_eq!(place("persuade"), rect([5.0, 5.0, 37.0, 37.0]));
}

fn chain(states: &[AbilityState]) -> Row {
    let ability = |state: &AbilityState| Ability { name: format!("{state:?}"), icon: "persuade".into(), state: *state };
    Row::default().looking(RowLook::Chain(states.iter().map(ability).collect()))
}

#[test]
fn abilities_show_how_far_a_character_is() {
    use AbilityState::{Available, Chosen, Known, OutOfReach, Plain};
    let rows = vec![chain(&[Plain]), chain(&[Known, Available, OutOfReach]), chain(&[Chosen])];
    let (mut interface, name) = open(80, rows);
    let (quads, _) = quads(&mut interface, &[], 0.75);
    let row = |top: f32, wanted: &str| -> Vec<(f32, [u8; 4])> {
        let is_wanted = |quad: &&Quad| name(quad) == wanted && (top..top + 40.0).contains(&quad.corners[0].y);
        quads.iter().filter(is_wanted).map(|quad| (quad.corners[0].x, quad.color)).collect()
    };
    let white = |alpha| ink(Vec3::ONE, alpha);
    // Squares of 40 at the left, in the middle and at the right, and their pictures of 32, which find 24 inside the frame.
    assert_eq!(row(40.0, "lbl_indent"), [(0.0, white(1.0)), (100.0, white(1.0)), (200.0, white(0.25))]);
    assert_eq!(row(40.0, "persuade"), [(8.0, white(1.0)), (108.0, white(0.25)), (208.0, white(0.25))]);
    assert_eq!(row(40.0, "lbl_skarr"), [(54.0, white(1.0))], "nothing leads to what is out of reach");
    // The first of the four corners of each frame.
    let frames =
        |top| -> Vec<[u8; 4]> { row(top, "border2d").into_iter().step_by(4).map(|(_, color)| color).collect() };
    assert_eq!(frames(0.0), [ink(color::LIT, 0.4)], "the chosen one, pulsing");
    assert_eq!(frames(40.0), [ink(color::OWNED, 0.5), ink(color::LIT, 0.0), ink(color::LIT, 0.0)]);
}

#[test]
fn an_ability_is_chosen_with_the_keys_and_the_pointer() {
    use AbilityState::Plain;
    let (mut interface, _) = open(120, vec![chain(&[Plain; 3]), chain(&[Plain; 2]), chain(&[Plain; 3])]);
    let mut run = |inputs: &[Input]| {
        let (_, sounds) = quads(&mut interface, inputs, 0.0);
        let nodes = interface.describe();
        assert_eq!(nodes.iter().filter(|node| node.name == "Plain").count(), 8, "each has a name of its own");
        (nodes[0].name.clone(), sounds.len())
    };
    let key = |key| Input::KeyDown { key, is_repeat: false };
    let (right, left, down) = (key(0xCD), key(0xCB), key(0xD0));
    assert_eq!(run(&[]), ("row 0, ability 0".into(), 0));
    assert_eq!(run(&[right, right, right]), ("row 0, ability 2".into(), 2), "there are only three");
    assert_eq!(run(&[down]), ("row 1, ability 1".into(), 1), "the row has only two");
    assert_eq!(run(&[left, left]), ("row 1, ability 0".into(), 1));
    let at = |x, y| Input::PointerMoved(Vec2::new(x, y));
    assert_eq!(run(&[at(120.0, 100.0)]).0, "row 2, ability 1");
    assert_eq!(run(&[at(60.0, 100.0)]).0, "row 2, ability 0", "beside them it is the first one");
}
