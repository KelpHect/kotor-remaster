//! A player who sees screens and uses their controls by name.

use std::path::PathBuf;
use std::{env, mem};

use ke_formats::Game;
use ke_frame::{Command, DrawItem, DrawList, ImageId, InterfaceView, Notice, ProgramCommand, ProgramView, SaveView};
use ke_ui::{Both, Input, Interface, Node, Output, Role, Screen, Sound, Source, View};

use crate::painter::{Picture, paint};
use crate::scenery::Scenery;
use crate::shipped::Shipped;

/// The screens of an installed game on a display, and what they show.
pub struct Player {
    pub interface: Interface,
    pub view: ProgramView,
    /// What the running game shows.
    pub game: InterfaceView,
    /// What the next frame tells the screens.
    pub notices: Vec<Notice>,
    /// The world behind the screens.
    pub scenery: Scenery,
    pub size: [u32; 2],
    /// Everything the screens asked for.
    pub output: Output,
    shipped: Shipped,
}

impl Player {
    pub fn k1(screen: impl Screen + 'static, size: [u32; 2]) -> Self {
        Self::of(Shipped::k1(), screen, size)
    }

    pub fn k2(screen: impl Screen + 'static, size: [u32; 2]) -> Self {
        Self::of(Shipped::k2(), screen, size)
    }

    pub fn of(shipped: Shipped, screen: impl Screen + 'static, size: [u32; 2]) -> Self {
        Self::with(shipped, screen, size, InterfaceView::default(), Scenery::default())
    }

    /// Somebody who plays, with something to see from the first frame on.
    pub fn with(
        shipped: Shipped,
        screen: impl Screen + 'static,
        size: [u32; 2],
        game: InterfaceView,
        scenery: Scenery,
    ) -> Self {
        let mut interface = Interface::new(shipped.clone());
        interface.open(screen);
        let (output, notices) = (Output::default(), Vec::new());
        let mut this = Self { interface, view: view(shipped.game()), game, notices, scenery, size, output, shipped };
        this.wait(0.0);
        this
    }

    /// Does something and applies what the screens want changed, as the program would.
    pub fn act(&mut self, inputs: &[Input]) {
        self.run(inputs, 0.0);
    }

    pub fn wait(&mut self, seconds: f32) {
        self.run(&[], seconds);
    }

    fn run(&mut self, inputs: &[Input], seconds: f32) {
        let notices = mem::take(&mut self.notices);
        let view = View { program: &self.view, game: &self.game, notices: &notices, sight: &self.scenery };
        let (_, output) = self.interface.frame(view, inputs, seconds, self.size);
        let has_answered = !output.program.is_empty() || !output.commands.is_empty();
        for command in &output.program {
            if let ProgramCommand::ChangeSettings(settings) = command {
                self.view.settings = (**settings).clone();
            }
        }
        for command in &output.commands {
            // The game does the simplest things at once, for the screens to go on.
            if let Command::SetPaused(paused) = command {
                self.game.paused = *paused;
            }
        }
        self.output.commands.extend(output.commands);
        self.output.program.extend(output.program);
        (self.output.cursor, self.output.hum, self.output.track) = (output.cursor, output.hum, output.track);
        self.output.sounds.extend(output.sounds);
        self.output.pointer = output.pointer.or(self.output.pointer);
        if has_answered {
            self.run(&[], 0.0);
        }
    }

    pub fn find(&self, tag: &str) -> Option<Node> {
        self.interface.describe().into_iter().find(|node| node.tag == tag)
    }

    fn node(&self, tag: &str) -> Node {
        self.find(tag).unwrap_or_else(|| panic!("no {tag} on {:?}", self.interface.open_layouts().last()))
    }

    /// What the controls of the topmost screen are.
    pub fn nodes(&self) -> Vec<Node> {
        self.interface.describe()
    }

    fn move_to(&mut self, node: &Node) {
        self.act(&[Input::PointerMoved((node.place.min + node.place.max) / 2.0)]);
    }

    pub fn point_at(&mut self, tag: &str) {
        self.move_to(&self.node(tag));
    }

    /// The rows of a list.
    pub fn rows(&self, tag: &str) -> Vec<Node> {
        self.nodes().into_iter().filter(|node| node.tag == tag && node.role == Role::Row).collect()
    }

    /// Points at a row, and turns the wheel first until it is there.
    pub fn point_at_row(&mut self, tag: &str, row: usize) {
        let list = self.node(tag).place;
        let place = self.rows(tag)[row].place;
        if place.max.y > list.max.y || place.min.y < list.min.y {
            self.point_at(tag);
        }
        // The lowest row can stay a part of a unit below the list.
        let mut before = None;
        while self.rows(tag)[row].place.max.y > list.max.y && before != Some(self.rows(tag)[row].place) {
            before = Some(self.rows(tag)[row].place);
            self.act(&[Input::Wheel(-1.0)]);
        }
        while self.rows(tag)[row].place.min.y < list.min.y {
            self.act(&[Input::Wheel(1.0)]);
        }
        self.move_to(&self.rows(tag)[row]);
    }

    pub fn click(&mut self) {
        self.act(&[Input::ButtonDown, Input::ButtonUp]);
    }

    pub fn press(&mut self, tag: &str) {
        self.point_at(tag);
        self.click();
    }

    pub fn press_row(&mut self, tag: &str, row: usize) {
        self.point_at_row(tag, row);
        self.click();
    }

    /// What the screens have asked for since the last time.
    pub fn commands(&mut self) -> Vec<ProgramCommand> {
        mem::take(&mut self.output.program)
    }

    /// What the screens have told the game to do since the last time.
    pub fn orders(&mut self) -> Vec<Command> {
        mem::take(&mut self.output.commands)
    }

