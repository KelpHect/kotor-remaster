//! The form that pieces of scripts and engine values have in the saves of the original. It is the same in both games
//! (K2 0x00703370, 0x006fed80, 0x005e5b40, 0x005e1e60, 0x0053e210, 0x0053e4c0).

use std::sync::Arc;

use ke_formats::ResRef;
use ke_formats::gff::{Struct, Value as Field};
use ke_frame::ObjectId;
use ke_math::Vec3;

use crate::{Continuation, Effect, Event, Location, Program, Talent, Text, Value};

/// The types of cells, as the original numbers them. The engine's own start at 16.
const INT: i8 = 3;
const FLOAT: i8 = 4;
const STRING: i8 = 5;
const OBJECT: i8 = 6;
const EFFECT: i8 = 16;
const EVENT: i8 = 17;
const LOCATION: i8 = 18;
const TALENT: i8 = 19;

/// The label of an engine value. The original misspells it.
const ENGINE_VALUE: &str = "GameDefinedStrct";

impl Continuation {
    /// Reads a piece from a save (K1 0x005d26f0). When the save doesn't hold the code, `find` looks for the script.
    ///
    /// `None` when there is no script to go on with, or when a cell has a type that doesn't exist.
    pub fn from_save(from: &Struct, find: impl FnOnce(ResRef) -> Option<Arc<Program>>) -> Option<Self> {
        let name = ResRef::from_bytes(from.string("Name").unwrap_or_default()).unwrap_or_default();
        let program = match from.binary("Code") {
            Some(code) if !code.is_empty() => Program::new(name, code),
            _ => find(name)?,
        };
        let no_stack = Struct::default();
        let kept = from.structure("Stack").unwrap_or(&no_stack);
        let stack: Vec<Value> = kept.list("Stack").iter().map(cell_from_save).collect::<Option<_>>()?;
        let base = kept.i32("BasePointer").unwrap_or_default().max(0) as u32;
        let position = from.i32("InstructionPtr").unwrap_or_default().max(0) as u32;
        Some(Self { program, position, base: base.min(stack.len() as u32), stack })
    }

    /// The form for a save (K1 0x005d47a0, 0x005d1d80).
    ///
    /// `StackSize` was the size of the whole stack when the piece was made. Nobody reads it, and here it is the size of the
    /// part that was kept.
    pub fn to_save(&self) -> Struct {
        let size = self.stack.len() as i32;
        let mut stack = structure([
            ("BasePointer", Field::I32(self.base as i32)),
            ("StackPointer", Field::I32(size)),
            // The original reserves sixteen cells more than it copies.
            ("TotalSize", Field::I32(if size == 0 { 0 } else { size + 16 })),
        ]);
        if size > 0 {
            stack
                .set("Stack", Field::List((0..).zip(&self.stack).map(|(id, value)| cell_to_save(id, value)).collect()));
        }
        let code = self.program.code();
        structure([
            ("CodeSize", Field::I32(code.len() as i32)),
            ("Code", Field::Binary(code.to_vec())),
            ("CRC", Field::U32(0)),
            ("InstructionPtr", Field::I32(self.position as i32)),
            ("SecondaryPtr", Field::I32(0)),
            ("Name", Field::String(self.program.name().as_str().into())),
            ("StackSize", Field::I32(size)),
            ("Stack", Field::Struct(stack)),
        ])
    }
}

fn structure<const N: usize>(fields: [(&str, Field); N]) -> Struct {
    let mut structure = Struct::default();
    for (label, value) in fields {
        structure.set(label, value);
    }
    structure
}

fn cell_from_save(from: &Struct) -> Option<Value> {
    let engine_value = || from.structure(ENGINE_VALUE);
    Some(match from.i8("Type")? {
        INT => from.i32("Value").unwrap_or_default().into(),
        FLOAT => from.f32("Value").unwrap_or_default().into(),
        STRING => Text::new(from.string("Value").unwrap_or_default()).into(),
        OBJECT => ObjectId::new(from.u32("Value").unwrap_or_default()).into(),
        EFFECT => Effect::from_save(engine_value()?).into(),
        EVENT => Event::from_save(engine_value()?).into(),
        LOCATION => Location::from_save(engine_value()?).into(),
        TALENT => Talent::from_save(engine_value()?).into(),
        _ => return None,
    })
}

