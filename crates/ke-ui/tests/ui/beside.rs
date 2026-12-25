//! Screens that lie beside others, stop the game or take the keys themselves, and what screens draw without a control.

use std::cell::RefCell;
use std::mem;
use std::rc::Rc;

use ke_formats::TwoDa;
use ke_formats::gff::Value;
use ke_frame::{Command, DrawItem, InterfaceView, KeySetting, ObjectId, ProgramView, Rect};
use ke_math::{Vec2, Vec3};
use ke_ui::{
    Both, Cursor, Extent, Input, Interface, KeyMap, Look, Output, PadButton, Placement, Screen, Spot, Ui, View,
};

use crate::memory::{self, Memory, control, with};
use crate::scenery::Scenery;

type Log = Rc<RefCell<Vec<String>>>;

/// Writes down everything that happens to it.
struct Probe {
    look: Look,
    log: Log,
    /// The key that closes it, or opens another one beside it.
    key: u8,
    beside: Option<Look>,
}

impl Screen for Probe {
    fn look(&self) -> Look {
        self.look
    }

    fn update(&mut self, ui: &mut Ui) {
        let note = |what: String| self.log.borrow_mut().push(format!("{} {what}", self.look.layout));
        if ui.pressed("BUTTON") {
            note("pressed".into());
        }
        if ui.clicked_beside() {
            note("missed".into());
        }
        if let Some(key) = ui.key() {
            note(format!("key {key:#x}"));
        }
        if ui.pad_pressed(PadButton::A) {
            note("pad".into());
        }
        if ui.hovered() == Some("BUTTON") {
            ui.cursor(Cursor::Use);
        }
        match self.beside {
            Some(look) if ui.key() == Some(self.key) => {
                ui.open_beside(Self { look, log: self.log.clone(), key: self.key, beside: None });
            }
            None if ui.key() == Some(self.key) => ui.close(),
            _ => {}
        }
    }
}

const MAIN: Look = Look { layout: "main", first: "BUTTON", takes_keys: true, ..NOTHING };
const NOTHING: Look = Look {
    boxes: None,
    layout: "",
    parts: &[],
    first: "",
    unused: &[],
    fleeting: &[],
    backdrop: None,
    placement: Placement::Middle,
    is_passive: false,
    is_beside: false,
    takes_keys: false,
    takes_tab: Both(false, false),
    stops_game: false,
};
const O: u8 = 0x18;

/// A display of 640 by 480 with a page that has a button at (100, 100), and a box of 100 by 50 in the middle of it that
/// is a button altogether.
struct Stage {
    interface: Interface,
    game: InterfaceView,
    log: Log,
}

impl Stage {
    fn new(main: Look, beside: Option<Look>) -> Self {
        let mut files = Memory::with_layout("main", [640, 480], vec![control(6, 0, "BUTTON", [100, 100, 80, 20])]);
        files.add_layout("box", [100, 50], vec![control(6, 0, "BUTTON", [0, 0, 100, 50])]);
        let log = Log::default();
        let mut interface = Interface::new(files);
        interface.open(Probe { look: main, log: log.clone(), key: O, beside });
        Self { interface, game: InterfaceView::default(), log }
    }

    fn act(&mut self, inputs: &[Input]) -> (Vec<String>, Output) {
        let program = ProgramView::default();
        let (_, output) = self.interface.frame(View::new(&program, &self.game), inputs, 0.0, [640, 480]);
        for command in &output.commands {
            if let Command::SetPaused(paused) = command {
                self.game.paused = *paused;
            }
        }
        (mem::take(&mut *self.log.borrow_mut()), output)
    }

    fn click(&mut self, x: f32, y: f32) -> Vec<String> {
        self.act(&[Input::PointerMoved(Vec2::new(x, y)), Input::ButtonDown, Input::ButtonUp]).0
    }
}

fn key(key: u8) -> Input {
    Input::KeyDown { key, is_repeat: false }
}

