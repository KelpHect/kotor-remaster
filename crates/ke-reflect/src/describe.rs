use std::fmt;

use crate::Encoder;
use crate::versions::{Reach, definitions};

/// Gives the description of a type. It is a function and not a reference, so that a type can contain itself.
pub type Describe = fn() -> &'static Type;

/// What files and tools know about a type.
#[derive(Debug)]
pub struct Type {
    /// The name of its definition. Empty for numbers, texts, lists and other types that files don't name.
    pub name: &'static str,
    /// The documentation of its definition.
    pub docs: &'static str,
    /// Counts up when the stored form changes.
    pub version: u32,
    /// The type that held the older versions.
    pub previous: Option<Describe>,
    /// What its values look like.
    pub kind: Kind,
}

/// What the values of a type look like.
#[derive(Debug)]
pub enum Kind {
    /// True or false.
    Bool,
    /// A whole number that is never negative.
    Unsigned {
        /// 8, 16, 32 or 64.
        bits: u32,
    },
    /// A whole number.
    Signed {
        /// 8, 16, 32 or 64.
        bits: u32,
    },
    /// A number with 32 bits.
    F32,
    /// A number with 64 bits.
    F64,
    /// A text.
    Text,
    /// Any JSON.
    Json,
    /// A value or nothing.
    Option(Describe),
    /// Any number of values of one type.
    List(Describe),
    /// Different values of one type, always in the same order.
    Set(Describe),
    /// A fixed number of values of one type.
    Array {
        /// Their type.
        item: Describe,
        /// How many.
        length: usize,
    },
    /// Values found by a key, in the order of the keys.
    Map {
        /// The type of the keys.
        key: Describe,
        /// The type of the values.
        value: Describe,
    },
    /// Fields of different types.
    Struct(Fields),
    /// One of several forms, each with its own fields.
    Enum(&'static [Variant]),
}

/// The fields of a struct or of one form of an enum.
#[derive(Debug)]
pub struct Fields {
    /// Whether the fields have names. Otherwise only their order counts, as in a tuple.
    pub named: bool,
    /// The fields that files hold, in the order in which they are stored.
    pub stored: &'static [Field],
    /// The names of the fields that no file holds, because the owner rebuilds them after loading.
    pub rebuilt: &'static [&'static str],
}

/// A field that files hold.
#[derive(Debug)]
pub struct Field {
    /// Its name, or its position in a tuple.
    pub name: &'static str,
    /// Its documentation.
    pub docs: &'static str,
    /// Its type.
    pub describe: Describe,
    /// What its numbers count, such as `m` or `s`. Empty when there is nothing to say.
    pub unit: &'static str,
    /// Which numbers people and tools may give it.
    pub limits: Limits,
    /// Writes the value that stands in for a missing one.
    pub default: Option<fn(&mut Encoder)>,
    /// The version of the type that introduced the field.
    pub since: u32,
}

/// One form of an enum.
#[derive(Debug)]
pub struct Variant {
    /// Its name.
    pub name: &'static str,
    /// Its documentation.
    pub docs: &'static str,
    /// The version of the type that introduced it.
    pub since: u32,
    /// Its fields.
    pub fields: Fields,
}

/// The smallest and the largest number allowed, for each number in a field.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limits {
    /// The smallest.
    pub min: Option<f64>,
    /// The largest.
    pub max: Option<f64>,
}

impl Type {
    /// The description of a type that files don't name.
    pub const fn unnamed(kind: Kind) -> Self {
        Self { name: "", docs: "", version: 1, previous: None, kind }
    }

    /// The structs and enums that the type consists of, each once, itself first.
    ///
    /// # Panics
    ///
    /// Panics when two of them share a name, because files couldn't tell them apart.
    pub fn definitions(&'static self) -> Vec<&'static Self> {
        definitions(self, Reach::Current)
    }
}

impl Fields {
    /// The only field of a type such as `struct Metres(f32)`. Files write such a type like the one it wraps.
    pub fn transparent(&self) -> Option<&'static Field> {
        if let (false, [field]) = (self.named, self.stored) { Some(field) } else { None }
    }
}

impl Limits {
    /// Whether a number lies within. One that isn't a number never does, unless there are no limits.
    pub(crate) fn allow(self, value: f64) -> bool {
        self.min.is_none_or(|min| value >= min) && self.max.is_none_or(|max| value <= max)
    }

    /// What both allow.
    pub(crate) fn and(self, other: Self) -> Self {
        let both = |a: Option<f64>, b: Option<f64>, pick: fn(f64, f64) -> f64| match (a, b) {
            (Some(a), Some(b)) => Some(pick(a, b)),
            (a, b) => a.or(b),
        };
        Self { min: both(self.min, other.min, f64::max), max: both(self.max, other.max, f64::min) }
    }
}

impl fmt::Display for Limits {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match (self.min, self.max) {
            (Some(min), Some(max)) => write!(f, "{min} to {max}"),
            (Some(min), None) => write!(f, "{min} or more"),
            (None, Some(max)) => write!(f, "{max} or less"),
            (None, None) => f.write_str("any number"),
        }
    }
}
