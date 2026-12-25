use std::sync::Arc;

use ke_frame::ObjectId;
use ke_math::Vec3;

use crate::{Constant, Continuation, Effect, Event, Fault, Kind, Location, Parameter, Talent, Text, Value};

/// One argument of a call.
#[derive(Clone, Debug, PartialEq)]
pub enum Argument {
    /// A value of one cell.
    Value(Value),
    /// Three decimal numbers.
    Vector(Vec3),
    /// A piece of the script to run later.
    Command(Continuation),
}

/// The arguments of a call, in the order of the action's declaration.
///
/// The machine has checked their types, so reading one fails only when the game asks for something the action doesn't
/// have. K1 lacks some arguments that K2 added at the end: read those with `unwrap_or`.
#[derive(Debug, Default)]
pub struct Args {
    pub(crate) list: Vec<Argument>,
}

macro_rules! readers {
    ($($(#[$doc:meta])* $name:ident -> $type:ty: $pattern:pat => $value:expr;)+) => {
        impl Args {
            $(
                $(#[$doc])*
                ///
                /// # Errors
                ///
                /// Fails when the action has no such argument.
                pub fn $name(&self, index: usize) -> Result<$type, Fault> {
                    match self.list.get(index) {
                        Some($pattern) => Ok($value),
                        _ => Err(Fault::Arguments),
                    }
                }
            )+
        }
    };
}

readers! {
    /// A whole number.
    int -> i32: Argument::Value(Value::Int(value)) => *value;
    /// A whole number that means yes unless it is 0.
    bool -> bool: Argument::Value(Value::Int(value)) => *value != 0;
    /// A decimal number.
    float -> f32: Argument::Value(Value::Float(value)) => *value;
    /// A string.
    string -> &Text: Argument::Value(Value::String(value)) => value;
    /// An object.
    object -> ObjectId: Argument::Value(Value::Object(value)) => *value;
    /// Three decimal numbers.
    vector -> Vec3: Argument::Vector(value) => *value;
    /// An effect.
    effect -> &Arc<Effect>: Argument::Value(Value::Effect(value)) => value;
    /// An event.
    event -> &Arc<Event>: Argument::Value(Value::Event(value)) => value;
    /// A place and a direction.
    location -> &Arc<Location>: Argument::Value(Value::Location(value)) => value;
    /// Something a creature can do.
    talent -> &Arc<Talent>: Argument::Value(Value::Talent(value)) => value;
    /// A piece of the script to run later.
    command -> &Continuation: Argument::Command(value) => value;
}

impl Parameter {
    /// What the game gets when an old script passes fewer arguments than the action has. `object` runs the script.
    pub(crate) fn missing(&self, object: ObjectId) -> Option<Argument> {
        Some(match (self.default, self.kind) {
            (Some(Constant::Int(value)), _) => Argument::Value(value.into()),
            (Some(Constant::Float(value)), _) => Argument::Value(value.into()),
            (Some(Constant::String(value)), _) => Argument::Value(Text::from(value).into()),
            (Some(Constant::Object(ObjectId::SELF)), _) => Argument::Value(object.into()),
            (Some(Constant::Object(value)), _) => Argument::Value(value.into()),
            (Some(Constant::Vector(value)), _) => Argument::Vector(value),
            (None, Kind::Vector) => Argument::Vector(Vec3::ZERO),
            (None, kind) => Argument::Value(Value::unset(kind)?),
        })
    }
}

/// What an action gives back to the script.
#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    /// Nothing.
    Nothing,
    /// A value of one cell.
    Value(Value),
    /// Three decimal numbers.
    Vector(Vec3),
    /// What the original answers when it knows nothing: 0, an empty string, no object. Fits every action.
    Unset,
}

impl From<()> for Answer {
    fn from((): ()) -> Self {
        Self::Nothing
    }
}

impl From<Vec3> for Answer {
    fn from(vector: Vec3) -> Self {
        Self::Vector(vector)
    }
}

impl<T: Into<Value>> From<T> for Answer {
    fn from(value: T) -> Self {
        Self::Value(value.into())
    }
}