#[test]
fn a_box_beside_a_screen_has_the_pointer_only_over_its_button() {
    let mut stage = Stage::new(MAIN, Some(Look { layout: "box", is_beside: true, ..NOTHING }));
    assert_eq!(stage.act(&[key(O)]).0, ["main key 0x18"]);
    stage.act(&[key(O)]);
    assert_eq!(stage.interface.open_layouts().collect::<Vec<_>>(), ["main", "box"], "it opens only once");
    assert_eq!(stage.click(320.0, 240.0), ["box pressed"]);
    assert_eq!(stage.click(110.0, 110.0), ["main pressed"]);
    assert_eq!(stage.click(500.0, 400.0), ["main missed"]);
    // The mouse belongs to the screen on which the button went down, wherever it comes up.
    let at = |x, y| Input::PointerMoved(Vec2::new(x, y));
    assert_eq!(stage.act(&[at(320.0, 240.0), Input::ButtonDown, at(110.0, 110.0), Input::ButtonUp]).0, [""; 0]);
    let (_, output) = stage.act(&[at(320.0, 240.0)]);
    assert_eq!(output.cursor, Cursor::Use);
    let names: Vec<String> = stage.interface.describe().into_iter().map(|node| node.tag).collect();
    assert_eq!(names, ["BUTTON", "BUTTON"], "both are read out");
}

#[test]
fn a_screen_can_give_the_keys_a_meaning_of_its_own() {
    let pad = Input::PadDown { button: PadButton::A, is_repeat: false };
    let mut stage = Stage::new(MAIN, None);
    assert_eq!(stage.act(&[key(0x1C), pad]).0, ["main key 0x1c", "main pad"], "Enter presses nothing");
    let mut stage = Stage::new(Look { takes_keys: false, ..MAIN }, None);
    assert_eq!(stage.act(&[key(0x1C), pad]).0, ["main pressed", "main key 0x1c", "main pressed"]);
}

#[test]
fn the_game_waits_for_a_screen_and_goes_on_afterwards() {
    let paused = |output: Output| -> Vec<bool> {
        let switch = |command| if let Command::SetPaused(paused) = command { Some(paused) } else { None };
        output.commands.into_iter().filter_map(switch).collect()
    };
    let mut stage = Stage::new(Look { stops_game: true, ..MAIN }, None);
    assert_eq!(paused(stage.act(&[]).1), [true]);
    assert_eq!(paused(stage.act(&[]).1), [false; 0], "it says so once");
    assert_eq!(paused(stage.act(&[key(O)]).1), [false]);

    let mut stage = Stage::new(Look { stops_game: true, ..MAIN }, None);
    stage.game.paused = true;
    assert_eq!(paused(stage.act(&[]).1), [false; 0]);
    assert_eq!(paused(stage.act(&[key(O)]).1), [false; 0], "the player had paused it before");
}

/// Has a box beside it as long as the player has paused the game, and opens a page with a key.
struct Pausing;

impl Screen for Pausing {
    fn look(&self) -> Look {
        MAIN
    }

    fn update(&mut self, ui: &mut Ui) {
        if ui.is_paused && ui.is_top {
            ui.open_beside(PauseBox);
        }
        if ui.key() == Some(O) {
            ui.open(Probe { look: PAGE, log: Log::default(), key: O, beside: None });
        }
    }
}

const PAGE: Look = Look { layout: "page", stops_game: true, ..NOTHING };

struct PauseBox;

impl Screen for PauseBox {
    fn look(&self) -> Look {
        Look { layout: "box", is_beside: true, ..NOTHING }
    }

    fn update(&mut self, ui: &mut Ui) {
        if !ui.is_paused {
            ui.close();
        }
    }
}

