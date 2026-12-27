//! Worlds and scripts made in code, for tests that need no files of the games.

#![allow(dead_code, reason = "each test program uses a part of it")]

pub mod arena;
pub mod course;
pub mod figure;
pub mod goods;
pub mod pilot;
pub mod place;
pub mod saved;
pub mod talks;

use std::path::PathBuf;
use std::sync::Arc;

use ke_formats::{Game, Install, ResId, ResRef, ResType, TalkTable, TwoDa, WalkFace, Walkmesh};
use ke_frame::{Command, ObjectId, StepInput};
use ke_game::area::{self, Arrival, Destination};
use ke_game::object::{Hook, Kind, Object};
use ke_game::script::Ctx;
use ke_game::trigger::Region;
use ke_game::{Content, Happening, Lengths, Output, World, module, step};
use ke_math::Vec3;
use ke_rules::{Rules, testing};
use ke_script::{Action, Machine, Program, signatures};

/// A world, what it knows and what the last step put out.
pub struct Play {
    pub world: World,
    pub content: Content,
    pub output: Output,
}

impl Play {
    /// A module and an area with nothing in them.
    pub fn new(game: Game) -> Self {
        let mut world = World::new(1);
        world.module.object = world.add(Object::new(Kind::Module, "module"));
        world.area.object = world.add(Object::new(Kind::Area, "area"));
        Self { world, content: Content::new(game), output: Output::recording() }
    }

    /// Adds the made-up tables of the rules.
    pub fn add_rules(&mut self) {
        let game = self.content.game();
        let find = if game == Game::K1 { testing::tables } else { testing::k2_tables };
        let read = |name: &str| {
            let table = find(name)?;
            self.content.insert(ResId::new(resref(name), ResType::TWO_DA), table.clone());
            Some(table)
        };
        Rules::load(game, read).expect("the made-up tables are whole");
    }

    /// Adds a script.
    pub fn script(&mut self, name: &str, code: Code) {
        let name = resref(name);
        self.content.insert(ResId::new(name, ResType::NCS), Program::new(name, &code.0));
    }

    /// Adds a table from its columns, and a label and the cells of each row. `****` is an empty cell.
    pub fn rows(&mut self, name: &str, text: &str) {
        self.content.insert(ResId::new(resref(name), ResType::TWO_DA), testing::table(text));
    }

    /// Gives an object a script for an occasion.
    pub fn hook(&mut self, id: ObjectId, hook: Hook, script: &str) {
        self.world.objects.get_mut(id).expect("it is there").hooks.set(hook, resref(script));
    }

    /// Adds a table, from its text.
    pub fn table(&mut self, name: &str, text: &str) {
        let table = TwoDa::read(text.as_bytes()).expect("a table");
        self.content.insert(ResId::new(resref(name), ResType::TWO_DA), table);
    }

    /// Adds texts by their numbers. The game has no others then.
    pub fn texts(&mut self, texts: &[(u32, &str)]) {
        const ENTRY: usize = 40;
        let count = texts.iter().map(|(number, _)| *number as usize + 1).max().unwrap_or(0);
        let mut file = b"TLK V3.0".to_vec();
        for number in [0, count, 20 + count * ENTRY] {
            file.extend((number as u32).to_le_bytes());
        }
        file.resize(20 + count * ENTRY, 0);
        for (number, text) in texts {
            let entry = 20 + *number as usize * ENTRY;
            let offset = file.len() - (20 + count * ENTRY);
            // It has a text, whose place and length follow behind the name of a sound and two numbers.
            file[entry] = 1;
            file[entry + 28..entry + 32].copy_from_slice(&(offset as u32).to_le_bytes());
            file[entry + 32..entry + 36].copy_from_slice(&(text.len() as u32).to_le_bytes());
            file.extend(text.as_bytes());
        }
        self.content.insert_texts(TalkTable::read(file).expect("a talk table"));
    }

    /// An object that has to be there, to change it.
    pub fn object(&mut self, id: ObjectId) -> &mut Object {
        self.world.objects.get_mut(id).expect("it is there")
    }

    /// Adds an object to the area.
    pub fn place(&mut self, kind: Kind, tag: &str, x: f32) -> ObjectId {
        let id = self.world.add(Object::new(kind, tag).at(Vec3::new(x, 0.0, 0.0)));
        area::enter(&mut self.world, id, Arrival::New);
        id
    }