    pub fn sounds(&mut self) -> Vec<Sound> {
        mem::take(&mut self.output.sounds)
    }

    /// The layout of the topmost screen.
    pub fn screen(&self) -> String {
        self.interface.open_layouts().last().unwrap_or_default().to_owned()
    }

    /// Controls that a screen asked for and its layout doesn't have, and pictures that the game doesn't have.
    pub fn missing(&self) -> Vec<String> {
        [self.interface.unknown_tags(), &self.shipped.missing.borrow()].concat()
    }

    /// Whatever the screen asks for exists, but for these pictures.
    pub fn finds_everything_but(&self, placeholders: &[&str]) {
        let missing: Vec<String> = self.missing().into_iter().filter(|name| !placeholders.contains(&&**name)).collect();
        assert!(missing.is_empty(), "{}: {missing:?}", self.screen());
    }

    /// Whoever can't see hears a name for everything that can be used.
    pub fn names_everything(&self) {
        for node in self.nodes().iter().filter(|node| node.role != Role::List) {
            assert!(!node.name.is_empty(), "{} {node:?}", self.screen());
        }
    }

    /// Everything that can be used lies on the display at every size.
    pub fn keeps_everything_on_the_display(&mut self) {
        for size in
            [[640, 480], [800, 600], [1280, 1024], [1366, 768], [1920, 1080], [3440, 1440], [3840, 2160], [720, 1280]]
        {
            self.size = size;
            self.wait(0.0);
            // The bar on the loading screen of K2 goes from one edge to a part of a unit beyond the other.
            for node in self.nodes().iter().filter(|node| ![Role::Row, Role::Progress].contains(&node.role)) {
                let is_inside = node.place.min.x >= 0.0
                    && node.place.min.y >= 0.0
                    && node.place.max.x <= size[0] as f32
                    && node.place.max.y <= size[1] as f32;
                assert!(is_inside, "{} at {size:?}: {node:?}", self.screen());
            }
        }
    }

    pub fn key(&mut self, key: u8) {
        self.act(&[Input::KeyDown { key, is_repeat: false }, Input::KeyUp(key)]);
    }

    pub fn write(&mut self, text: &str) {
        let letters: Vec<Input> = text.chars().map(Input::Letter).collect();
        self.act(&letters);
    }

    /// The text that a control shows, or those of all rows of a list.
    pub fn text(&self, tag: &str) -> String {
        let rows: Vec<String> = self.rows(tag).into_iter().map(|row| row.name).collect();
        if rows.is_empty() { self.find(tag).map_or_else(String::new, |node| node.name) } else { rows.join("|") }
    }

    /// An entry of the game's table of all texts.
    pub fn string(&mut self, strref: u32) -> String {
        self.shipped.text(strref)
    }

    /// What a row of a table is called.
    pub fn name_of(&mut self, table: &str, row: u16) -> String {
        let table = self.shipped.table(table).expect("the game has it");
        let name = table.int(row.into(), table.column("name")).expect("a number of a text");
        self.string(name as u32)
    }

    /// The number that a picture of the game has in drawing lists.
    pub fn picture(&mut self, name: &str) -> Option<ImageId> {
        self.shipped.image(name).map(|image| image.id)
    }

    /// Whether a picture is drawn right now.
    pub fn shows(&mut self, image: ImageId) -> bool {
        self.drawing().items.iter().any(|item| matches!(item, DrawItem::Quad(quad) if quad.image == Some(image)))
    }

    /// What is drawn right now.
    pub fn drawing(&mut self) -> DrawList {
        let view = View { program: &self.view, game: &self.game, notices: &[], sight: &self.scenery };
        self.interface.frame(view, &[], 0.0, self.size).0
    }

    /// Writes the picture into the folder in `KE_UI_PICTURES`, if there is one. With `KE_UI_ONLY` only pictures are painted that
    /// have one of its words in their names, such as `1024x768`.
    pub fn show(&mut self, name: &str) {
        let Some(folder) = env::var_os("KE_UI_PICTURES").map(PathBuf::from) else { return };
        let [width, height] = self.size;
        let name = format!("{name}-{width}x{height}.png");
        if env::var("KE_UI_ONLY").is_ok_and(|only| !only.split(',').any(|word| name.contains(word))) {
            return;
        }
        let list = self.drawing();
        let pictures = self.shipped.pictures.borrow();
        let mut target = Picture::new(self.size, [0, 0, 0, 255]);
        paint(&mut target, &list, |id| &pictures[id.0 as usize]);
        target.save(&folder.join(name)).expect("a writable folder");
    }
}

/// A made-up program with three saves, the last one of which is of another character.
fn view(game: Game) -> ProgramView {
    let (portraits, picture) =
        Both((["po_pfhc1", "po_pbastila"], "load_end_m01aa"), (["po_pfhh01", "po_pbaodur"], "load_201tel")).of(game);
    let save = |number: u32, name: &str, area: &str, played| SaveView {
        folder: format!("{number:06} - {name}"),
        number,
        name: name.into(),
        area: area.into(),
        played,
        portraits: portraits.map(str::to_owned).to_vec(),
        picture: picture.into(),
        has_cheated: false,
        is_modded: false,
        hero: if number < 3 { "Zaya Tarn".into() } else { "Bram".into() },
        saved: 1_104_561_007 + u64::from(number) * 100_000,
    };
    ProgramView {
        has_remaster: true,
        saves: vec![
            save(1, "AUTOSAVE", "Manaan - East Central", 4000),
            save(2, "First", "Taris - Hideout", 7265),
            save(3, "Second", "Dantooine", 90000),
        ],
        movies: ["01a", "02", "03", "biologo"].map(str::to_owned).to_vec(),
        window_sizes: vec![[1280, 720], [1920, 1080]],
        ..ProgramView::default()
    }
}
