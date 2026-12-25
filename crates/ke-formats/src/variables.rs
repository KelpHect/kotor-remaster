//! The variables that scripts keep on objects, areas and the module.

use ke_math::Vec3;

use crate::CodePage;
use crate::gff::{Struct, Value};
use crate::view::{Field, View, list_of, vec3, view};

/// The variables of one object, area or module.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Variables {
    /// Variables with a name (K1 0x0059aa80).
    pub named: Vec<(String, Variable)>,
    /// The flags that `SetLocalBoolean` sets, 32 per number (K1 0x0059b0f0).
    pub flags: Vec<u32>,
    /// The numbers that `SetLocalNumber` sets.
    pub numbers: Vec<u8>,
}

/// The value of a variable.
#[derive(Clone, Debug, PartialEq)]
pub enum Variable {
    /// A whole number.
    Int(i32),
    /// A number.
    Float(f32),
    /// A text.
    String(String),
    /// An object.
    Object(u32),
    /// A place.
    Location(Location),
}

view! {
    /// A place (K1 0x004ca800, K2 0x0053e100).
    pub struct Location {
        position: Vec3 = vec3(["PositionX", "PositionY", "PositionZ"]),
        orientation: Vec3 = vec3(["OrientationX", "OrientationY", "OrientationZ"]),
    }
}

impl View for Variables {
    fn view(from: &Struct, page: CodePage) -> Self {
        let table = from.structure("SWVarTable");
        let named = from.list("VarTable").iter().filter_map(|variable| {
            let value = match (variable.u32("Type")?, variable.get("Value")?) {
                (1, Value::I32(value)) => Variable::Int(*value),
                (2, Value::F32(value)) => Variable::Float(*value),
                (3, Value::String(_)) => Variable::String(String::get(variable, "Value", page)?),
                (4, Value::U32(value)) => Variable::Object(*value),
                (5, Value::Struct(value)) => Variable::Location(Location::read(value, page)),
                _ => return None,
            };
            Some((String::get(variable, "Name", page)?, value))
        });
        Self {
            named: named.collect(),
            flags: table.map(|table| list_of("BitArray", "Variable")(table, page)).unwrap_or_default(),
            numbers: table.map(|table| list_of("ByteArray", "Variable")(table, page)).unwrap_or_default(),
        }
    }
}
