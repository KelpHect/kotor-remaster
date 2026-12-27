use std::collections::BTreeMap;
use std::fmt::Write as _;

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_script::{Action, signatures};

use crate::clock::Time;
use crate::content::Content;
use crate::object::{Object, ObjectType};
use crate::output::{Happening, Output};
use crate::world::World;

/// A record of a session, step by step, in the format of the C++ engine's `--state-trace`.
///
/// Every line has the number of the step, a time of the real world that is always 0 here, the game's time since the module
/// was ready, the kind of the line and its fields, with tabs between them. `engine/scripts/compare_traces.py` compares
/// two of them. A state is written when it changes; scripts and actions as they come.
///
/// It holds names, tags and numbers only, so it may be kept beside the tests.
#[derive(Debug)]
pub struct Trace {
    text: String,
    numbers: BTreeMap<u16, usize>,
    /// The module that the last lines are about, and when it was ready.
    module: Option<(ObjectId, Time)>,
    /// What was written last, by the kind of the line and its object.
    written: BTreeMap<(&'static str, ObjectId), String>,
    /// The names of the objects, such as `end_trask#1`, and how many had the same tag and template.
    names: BTreeMap<ObjectId, String>,
    alike: BTreeMap<(String, String), u32>,
}

impl Trace {
    /// An empty record.
    pub fn new(game: Game) -> Self {
        let numbers = signatures(game).iter().enumerate().map(|(number, signature)| (signature.action as u16, number));
        Self {
            text: "#kotor-state-trace\t1\n#meta\tsource\tengine\n#meta\tbuild\tke-game\n".to_owned(),
            numbers: numbers.collect(),
            module: None,
            written: BTreeMap::new(),
            names: BTreeMap::new(),
            alike: BTreeMap::new(),
        }
    }

    /// Adds what happened in a step and how the world looks after it. Call it once before the first step, too.
    pub fn add(&mut self, world: &World, content: &Content, output: &Output) {
        if self.module.is_none_or(|(module, _)| module != world.module.object) {
            self.module = Some((world.module.object, world.clock.now()));
            (self.written, self.names, self.alike) = Default::default();
            self.line(world, "mod", &["ready", world.module.name.as_str()]);
        }
        for happening in output.happenings() {
            match happening {
                Happening::Script { script, object } => {
                    let length = content.script(*script).map_or(0, |program| program.code().len());
                    let name = self.name(world, *object);
                    self.line(world, "run", &[script.as_str(), &name, &length.to_string()]);
                }
                Happening::Piece { script, object } => {
                    let name = self.name(world, *object);
                    self.line(world, "piece", &[script.as_str(), &name]);
                }
                Happening::Action(action) => self.action(world, *action),
                Happening::Answer { .. } | Happening::End => {}
            }
        }
        self.state(world, "area", world.area.object, |world| {
            world
                .objects
                .get(world.area.object)
                .map(|area| area.tag().to_string().to_ascii_lowercase())
                .unwrap_or_default()
        });
        for kind in [ObjectType::Creature, ObjectType::Placeable, ObjectType::Door] {
            for object in world.objects.of_type(kind) {
                if world.objects.placed().contains(&object.id()) {
                    let fields = self.object(world, object);
                    self.state(world, "obj", object.id(), |_| fields);
                }
            }
        }
        let gone: Vec<ObjectId> = self.names.keys().copied().filter(|id| !world.objects.contains(*id)).collect();
        for id in gone {
            if let Some(name) = self.names.remove(&id) {
                self.line(world, "obj_del", &[&name, &format!("0x{:x}", id.raw())]);
            }
        }
        let members: Vec<String> = world.party.members().iter().map(|id| self.name(world, *id)).collect();
        let party = [self.name(world, world.party.leader()), members.join(",")].join("\t");
        self.state(world, "party", ObjectId::INVALID, |_| party);
    }

    /// The record so far.
    pub fn text(&self) -> &str {
        &self.text
    }

    fn action(&mut self, world: &World, action: Action) {
        let number = self.numbers.get(&(action as u16)).map_or_else(|| action.to_string(), usize::to_string);
        self.line(world, "act", &[&number]);
    }

    fn state(&mut self, world: &World, kind: &'static str, id: ObjectId, fields: impl FnOnce(&World) -> String) {
        let fields = fields(world);
        if self.written.get(&(kind, id)) != Some(&fields) {
            self.line(world, kind, &[&fields]);
            self.written.insert((kind, id), fields);
        }
    }

    fn line(&mut self, world: &World, kind: &str, fields: &[&str]) {
        let since = self.module.map_or(0, |(_, ready)| world.clock.now().since(ready));
        let fields =
            fields.iter().map(|field| if field.is_empty() { "-" } else { field }).collect::<Vec<_>>().join("\t");
        // Writing to a string can't fail.
        let _ = writeln!(self.text, "{}\t0\t0:{since}\t{kind}\t{fields}", world.clock.step());
    }

    fn object(&mut self, world: &World, object: &Object) -> String {
        let (kind, appearance) = match object.object_type() {
            ObjectType::Creature => ("creature", object.creature().map(|creature| creature.appearance)),
            ObjectType::Placeable => ("placeable", None),
            _ => ("door", None),
        };
        let (at, facing) = (object.position(), object.orientation);
        [
            self.name(world, object.id()),
            format!("0x{:x}", object.id().raw()),
            kind.to_owned(),
            if object.template.is_empty() { "-".to_owned() } else { object.template.to_string() },
            number(at.x),
            number(at.y),
            number(at.z),
            number(facing.x),
            number(facing.y),
            object.hit_points.to_string(),
            "1".to_owned(),
            appearance.map_or_else(|| "-".to_owned(), |row| row.to_string()),
            "-".to_owned(),
            "-".to_owned(),
        ]
        .join("\t")
    }

    /// The tag of an object and a number that tells it from others with the same tag and template.
    fn name(&mut self, world: &World, id: ObjectId) -> String {
        if let Some(name) = self.names.get(&id) {
            return name.clone();
        }
        let Some(object) = world.objects.get(id) else { return "none".to_owned() };
        if world.party.player == id {
            return "PC#1".to_owned();
        }
        let tag = object.tag().to_string().to_ascii_lowercase();
        let tag = if tag.is_empty() { "-".to_owned() } else { tag };
        let count = self.alike.entry((tag.clone(), object.template.to_string())).or_default();
        *count += 1;
        let name = format!("{tag}#{count}");
        self.names.insert(id, name.clone());
        name
    }
}

/// Three decimals, and no minus before a zero.
fn number(value: f32) -> String {
    let text = format!("{value:.3}");
    if text == "-0.000" { "0.000".to_owned() } else { text }
}