#[test]
fn a_pause_for_a_screen_is_not_one_of_the_player() {
    let mut files = Memory::with_layout("main", [640, 480], vec![control(6, 0, "BUTTON", [100, 100, 80, 20])]);
    for name in ["box", "page"] {
        files.add_layout(name, [100, 50], vec![control(6, 0, "BUTTON", [0, 0, 100, 50])]);
    }
    let mut interface = Interface::new(files);
    interface.open(Pausing);
    let mut frame = |paused, inputs: &[Input]| {
        let (program, game) = (ProgramView::default(), InterfaceView { paused, ..InterfaceView::default() });
        interface.frame(View::new(&program, &game), inputs, 0.0, [640, 480]);
        interface.open_layouts().collect::<Vec<_>>().join(" ")
    };
    // The box comes and goes with the pause, however often the screen asks for it.
    assert_eq!(
        [frame(false, &[]), frame(true, &[]), frame(true, &[]), frame(false, &[])],
        ["main", "main box", "main box", "main"]
    );
    // The page pauses the game, which takes a frame to do so, and another one to go on afterwards.
    assert_eq!([frame(false, &[key(O)]), frame(false, &[]), frame(true, &[])], ["main page"; 3]);
    assert_eq!([frame(true, &[key(O)]), frame(true, &[]), frame(false, &[])], ["main"; 3]);
}

/// Writes down what the player does with the wheel, the keys and a controller.
struct Listener(Log);

impl Screen for Listener {
    fn look(&self) -> Look {
        Look { layout: "main", ..NOTHING }
    }

    fn update(&mut self, ui: &mut Ui) {
        let note = |what: String| self.0.borrow_mut().push(what);
        if ui.turned("BUTTON") != 0 {
            note(format!("turned {}", ui.turned("BUTTON")));
        }
        if ui.accepts() {
            note("accepts".into());
        }
        if ui.repeats(1) {
            note(format!("repeats {}", ui.action(1)));
        }
        let text = ui.with_keys("Press <Go>, < or <Nothing>.");
        ui.text("LABEL", text);
        ui.shift("PICTURE", Vec2::new(0.75, 1.0));
    }
}

#[test]
fn a_screen_hears_of_the_wheel_and_of_held_keys_and_writes_their_names() {
    let button = control(6, 0, "BUTTON", [10, 10, 20, 20]);
    let picture = with(control(4, 2, "PICTURE", [50, 10, 20, 20]), "BORDER", "FILL", Value::ResRef(b"fill".into()));
    let mut files =
        Memory::with_layout("main", [640, 480], vec![button, picture, control(4, 1, "LABEL", [100, 0, 300, 20])]);
    files.images.insert("fill".into(), [20, 20]);
    // Number 87 is the space bar, whose name is in row 81 of the other table. The action has the event 201.
    let names: &str = Box::leak(
        format!("keynamestrref\n{}", (0..82).map(|row| format!("{row} {row}\n")).collect::<String>()).into_boxed_str(),
    );
    files.tables.insert("keymap", "language0 disabled\n0 90 0\n1 87 0\n");
    files.tables.insert("bindablekeys", names);
    files.tables.insert("stringtokens", "token actioncode default\n0 Nothing 2 7\n1 Go 25 201\n");
    files.texts.insert(81, "Space".into());
    let log = Log::default();
    let mut interface = Interface::new(files);
    interface.open(Listener(log.clone()));
    let space = |is_repeat| Input::KeyDown { key: 0x39, is_repeat };
    let inputs = [
        Input::PointerMoved(Vec2::new(20.0, 20.0)),
        Input::Wheel(-1.0),
        space(false),
        space(true),
        key(0x1C),
        Input::PadDown { button: PadButton::A, is_repeat: false },
    ];
    let (list, _) = memory::frame(&mut interface, &inputs, 0.0, [640, 480]);
    assert_eq!(*log.borrow(), ["turned -1", "repeats true", "repeats false", "accepts", "accepts"]);
    let label = interface.describe().into_iter().find(|node| node.tag == "LABEL").map(|node| node.name);
    assert_eq!(label.as_deref(), Some("Press Space, < or <Nothing>."));
    let Some(DrawItem::Quad(quad)) = list.items.first() else { panic!("a picture") };
    assert_eq!(quad.corners[0], Vec2::new(51.0, 11.0), "at a whole pixel");
}

/// Draws three areas on different levels.
struct Painter;

impl Screen for Painter {
    fn look(&self) -> Look {
        Look { layout: "main", ..NOTHING }
    }

