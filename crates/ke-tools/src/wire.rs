use std::fmt;

use ke_reflect::json::{self, AnyJson, JsonError};
use ke_reflect::{CommandError, Reflect};

/// A call as it travels to the engine: one line of JSON.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Request {
    /// The name of the command.
    pub command: String,
    /// An object with its arguments.
    #[reflect(default)]
    pub arguments: AnyJson,
    /// How long the caller waits for the answer.
    #[reflect(unit = "s", range = 0.0..=86_400.0, default = 30.0)]
    pub time_limit: f32,
}

/// What comes back for a [`Request`]: one line of JSON.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub enum Response {
    /// The command did what was asked.
    Answer(AnyJson),
    /// It didn't.
    Failure(Failure),
}

/// Why a call has no answer.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub struct Failure {
    /// What kind of failure it is.
    pub kind: FailureKind,
    /// What went wrong, and what would help.
    pub message: String,
}

/// The kinds of failures. Each has an exit code of the program `ke`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum FailureKind {
    /// The command can't do it. The engine is as it was.
    Refused,
    /// There is no command with this name.
    UnknownCommand,
    /// The arguments don't fit the command.
    WrongArguments,
    /// No engine could be started or reached.
    NoEngine,
    /// The engine didn't answer in time.
    TimeLimit,
    /// The engine ended before it answered.
    Crashed,
}

impl FailureKind {
    /// What the program `ke` returns. 0 is success, and 2 is a mistake in the call itself.
    pub fn exit_code(self) -> u8 {
        match self {
            Self::Refused => 1,
            Self::UnknownCommand | Self::WrongArguments => 2,
            Self::NoEngine => 3,
            Self::TimeLimit => 4,
            Self::Crashed => 5,
        }
    }
}

impl Failure {
    /// Puts a failure together.
    pub fn new(kind: FailureKind, message: impl Into<String>) -> Self {
        Self { kind, message: message.into() }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

impl From<CommandError> for Failure {
    fn from(error: CommandError) -> Self {
        let kind = match error {
            CommandError::Arguments(_) => FailureKind::WrongArguments,
            CommandError::Refused(_) => FailureKind::Refused,
        };
        Self::new(kind, error.to_string())
    }
}

impl Request {
    /// The line without its end.
    pub(crate) fn to_line(&self) -> String {
        json::to_line(self)
    }

    pub(crate) fn from_line(line: &str) -> Result<Self, JsonError> {
        json::from_text(line)
    }
}

impl Response {
    /// The line without its end.
    pub(crate) fn to_line(&self) -> String {
        json::to_line(self)
    }

    pub(crate) fn from_line(line: &str) -> Result<Self, JsonError> {
        json::from_text(line)
    }
}
