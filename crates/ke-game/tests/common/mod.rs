//! Worlds and scripts made in code, for tests that need no files of the games.

#![allow(dead_code, reason = "each test program uses a part of it")]

use ke_formats::{Game, ResId, ResRef, ResType};
use ke_frame::{ObjectId, StepInput};
use ke_game::area::{self, Arrival};
use ke_game::object::{Hook, Kind, Object};
use ke_game::{Content, Happening, Output, World, step};
use ke_math::Vec3;
use ke_script::{Action, Program, signatures};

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

    /// Adds a script.
    pub fn script(&mut self, name: &str, code: Code) {
        let name = resref(name);
        self.content.insert(ResId::new(name, ResType::NCS), Program::new(name, &code.0));
    }

    /// Gives an object a script for an occasion.
    pub fn hook(&mut self, id: ObjectId, hook: Hook, script: &str) {
        self.world.objects.get_mut(id).expect("it is there").hooks.set(hook, resref(script));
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

    /// Makes one step and gives back which scripts ran on which objects, pieces included.
    pub fn step(&mut self) -> Vec<(String, ObjectId)> {
        step(&mut self.world, &self.content, &StepInput::default(), &mut self.output);
        let runs = self.output.happenings().iter().filter_map(|happening| match happening {
            Happening::Script { script, object } => Some((script.to_string(), *object)),
            Happening::Piece { script, object } => Some((format!("piece of {script}"), *object)),
            Happening::Action(_) => None,
        });
        runs.collect()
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

    /// This code with another behind it.
    pub fn with_call(self, more: Self) -> Self {
        self.with(&[&more.0])
    }

    /// 0 is the object that runs the script.
    pub fn object(self, value: u32) -> Self {
        self.with(&[&[0x04, 0x06], &value.to_be_bytes()])
    }

    /// Calls an action of K1 with all its arguments, which are on the stack.
    pub fn call(self, action: Action) -> Self {
        let number = signatures(Game::K1).iter().position(|signature| signature.action == action).expect("K1 has it");
        let arguments = signatures(Game::K1)[number].parameters.len() as u8;
        self.with(&[&[0x05, 0x00], &(number as u16).to_be_bytes(), &[arguments]])
    }

    /// A piece of the script for an action that runs it later. Its code comes here, although it is the last argument.
    pub fn piece(self, body: Self) -> Self {
        let body = body.end();
        let over = 6 + body.0.len() as i32;
        self.with(&[&[0x2c, 0x10], &[0; 8], &[0x1d, 0x00], &over.to_be_bytes(), &body.0])
    }

    pub fn end(self) -> Self {
        self.with(&[&[0x20, 0x00]])
    }
}

/// A script that does nothing.
pub fn nothing() -> Code {
    Code::new().end()
}