    pub fn creature(&mut self, tag: &str, x: f32) -> ObjectId {
        self.place(Kind::Creature(Box::default()), tag, x)
    }

    /// Makes a creature the player's character.
    pub fn player(&mut self, x: f32) -> ObjectId {
        let id = self.world.add(Object::new(Kind::Creature(Box::default()), "player").at(Vec3::new(x, 0.0, 0.0)));
        self.world.party.player = id;
        self.world.party.join(id);
        area::enter(&mut self.world, id, Arrival::New);
        id
    }

    /// Adds a trigger, or something else with ground of its own, with these corners.
    pub fn ground(&mut self, kind: Kind, tag: &str, corners: &[(f32, f32)]) -> ObjectId {
        let id = self.place(kind, tag, corners[0].0);
        let outline = corners.iter().map(|(x, y)| Vec3::new(*x, *y, 0.0)).collect();
        self.world.area.regions.push(Region::new(id, outline));
        id
    }

    /// Makes one step and gives back which scripts ran on which objects, pieces included.
    pub fn step(&mut self) -> Vec<(String, ObjectId)> {
        self.step_with(Vec::new())
    }

    /// Runs a script on an object and makes a step. Gives back the same.
    pub fn run(&mut self, script: &str, object: ObjectId) -> Vec<(String, ObjectId)> {
        self.step_with(vec![Command::RunScript { script: resref(script), object }])
    }

    /// Makes one step with these commands. Gives back the same.
    pub fn step_with(&mut self, commands: Vec<Command>) -> Vec<(String, ObjectId)> {
        step(&mut self.world, &self.content, &StepInput { commands, ..StepInput::default() }, &mut self.output);
        self.runs()
    }

    /// Does something between two steps as a handler would, and gives back which scripts ran right away.
    pub fn act(&mut self, what: impl FnOnce(&mut Ctx<'_>)) -> Vec<(String, ObjectId)> {
        let mut machine = Machine::new(self.content.game());
        self.output.clear();
        what(&mut Ctx::new(&mut self.world, &self.content, &mut self.output, &mut machine));
        self.runs()
    }

    /// Lets the player or a tool do something in one step, and gives back which scripts ran.
    pub fn obey(&mut self, command: Command) -> Vec<(String, ObjectId)> {
        let input = StepInput { commands: vec![command], ..StepInput::default() };
        step(&mut self.world, &self.content, &input, &mut self.output);
        self.runs()
    }

    /// Which scripts ran in the last step on which objects, pieces included.
    pub fn runs(&self) -> Vec<(String, ObjectId)> {
        let runs = self.output.happenings().iter().filter_map(|happening| match happening {
            Happening::Script { script, object } => Some((script.to_string(), *object)),
            Happening::Piece { script, object } => Some((format!("piece of {script}"), *object)),
            Happening::Action(_) | Happening::Answer { .. } | Happening::End => None,
        });
        runs.collect()
    }

    /// Runs a script on an object in one step, and gives back what was printed. It has to run without a fault.
    pub fn printed(&mut self, object: ObjectId, code: Code) -> Vec<String> {
        let script = resref("printing");
        self.script("printing", code.end());
        let input = StepInput { commands: vec![Command::RunScript { script, object }], ..StepInput::default() };
        step(&mut self.world, &self.content, &input, &mut self.output);
        assert!(self.output.failed.is_empty(), "{:?}", self.output.failed);
        self.output.printed.clone()
    }

    /// Makes steps until something runs, and gives back their number and what it was.
    pub fn until_something_runs(&mut self) -> (u32, Vec<(String, ObjectId)>) {
        for steps in 1..=10_000 {
            let runs = self.step();
            if !runs.is_empty() {
                return (steps, runs);
            }
        }
        panic!("nothing ran in 10,000 steps");
    }
}

/// The install that an environment variable names.
pub fn install(variable: &str) -> Install {
    let root = PathBuf::from(std::env::var_os(variable).unwrap_or_else(|| panic!("{variable} isn't set")));
    Install::open(root).expect("an install")
}

/// What a module of an install needs.
pub fn load(install: &Install, name: &str) -> Content {
    let mut resources = install.resources().clone();
    resources.mount_module(resref(name), None).expect("the module");
    let texts = install.talk_table().expect("the texts");
    let lengths = Lengths::read(&resources).expect("the recordings");
    let content = Content::read(install.game(), Arc::new(texts), &resources).expect("readable files");
    content.with_lengths(Arc::new(lengths))
}

/// A campaign that starts in a module, with a player's character of no particular kind.
pub fn begin(content: &Content, name: &str) -> World {
    let mut world = World::new(1);
    module::begin(&mut world, content);
    module::add_player(&mut world, Object::new(Kind::Creature(Box::default()), "player"));
    module::open(&mut world, content, &Destination::entry(resref(name))).expect("the module opens");
    world
}

/// A mesh for a door or a placeable: a wall across the x axis, four metres wide and three high.
pub fn wall() -> Arc<Walkmesh> {
    let face = |vertices| WalkFace { vertices, surface: 0, normal: Vec3::X, distance: 0.0 };
    Arc::new(Walkmesh {
        in_area: false,
        position: Vec3::ZERO,
        use_points: [Vec3::ZERO; 2],
        vertices: [(-2.0, 0.0), (2.0, 0.0), (2.0, 3.0), (-2.0, 3.0)].map(|(y, z)| Vec3::new(0.0, y, z)).to_vec(),
        faces: vec![face([0, 1, 2]), face([0, 2, 3])],
        neighbours: Vec::new(),
        boxes: Vec::new(),
        borders: Vec::new(),
    })
}

pub fn resref(name: &str) -> ResRef {
    ResRef::new(name).expect("a short name")
}

/// What `step` gives for a script that ran on an object.
pub fn ran(script: &str, object: ObjectId) -> (String, ObjectId) {
    (script.to_owned(), object)
}

/// The code of a script, put together instruction by instruction. Arguments are pushed last to first.
#[derive(Clone, Default)]
pub struct Code(Vec<u8>);

impl Code {
    pub fn new() -> Self {
        Self::default()
    }

