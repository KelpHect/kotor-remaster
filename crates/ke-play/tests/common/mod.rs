//! Modules and scripts made in code, for tests that need no files of the games.

#![allow(dead_code, reason = "each test program uses a part of it")]

use std::collections::BTreeMap;
use std::sync::Arc;

use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::{Game, ReadError, ResId, ResRef, ResType, TwoDa};
use ke_game::area::Destination;
use ke_game::object::{Creature, Hooks, Kind, Object};
use ke_game::{Content, World, module};
use ke_play::{Library, PlayError, open_module};
use ke_script::{Action, Program, signatures};

/// Modules in memory.
#[derive(Default)]
pub struct Shelf(BTreeMap<ResRef, Content>);

impl Library for Shelf {
    fn module(&mut self, name: ResRef) -> Result<&Content, PlayError> {
        self.0.get(&name).ok_or(PlayError::Files(ReadError::Missing(ResId::new(name, ResType::RIM))))
    }
}

impl Shelf {
    /// Adds a module with one area, a waypoint `arrival` and a creature `guard` whose heartbeat runs the script `beat`.
    /// The variables of the campaign are the number `beats` and the switch `done`.
    pub fn add(&mut self, name: &str, beat: Code) {
        let mut content = Content::new(Game::K1);
        let entry = [
            ("Mod_Area_list", Value::List(vec![fields(6, &[("Area_Name", resource("area"))])])),
            ("Mod_Tag", text("module")),
        ];
        let guard =
            [("Tag", text("guard")), ("CurrentHitPoints", Value::I16(8)), ("ScriptHeartbeat", resource("beat"))];
        let lists = [
            ("UseTemplates", Value::U8(1)),
            ("Creature List", Value::List(vec![placed(4, "guard", "guard", 3.0)])),
            ("WaypointList", Value::List(vec![placed(5, "arrival", "", 5.0)])),
        ];
        for (file, kind, structure) in [
            ("module", ResType::IFO, fields(u32::MAX, &entry)),
            ("area", ResType::ARE, fields(u32::MAX, &[("Tag", text("area"))])),
            ("area", ResType::GIT, fields(u32::MAX, &lists)),
            ("guard", ResType::UTC, fields(u32::MAX, &guard)),
        ] {
            content.add(ResId::new(resref(file), kind), Gff::new(*b"GFF ", structure).write());
        }
        let variables = TwoDa::read(b"2DA V2.0\n\nname type\n0 beats Number\n1 done Boolean\n").expect("a table");
        content.insert(ResId::new(resref("globalcat"), ResType::TWO_DA), variables);
        content.insert(ResId::new(resref("beat"), ResType::NCS), beat.program("beat"));
        self.0.insert(resref(name), content);
    }

    /// The content of a module, to change it.
    pub fn content(&mut self, name: &str) -> &mut Content {
        self.0.get_mut(&resref(name)).expect("it was added")
    }

    /// A new campaign in a module.
    pub fn begin(&mut self, name: &str) -> World {
        let mut world = World::new(1);
        module::begin(&mut world, self.module(resref(name)).expect("it was added"));
        let player = Object::new(Kind::Creature(Box::<Creature>::default()), "player");
        let player = module::add_player(&mut world, player);
        // Its scripts are those of the games, and there are none here.
        world.objects.get_mut(player).expect("it was just added").hooks = Hooks::default();
        open_module(&mut world, self, &Destination::entry(resref(name))).expect("it opens");
        world
    }
}

fn fields(id: u32, fields: &[(&str, Value)]) -> Struct {
    let mut structure = Struct::new(id);
    fields.iter().for_each(|(label, value)| structure.set(label, value.clone()));
    structure
}

fn text(text: &str) -> Value {
    Value::String(text.as_bytes().to_vec())
}

fn resource(name: &str) -> Value {
    Value::ResRef(name.as_bytes().to_vec())
}

fn placed(id: u32, tag: &str, template: &str, x: f32) -> Struct {
    let numbers =
        [("XPosition", x), ("YPosition", 0.0), ("ZPosition", 0.0), ("XOrientation", 0.0), ("YOrientation", 1.0)];
    let mut structure = fields(id, &numbers.map(|(label, value)| (label, Value::F32(value))));
    structure.set("Tag", text(tag));
    structure.set("TemplateResRef", resource(template));
    structure
}

pub fn resref(name: &str) -> ResRef {
    ResRef::new(name).expect("a short name")
}

/// The code of a script. Arguments are pushed last to first.
#[derive(Clone, Default)]
pub struct Code(Vec<u8>);

impl Code {
    pub fn int(self, value: i32) -> Self {
        self.with(&[&[0x04, 0x03], &value.to_be_bytes()])
    }

    pub fn string(self, value: &str) -> Self {
        self.with(&[&[0x04, 0x05], &(value.len() as u16).to_be_bytes(), value.as_bytes()])
    }

    /// Calls an action with all its arguments, which are on the stack.
    pub fn call(self, action: Action) -> Self {
        let number = signatures(Game::K1).iter().position(|signature| signature.action == action).expect("K1 has it");
        let arguments = signatures(Game::K1)[number].parameters.len() as u8;
        self.with(&[&[0x05, 0x00], &(number as u16).to_be_bytes(), &[arguments]])
    }

    /// Adds the two whole numbers on top of the stack.
    pub fn add(self) -> Self {
        self.with(&[&[0x14, 0x20]])
    }

    /// Counts how often it ran in the variable `beats`, by this much each time.
    pub fn count_beats(by: i32) -> Self {
        Self::default()
            .string("beats")
            .call(Action::GetGlobalNumber)
            .int(by)
            .add()
            .string("beats")
            .call(Action::SetGlobalNumber)
    }

    pub fn object(self, value: u32) -> Self {
        self.with(&[&[0x04, 0x06], &value.to_be_bytes()])
    }

    /// The finished script.
    pub fn program(self, name: &str) -> Arc<Program> {
        Program::new(resref(name), &self.with(&[&[0x20, 0x00]]).0)
    }

    fn with(mut self, bytes: &[&[u8]]) -> Self {
        bytes.iter().for_each(|part| self.0.extend_from_slice(part));
        self
    }
}
