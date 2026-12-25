use std::fmt;
use std::time::{Duration, Instant};

use crate::json::{Json, JsonError};
use crate::{Describe, PartError, Reflect, Value};

/// A part of the engine that tools can give commands and ask questions.
///
/// Write [`#[commands]`](macro@crate::commands) over an `impl` block. Each function in it becomes a command with the
/// name, the documentation, the parameters and the answer of the function. One that takes `&self` is a query and changes
/// nothing.
///
/// ```
/// use ke_reflect::json::Json;
/// use ke_reflect::{Call, CommandError, Commands, Deadline, Reflect, commands};
///
/// struct Lamp {
///     lumens: f32,
/// }
///
/// #[commands]
/// impl Lamp {
///     /// Makes the lamp brighter, or darker with a factor below 1.
///     fn brighten(&mut self, #[reflect(range = 0.0..=10.0, default = 2.0)] factor: f32) -> Result<Light, CommandError> {
///         if self.lumens == 0.0 {
///             return Err("the lamp is off; switch it on first".into());
///         }
///         self.lumens *= factor;
///         Ok(Light { lumens: self.lumens })
///     }
/// }
///
/// /// What the lamp gives.
/// #[derive(Reflect)]
/// struct Light {
///     #[reflect(unit = "lm")]
///     lumens: f32,
/// }
///
/// let [brighten] = &Lamp::commands()[..] else { panic!("one function, one command") };
/// assert_eq!((brighten.name, brighten.changes), ("brighten", true));
/// let mut lamp = Lamp { lumens: 100.0 };
/// let call = Call { arguments: &Json::parse("{}")?, deadline: Deadline::after_seconds(1.0) };
/// assert_eq!((brighten.run)(&mut lamp, &call)?.to_string(), r#"{"lumens": 200.0}"#);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub trait Commands: Sized {
    /// Everything that tools can ask of the type, in the order of its functions.
    fn commands() -> Vec<Command<Self>>;
}

/// Something that tools can ask of a `T`.
pub struct Command<T> {
    /// The name that callers use.
    pub name: &'static str,
    /// What it does.
    pub docs: &'static str,
    /// Whether it may change something. A query doesn't.
    pub changes: bool,
    /// A struct with the arguments.
    pub arguments: Describe,
    /// The type of the answer.
    pub answer: Describe,
    /// Does it.
    pub run: fn(&mut T, &Call<'_>) -> Result<Value, CommandError>,
}

impl<T> fmt::Debug for Command<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Command").field("name", &self.name).field("changes", &self.changes).finish_non_exhaustive()
    }
}

/// What a caller sends along with the name of a command.
#[derive(Clone, Copy, Debug)]
pub struct Call<'a> {
    /// The arguments as an object.
    pub arguments: &'a Json<'a>,
    /// When the caller stops waiting.
    pub deadline: Deadline,
}

impl Call<'_> {
    /// Reads the arguments.
    ///
    /// # Errors
    ///
    /// Fails when they don't fit the type.
    pub fn arguments<T: Reflect>(&self) -> Result<T, CommandError> {
        self.arguments.read().map_err(CommandError::Arguments)
    }
}

/// The moment at which the caller stops waiting.
///
/// A command that takes many steps has a parameter of this type. It looks at it in between and answers with what it has
/// when the time is over. The parameter isn't an argument that callers give.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Deadline(Instant);

impl Deadline {
    /// The longest time that can be asked for, a day.
    const LONGEST: f32 = 86_400.0;

    /// A moment in the future.
    pub fn after_seconds(seconds: f32) -> Self {
        let seconds = if seconds.is_nan() { 0.0 } else { seconds.clamp(0.0, Self::LONGEST) };
        Self(Instant::now() + Duration::from_secs_f32(seconds))
    }

    /// How long it is until then.
    pub fn left(self) -> Duration {
        self.0.saturating_duration_since(Instant::now())
    }

    /// Whether the time is over.
    pub fn is_over(self) -> bool {
        self.left().is_zero()
    }
}

/// Why a command didn't do what was asked, for whoever asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandError {
    /// The arguments don't fit the description of the command.
    Arguments(JsonError),
    /// It can't be done. The text says why, and what would help.
    Refused(String),
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Arguments(error) => error.fmt(f),
            Self::Refused(problem) => f.write_str(problem),
        }
    }
}

impl std::error::Error for CommandError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Arguments(error) => Some(error),
            Self::Refused(_) => None,
        }
    }
}

impl From<String> for CommandError {
    fn from(problem: String) -> Self {
        Self::Refused(problem)
    }
}

impl From<&str> for CommandError {
    fn from(problem: &str) -> Self {
        Self::Refused(problem.to_owned())
    }
}

impl From<PartError> for CommandError {
    fn from(error: PartError) -> Self {
        Self::Refused(error.to_string())
    }
}
