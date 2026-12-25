use std::borrow::Cow;
use std::error::Error;
use std::fmt;

use ke_formats::ResRef;

use crate::Action;

/// Why a script can't go on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// An instruction that doesn't exist.
    UnknownInstruction,
    /// An instruction for types it doesn't work on.
    BadOperands,
    /// A value of the wrong type on the stack, or none at all.
    Stack,
    /// More than 127 calls inside each other, counted over all scripts that wait for this one.
    CallLimit,
    /// More than 131,071 instructions, counted together with the script that started this one.
    InstructionLimit,
    /// More than eight scripts inside each other.
    ScriptLimit,
    /// More memory than any script of the games comes close to. The original has no such limit.
    MemoryLimit,
    /// Division by zero.
    DivisionByZero,
    /// The smallest whole number divided by -1. The original crashes here.
    DivisionOverflow,
    /// The code ends, or a jump leads to a place without an instruction.
    EndOfCode,
    /// An action number that the game doesn't have.
    UnknownAction(u16),
    /// The arguments of a call don't fit the action.
    Arguments,
    /// The game answered with another type than the action has. A fault of the engine, not of the script.
    WrongAnswer,
    /// The action itself can't go on, for the reason given.
    Refused(Cow<'static, str>),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UnknownInstruction => "unknown instruction",
            Self::BadOperands => "the instruction doesn't work on these types",
            Self::Stack => "a value of another type was expected on the stack",
            Self::CallLimit => "too many calls inside each other",
            Self::InstructionLimit => "too many instructions",
            Self::ScriptLimit => "too many scripts inside each other",
            Self::MemoryLimit => "too much memory",
            Self::DivisionByZero => "division by zero",
            Self::DivisionOverflow => "the result of a division is too large",
            Self::EndOfCode => "the code ends here",
            Self::UnknownAction(number) => return write!(f, "no action has the number {number}"),
            Self::Arguments => "the arguments don't fit the action",
            Self::WrongAnswer => "the engine's answer doesn't fit the action",
            Self::Refused(reason) => reason,
        })
    }
}

impl Error for Fault {}

/// A script that ended early: which one, where and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptError {
    /// The script.
    pub script: ResRef,
    /// The instruction, in bytes from the start of the code.
    pub position: u32,
    /// The action that the instruction calls, if it calls one.
    pub action: Option<Action>,
    /// What went wrong.
    pub fault: Fault,
}

impl fmt::Display for ScriptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "script {}, byte {}: ", self.script, self.position)?;
        if let Some(action) = self.action {
            write!(f, "{action}: ")?;
        }
        self.fault.fmt(f)
    }
}

impl Error for ScriptError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        Some(&self.fault)
    }
}