fn cell_to_save(id: u32, value: &Value) -> Struct {
    let engine_value = |kind: i8, value: Struct| {
        let id = (kind - EFFECT) as u32;
        (kind, ENGINE_VALUE, Field::Struct(Struct { id, ..value }))
    };
    let (kind, label, field) = match value {
        Value::Int(value) => (INT, "Value", Field::I32(*value)),
        Value::Float(value) => (FLOAT, "Value", Field::F32(*value)),
        Value::String(value) => (STRING, "Value", Field::String(value.as_bytes().into())),
        Value::Object(value) => (OBJECT, "Value", Field::U32(value.raw())),
        Value::Effect(value) => engine_value(EFFECT, value.to_save()),
        Value::Event(value) => engine_value(EVENT, value.to_save()),
        Value::Location(value) => engine_value(LOCATION, value.to_save()),
        Value::Talent(value) => engine_value(TALENT, value.to_save()),
    };
    Struct { id, ..structure([("Type", Field::I8(kind)), (label, field)]) }
}

/// Adds numbered parameters: a list of structs with one field each. An empty list is left out.
fn add_list<T>(to: &mut Struct, label: &str, (id, name): (u32, &str), values: &[T], field: impl Fn(&T) -> Field) {
    if !values.is_empty() {
        let items = values.iter().map(|value| Struct { id, ..structure([(name, field(value))]) });
        to.set(label, Field::List(items.collect()));
    }
}

/// Fills an array as far as the list goes.
fn fill<T, const N: usize>(mut values: [T; N], list: &[Struct], read: impl Fn(&Struct) -> Option<T>) -> [T; N] {
    for (value, item) in values.iter_mut().zip(list) {
        if let Some(saved) = read(item) {
            *value = saved;
        }
    }
    values
}

impl Effect {
    /// Reads an effect from a save (K1 0x005043a0).
    pub fn from_save(from: &Struct) -> Self {
        let unset = Self::default();
        let mut ints: Vec<i32> =
            from.list("IntList").iter().map(|item| item.i32("Value").unwrap_or_default()).collect();
        // The list may be shorter than announced, but no save announces more than some twenty.
        let count = from.i32("NumIntegers").unwrap_or_default().clamp(0, 256) as usize;
        ints.resize(count.max(ints.len()), 0);
        Self {
            id: from.u64("Id").unwrap_or_default(),
            kind: from.u16("Type").unwrap_or_default(),
            subtype: from.u16("SubType").unwrap_or_default(),
            duration: from.f32("Duration").unwrap_or_default(),
            expire_day: from.u32("ExpireDay").unwrap_or_default(),
            expire_time: from.u32("ExpireTime").unwrap_or_default(),
            creator: ObjectId::new(from.u32("CreatorId").unwrap_or_default()),
            spell: from.u32("SpellId").unwrap_or_default() as i32,
            exposed: from.i32("IsExposed").unwrap_or_default() != 0,
            skip_on_load: from.u8("SkipOnLoad").unwrap_or_default() != 0,
            ints,
            floats: fill(unset.floats, from.list("FloatList"), |item| item.f32("Value")),
            strings: fill(unset.strings, from.list("StringList"), |item| item.string("Value").map(Text::new)),
            objects: fill(unset.objects, from.list("ObjectList"), |item| item.u32("Value").map(ObjectId::new)),
            links: unset.links,
        }
    }