    fn with(mut self, bytes: &[&[u8]]) -> Self {
        bytes.iter().for_each(|part| self.0.extend_from_slice(part));
        self
    }

    pub fn int(self, value: i32) -> Self {
        self.with(&[&[0x04, 0x03], &value.to_be_bytes()])
    }

    pub fn float(self, value: f32) -> Self {
        self.with(&[&[0x04, 0x04], &value.to_be_bytes()])
    }

    pub fn string(self, value: &str) -> Self {
        self.with(&[&[0x04, 0x05], &(value.len() as u16).to_be_bytes(), value.as_bytes()])
    }

    /// Whether the last two whole numbers are the same.
    pub fn equal(self) -> Self {
        self.with(&[&[0x0b, 0x20]])
    }

    /// This code with another behind it.
    pub fn with_call(self, more: Self) -> Self {
        self.with(&[&more.0])
    }

    /// 0 is the object that runs the script.
    pub fn object(self, value: u32) -> Self {
        self.with(&[&[0x04, 0x06], &value.to_be_bytes()])
    }

    /// Calls an action with all its arguments, which are on the stack. Those that both games have, have the same number.
    pub fn call(self, action: Action) -> Self {
        let find = |game: Game| {
            let number = signatures(game).iter().position(|signature| signature.action == action)?;
            Some((number as u16, signatures(game)[number].parameters.len() as u8))
        };
        let (number, arguments) = find(Game::K1).or_else(|| find(Game::K2)).expect("a game has it");
        self.with(&[&[0x05, 0x00], &number.to_be_bytes(), &[arguments]])
    }

    /// Calls an action to which K2 gives more arguments than K1, with this number of them.
    pub fn call_with(self, action: Action, arguments: u8) -> Self {
        let number = signatures(Game::K2).iter().position(|signature| signature.action == action).expect("K2 has it");
        self.with(&[&[0x05, 0x00], &(number as u16).to_be_bytes(), &[arguments]])
    }

    /// A piece of the script for an action that runs it later. Its code comes here, although it is the last argument.
    pub fn piece(self, body: Self) -> Self {
        let body = body.end();
        let over = 6 + body.0.len() as i32;
        self.with(&[&[0x2c, 0x10], &[0; 8], &[0x1d, 0x00], &over.to_be_bytes(), &body.0])
    }

    /// Pushes the cell on top of the stack once more.
    pub fn copy_top(self) -> Self {
        self.with(&[&[0x03, 0x01], &(-4_i32).to_be_bytes(), &4_u16.to_be_bytes()])
    }

    pub fn end(self) -> Self {
        self.with(&[&[0x20, 0x00]])
    }

    /// The instructions.
    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

/// A script that does nothing.
pub fn nothing() -> Code {
    Code::new().end()
}