    fn update(&mut self, ui: &mut Ui) {
        for (level, color) in [(1, Vec3::X), (-1, Vec3::Y), (0, Vec3::Z)] {
            let place = Spot { level, color: color.into(), ..Extent::new(10, 10, 20, 20).into() };
            ui.fill(Spot { window: Some(Extent::new(0, 0, 25, 100)), ..place });
        }
        ui.raise("BUTTON", 1);
    }
}

#[test]
fn what_a_screen_draws_itself_lies_between_its_controls() {
    let button = with(control(6, 0, "BUTTON", [10, 10, 20, 20]), "BORDER", "FILL", Value::ResRef(b"fill".into()));
    let mut files = Memory::with_layout("main", [640, 480], vec![button]);
    files.images.insert("fill".into(), [20, 20]);
    let mut interface = Interface::new(files);
    interface.open(Painter);
    let (list, _) = memory::frame(&mut interface, &[], 0.0, [640, 480]);
    let drawn: Vec<(bool, [u8; 4])> = list
        .items
        .iter()
        .map(|item| {
            let DrawItem::Quad(quad) = item else { panic!("no 3D picture") };
            if quad.image.is_none() {
                assert_eq!(quad.clip, Rect::new(Vec2::ZERO, Vec2::new(25.0, 100.0)));
            }
            (quad.image.is_some(), quad.color)
        })
        .collect();
    let [red, green, blue] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255]];
    assert_eq!(drawn, [(false, green), (false, blue), (true, [255; 4]), (false, red)]);
}

/// Says where it sees somebody's head, and what is under the pointer.
struct Watcher(ObjectId, Log);

impl Screen for Watcher {
    fn look(&self) -> Look {
        Look { layout: "main", ..NOTHING }
    }

    fn update(&mut self, ui: &mut Ui) {
        let head = ui.sight.node(self.0, "head_g").and_then(|head| ui.see(head));
        let place = head.map(|head| (head.place.x.round(), head.place.y.round(), head.is_behind));
        let pointed = ui.pointer.and_then(|pointer| ui.sight.object_at(pointer)) == Some(self.0);
        self.1.borrow_mut().push(format!("{place:?} {pointed}"));
    }
}

#[test]
fn a_screen_sees_where_things_of_the_world_are() {
    let files = || Memory::with_layout("main", [640, 480], vec![]);
    let somebody = ObjectId::new(7);
    // At a distance of 3 metres one metre is 120 units on a display of 480.
    for (place, seen) in [
        (Vec3::new(1.0, 3.0, 0.0), "Some((440.0, 240.0, false)) true"),
        (Vec3::new(1.0, -3.0, 0.0), "Some((200.0, 240.0, true)) true"),
    ] {
        let log = Log::default();
        let mut interface = Interface::new(files());
        interface.open(Watcher(somebody, log.clone()));
        let scenery = Scenery { pointed: Some(somebody), ..Scenery::new([(somebody, place)]) };
        let (program, game) = (ProgramView::default(), InterfaceView::default());
        let view = View { sight: &scenery, ..View::new(&program, &game) };
        interface.frame(view, &[Input::PointerMoved(Vec2::ZERO)], 0.0, [640, 480]);
        assert_eq!(log.borrow().last().map(String::as_str), Some(seen));
    }
}

#[test]
fn the_player_can_give_an_action_another_key() {
    // 90 is the key Pause, 87 the space bar.
    let table = TwoDa::read(b"2DA V2.0\n\n language0 disabled\n0 90 0\n1 87 0\n2 87 1\n").expect("a whole table");
    let keys = |changes: &[KeySetting]| {
        let keys = KeyMap::new(&table, changes);
        [0, 1, 2, 3].map(|action| keys.key(action))
    };
    assert_eq!(keys(&[]), [Some(0xC5), Some(0x39), None, None]);
    let change = |action, key| KeySetting { action, key };
    assert_eq!(keys(&[change(0, Some(0x10)), change(1, None)]), [Some(0x10), None, None, None]);
}