    /// The form for a save (K1 0x00503790). The effects that this one joins aren't in it.
    pub fn to_save(&self) -> Struct {
        let mut to = structure([
            ("Id", Field::U64(self.id)),
            ("Type", Field::U16(self.kind)),
            ("SubType", Field::U16(self.subtype)),
            ("Duration", Field::F32(self.duration)),
            ("SkipOnLoad", Field::U8(self.skip_on_load.into())),
            ("ExpireDay", Field::U32(self.expire_day)),
            ("ExpireTime", Field::U32(self.expire_time)),
            ("CreatorId", Field::U32(self.creator.raw())),
            ("SpellId", Field::U32(self.spell as u32)),
            ("IsExposed", Field::I32(self.exposed.into())),
            ("NumIntegers", Field::I32(self.ints.len() as i32)),
        ]);
        add_list(&mut to, "IntList", (3, "Value"), &self.ints, |value| Field::I32(*value));
        add_list(&mut to, "FloatList", (4, "Value"), &self.floats, |value| Field::F32(*value));
        add_list(&mut to, "StringList", (5, "Value"), &self.strings, |value| Field::String(value.as_bytes().into()));
        add_list(&mut to, "ObjectList", (6, "Value"), &self.objects, |value| Field::U32(value.raw()));
        to
    }
}

impl Event {
    /// Reads an event from a save (K1 0x004d79b0).
    pub fn from_save(from: &Struct) -> Self {
        let list = |label| from.list(label).iter();
        Self {
            kind: from.u16("EventType").unwrap_or_default(),
            ints: list("IntList").map(|item| item.i32("Parameter").unwrap_or_default()).collect(),
            floats: list("FloatList").map(|item| item.f32("Parameter").unwrap_or_default()).collect(),
            strings: list("StringList").map(|item| Text::new(item.string("Parameter").unwrap_or_default())).collect(),
            objects: list("ObjectList").map(|item| ObjectId::new(item.u32("Parameter").unwrap_or_default())).collect(),
        }
    }

    /// The form for a save (K1 0x004d73a0).
    pub fn to_save(&self) -> Struct {
        const ITEM: (u32, &str) = (0x69, "Parameter");
        let mut to = structure([("EventType", Field::U16(self.kind))]);
        add_list(&mut to, "IntList", ITEM, &self.ints, |value| Field::I32(*value));
        add_list(&mut to, "FloatList", ITEM, &self.floats, |value| Field::F32(*value));
        add_list(&mut to, "StringList", ITEM, &self.strings, |value| Field::String(value.as_bytes().into()));
        add_list(&mut to, "ObjectList", ITEM, &self.objects, |value| Field::U32(value.raw()));
        to
    }
}

impl Location {
    /// Reads a location from a save (K1 0x004ca800).
    pub fn from_save(from: &Struct) -> Self {
        let vector = |labels: [&str; 3]| Vec3::from(labels.map(|label| from.f32(label).unwrap_or_default()));
        Self {
            position: vector(["PositionX", "PositionY", "PositionZ"]),
            orientation: vector(["OrientationX", "OrientationY", "OrientationZ"]),
        }
    }

    /// The form for a save (K1 0x004ca8e0).
    pub fn to_save(&self) -> Struct {
        structure([
            ("OrientationX", Field::F32(self.orientation.x)),
            ("OrientationY", Field::F32(self.orientation.y)),
            ("OrientationZ", Field::F32(self.orientation.z)),
            ("PositionX", Field::F32(self.position.x)),
            ("PositionY", Field::F32(self.position.y)),
            ("PositionZ", Field::F32(self.position.z)),
        ])
    }
}

impl Talent {
    /// Reads a talent from a save (K1 0x004caaf0).
    pub fn from_save(from: &Struct) -> Self {
        Self {
            kind: from.i32("Type").unwrap_or_default(),
            id: from.i32("ID").unwrap_or_default(),
            multi_class: from.u8("MultiClass").unwrap_or_default(),
            item: ObjectId::new(from.u32("Item").unwrap_or_default()),
            item_property: from.i32("ItemPropertyIndex").unwrap_or_default(),
            caster_level: from.u8("CasterLevel").unwrap_or_default(),
            meta_type: from.u8("MetaType").unwrap_or_default(),
        }
    }

    /// The form for a save (K1 0x004caa50).
    pub fn to_save(&self) -> Struct {
        structure([
            ("ID", Field::I32(self.id)),
            ("Type", Field::I32(self.kind)),
            ("MultiClass", Field::U8(self.multi_class)),
            ("Item", Field::U32(self.item.raw())),
            ("ItemPropertyIndex", Field::I32(self.item_property)),
            ("CasterLevel", Field::U8(self.caster_level)),
            ("MetaType", Field::U8(self.meta_type)),
        ])
    }
}
