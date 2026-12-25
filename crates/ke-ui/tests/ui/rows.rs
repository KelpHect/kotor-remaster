//! What the rows with pictures look like, on a layout made in code.

use ke_formats::Game;
use ke_formats::gff::Value;
use ke_frame::{DrawItem, ImageId, Quad, Rect};
use ke_math::Vec2;
use ke_ui::{
    Ability, AbilityState, Both, Color, Input, Interface, ItemState, Learned, Look, Row, RowLook, Screen, Sound, Ui,
    color,
};

use crate::memory::{self, Memory, list, with};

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

/// Shows rows in a list that can't be used now.
struct Closed(Vec<Row>);

impl Screen for Closed {
    fn look(&self) -> Look {
        Look { layout: "list", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        ui.list("LIST", &self.0);
        ui.disable("LIST");
    }
}

const PICTURES: [(&str, [u32; 2]); 14] = [
    ("uibit_eqp_itm1", [64, 64]),
    ("uibit_eqp_itm2", [64, 64]),
    ("uibit_eqp_itm3", [64, 64]),
    ("uibit_abi_back", [64, 64]),
    ("uibit_abi_arrow", [64, 64]),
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
    open_screen(Game::K1, height, Rows(rows))
}

fn open_screen(game: Game, height: i32, screen: impl Screen + 'static) -> (Interface, impl Fn(&Quad) -> &'static str) {
    let mut list = list(0, "LIST", [0, 0, 250, height], 6);
    if let Some(Value::Struct(row)) = list.get_mut("PROTOITEM") {
        let framed = with(row.clone(), "BORDER", "CORNER", Value::ResRef(b"border2d".into()));
        *row = with(framed, "HILIGHT", "CORNER", Value::ResRef(b"border2d".into()));
    }
    let mut files = Memory::with_layout("list", Both([640, 480], [800, 600]).of(game), vec![list]);
    files.is_k2 = game == Game::K2;
    files.images.extend(PICTURES.map(|(name, size)| (name.to_owned(), size)));
    let ids = PICTURES.map(|(name, _)| (files.id(name), name));
    let name = move |quad: &Quad| ids.iter().find(|(id, _)| Some(*id) == quad.image).map_or("", |(_, name)| *name);
    let mut interface = Interface::new(files);
    interface.open(screen);
    (interface, name)
}

/// After 0.75 seconds everything that pulses is at its darkest, which is 0.4.
fn quads(interface: &mut Interface, inputs: &[Input], seconds: f32) -> (Vec<Quad>, Vec<Sound>) {
    quads_on([640, 480], interface, inputs, seconds)
}

fn quads_on(size: [u32; 2], interface: &mut Interface, inputs: &[Input], seconds: f32) -> (Vec<Quad>, Vec<Sound>) {
    let (list, output) = memory::frame(interface, inputs, seconds, size);
    let quad = |item| if let DrawItem::Quad(quad) = item { Some(quad) } else { None };
    (list.items.into_iter().filter_map(quad).collect(), output.sounds)
}

fn rect([left, top, right, bottom]: [f32; 4]) -> Rect {
    Rect::new(Vec2::new(left, top), Vec2::new(right, bottom))
}

/// Color and alpha as they are in the drawing list.
fn ink(color: Color, alpha: f32) -> [u8; 4] {
    let color = color.of(Game::K1);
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

/// The colors of the frames around the names in the rows, from the top.
fn frames(quads: &[Quad], name: impl Fn(&Quad) -> &'static str) -> Vec<[u8; 4]> {
    quads.iter().filter(|quad| name(quad) == "border2d").step_by(4).map(|quad| quad.color).collect()
}

#[test]
fn a_frame_says_what_is_special_about_a_row() {
    let thing = |state| Row::new("Sword").looking(RowLook::Item { icon: "sword".into(), count: 1, state });
    let rows = || {
        let text = |look| Row::new("Quest").looking(look);
        vec![
            thing(ItemState::Usual),
            thing(ItemState::Usual),
            thing(ItemState::New),
            text(RowLook::Framed),
            text(RowLook::New),
        ]
    };
    let (mut interface, name) = open(280, rows());
    let (drawn, _) = quads(&mut interface, &[], 0.75);
    let news = ink(color::CHANGED, 0.5);
    assert_eq!(
        frames(&drawn, &name),
        [ink(color::LIT, 0.4), ink(color::PLAIN, 1.0), news, ink(color::PLAIN, 1.0), news]
    );
    let (mut interface, name) = open_screen(Game::K1, 280, Closed(rows()));
    let (drawn, _) = quads(&mut interface, &[], 0.75);
    let nothing = ink(color::PLAIN, 0.0);
    let expected = [nothing, nothing, ink(color::CHANGED, 0.0), ink(color::PLAIN, 1.0), news];
    assert_eq!(frames(&drawn, &name), expected, "things in a list that can't be used have none");
}

/// The layout of a container says that its rows are labels, but the original makes buttons (K1 0x006b7ee0).
#[test]
fn the_name_of_a_lit_thing_glows_in_every_list() {
    let glows = |kind| {
        let layout = Memory::with_layout("list", [640, 480], vec![list(0, "LIST", [0, 0, 250, 56], kind)]);
        let mut interface = Interface::new(layout);
        let look = RowLook::Item { icon: String::new(), count: 1, state: ItemState::Usual };
        interface.open(Rows(vec![Row::new("Sword").looking(look)]));
        let (quads, _) = quads(&mut interface, &[], 0.0);
        let letter = quads.iter().find(|quad| quad.image == Some(ImageId(0))).expect("it has a name");
        letter.color == ink(color::LIT, 1.0)
    };
    assert_eq!([5, 6].map(glows), [true, true]);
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
    let white = |alpha| ink(color::WHITE, alpha);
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

/// K2 has other pictures and other sizes, and gives its color to what lies under an ability instead of a frame around it.
#[test]
fn the_rows_of_k2_have_their_own_measures() {
    use AbilityState::{Available, Chosen, Known, OutOfReach, Plain};
    let thing =
        |count| Row::new("Sword").looking(RowLook::Item { icon: "sword".into(), count, state: ItemState::Usual });
    let drawn = |height: i32, rows: Vec<Row>, size: [u32; 2]| -> Vec<(&'static str, Rect, [u8; 4])> {
        let (mut interface, name) = open_screen(Game::K2, height, Rows(rows));
        let (quads, _) = quads_on(size, &mut interface, &[], 0.75);
        quads.iter().map(|quad| (name(quad), Rect::new(quad.corners[0], quad.corners[2]), quad.color)).collect()
    };
    let of = |all: &[(&'static str, Rect, [u8; 4])], wanted: &str| -> Vec<(Rect, [u8; 4])> {
        all.iter().filter(|(name, ..)| *name == wanted).map(|(_, place, color)| (*place, *color)).collect()
    };
    let ink = |color: Color, alpha: f32| {
        let color = color.of(Game::K2);
        [color.x, color.y, color.z, alpha].map(|part| (part * 255.0).round_ties_even() as u8)
    };

    // Their frames have the color that the layout gives its rows, which is white here.
    let things = drawn(108, vec![thing(1), thing(3), thing(400)], [800, 600]);
    assert_eq!(of(&things, "uibit_eqp_itm1"), [(rect([0.0, 0.0, 36.0, 36.0]), ink(color::LIT, 0.4))]);
    assert_eq!(of(&things, "uibit_eqp_itm2"), [(rect([0.0, 36.0, 36.0, 72.0]), ink(color::WHITE, 1.0))]);
    assert_eq!(of(&things, "uibit_eqp_itm3"), [(rect([0.0, 72.0, 36.0, 108.0]), ink(color::WHITE, 1.0))]);
    assert_eq!(of(&things, "sword")[1].0, rect([0.0, 36.0, 36.0, 72.0]));

    let skill = drawn(42, vec![Row::new("Persuade").looking(RowLook::Skill("persuade".into()))], [800, 600]);
    assert_eq!(of(&skill, "persuade")[0].0, rect([4.0, 4.0, 37.0, 37.0]));

    // A chain is 262 wide, whatever the list is like, and 44 tall.
    let rows = vec![chain(&[Plain]), chain(&[Known, Available, OutOfReach]), chain(&[Chosen])];
    let chains = drawn(132, rows, [800, 600]);
    let grounds = of(&chains, "uibit_abi_back");
    let square = |left: f32, top: f32| rect([left, top, left + 40.0, top + 40.0]);
    let expected = [
        (square(0.0, 2.0), ink(color::LIT, 0.4)),
        (square(0.0, 46.0), ink(color::PLAIN, 1.0)),
        (square(109.0, 46.0), ink(color::FRAME, 1.0)),
        (square(218.0, 46.0), ink(color::REFUSED, 1.0)),
        (square(0.0, 90.0), ink(color::LIT, 1.0)),
    ];
    assert_eq!(grounds, expected);
    let icon = |number: usize| of(&chains, "persuade")[number];
    assert_eq!((icon(1).0, icon(1).1[3], icon(2).1[3]), (rect([4.0, 50.0, 36.0, 82.0]), 255, 64));
    let arrows: Vec<Rect> = of(&chains, "uibit_abi_arrow").into_iter().map(|(place, _)| place).collect();
    assert_eq!(arrows, [rect([60.0, 50.0, 92.0, 82.0])]);
    // On a larger display it grows with the layouts.
    let wide = drawn(22, vec![chain(&[Plain, Plain, Plain])], [1600, 1200]);
    assert_eq!(of(&wide, "uibit_abi_back")[2].0, square(480.0, 2.0));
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

/// Shows two feats and a power as the tables describe them.
struct Learning;

impl Screen for Learning {
    fn look(&self) -> Look {
        Look { layout: "list", first: "LIST", ..Look::default() }
    }

    fn update(&mut self, ui: &mut Ui) {
        let row = ui.chain([(Learned::Feat(1), AbilityState::Known), (Learned::Feat(2), AbilityState::Available)]);
        ui.list("LIST", &[row]);
        let power = ui.about(Learned::Power(0));
        ui.name("LIST", format!("{}: {}", power.name, power.description));
    }
}

#[test]
fn the_tables_say_what_can_be_learned() {
    let mut files = Memory::with_layout("list", [640, 480], vec![list(0, "LIST", [0, 0, 250, 40], 6)]);
    files.images.extend(PICTURES.map(|(name, size)| (name.to_owned(), size)));
    files.tables.insert("feat", "name description icon\n0 **** **** ****\n1 10 11 sword\n2 12 13 persuade");
    files.tables.insert("spells", "name spelldesc iconresref\n0 14 15 sword");
    let texts = [(10, "Cut"), (12, "Cut deeper"), (14, "Push"), (15, "Away with it")];
    files.texts.extend(texts.map(|(number, text)| (number, text.to_owned())));
    let pictures = ["sword", "persuade"].map(|name| Some(files.id(name)));
    let mut interface = Interface::new(files);
    interface.open(Learning);
    let (quads, _) = quads(&mut interface, &[], 0.0);
    let names: Vec<String> = interface.describe().into_iter().map(|node| node.name).collect();
    assert_eq!(names, ["Push: Away with it", "Cut", "Cut deeper"]);
    let icons: Vec<_> = quads.iter().map(|quad| quad.image).filter(|image| pictures.contains(image)).collect();
    assert_eq!(icons, pictures);
}
