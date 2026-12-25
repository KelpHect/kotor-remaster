use std::mem;
use std::sync::Arc;

use ke_formats::{Game, ResRef};
use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;

use crate::program::{IntOp, Op, Operands, Operator, Order, Origin};
use crate::{Action, Answer, Args, Argument, Fault, Kind, Program, ScriptError, Signature, Text, Value, signatures};

/// How many instructions a script may run, together with those it starts (K1 0x005d2bd0, 0x005d45d0).
const INSTRUCTION_LIMIT: u32 = 0x1_FFFF;
/// How many scripts may run inside each other (K1 0x005d2260).
const SCRIPT_LIMIT: usize = 8;
/// The size of the return stack that these scripts share. One entry is always free (K1 0x005d17f0).
const CALL_LIMIT: usize = 128;
/// On the return stack: the script ends here (K1 0x005d4270).
const END: u32 = u32::MAX;
/// How many cells of each part of the stack a piece of a script keeps (K1 0x005d28f0).
const KEPT_LIMIT: i32 = 0x1_0000;
/// How many cells the stack may have when a block is copied. The original has no limit and runs out of memory.
const STACK_LIMIT: usize = 0x1_0000;
/// How many bytes of new strings and kept cells a script may make, together with those it starts. Also a limit that only
/// a damaged script reaches: the games' own make 67 MB at most, in an endless wait for an answer.
const MEMORY_LIMIT: usize = 256 << 20;

/// The game, as scripts see it.
pub trait Host {
    /// Does what a script asks for and gives back the result.
    ///
    /// The arguments have the types that the action declares, and the answer must have the type of its result. To run
    /// another script at once, call [`Machine::run`].
    ///
    /// # Errors
    ///
    /// A fault ends the script that called the action, but not the script that started this one.
    fn action(&mut self, machine: &mut Machine, action: Action, args: &Args) -> Result<Answer, Fault>;
}

/// A piece of a script to run later: where it goes on and the part of the stack it needs.
///
/// `DelayCommand`, `AssignCommand` and `ActionDoCommand` take one. Saves of the original keep the same data
/// (K1 0x005d47a0).
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Continuation {
    /// The script.
    pub program: Arc<Program>,
    /// The first instruction, in bytes from the start of the code.
    pub position: u32,
    /// The script's global variables, then the local ones.
    pub stack: Vec<Value>,
    /// How many of these cells are global.
    pub base: u32,
}

/// How a script ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// How many instructions ran, with those of the scripts it started.
    pub steps: u32,
    /// The number that the script returned, if it returned one, or why it ended early.
    pub result: Result<Option<i32>, ScriptError>,
}

impl Outcome {
    /// The number that the script returned. `None` also when it ended early.
    pub fn returned(&self) -> Option<i32> {
        self.result.as_ref().ok().copied().flatten()
    }
}

/// Runs the scripts of one game.
///
/// Scripts that start each other share one stack, one count of instructions and one limit of calls, as in the original.
#[derive(Debug)]
pub struct Machine {
    game: Game,
    stack: Vec<Value>,
    base: usize,
    returns: Vec<u32>,
    scripts: Vec<Running>,
    steps: u32,
    memory: usize,
    saved: Option<SavedState>,
    /// Empty between calls. Kept for its memory.
    args: Args,
}

/// A script that has started and not ended.
#[derive(Debug)]
struct Running {
    program: Arc<Program>,
    object: ObjectId,
    /// The instruction that calls an action.
    op: u32,
}

/// What the last `STORESTATE` noted. The stack is copied later, by the action that takes the piece of script.
#[derive(Clone, Copy, Debug)]
struct SavedState {
    resume: u32,
    base: i32,
    top: i32,
}

impl Machine {
    /// A machine for scripts of this game.
    pub fn new(game: Game) -> Self {
        Self {
            game,
            stack: Vec::with_capacity(256),
            base: 0,
            returns: Vec::with_capacity(CALL_LIMIT),
            scripts: Vec::with_capacity(SCRIPT_LIMIT),
            steps: 0,
            memory: 0,
            saved: None,
            args: Args::default(),
        }
    }

    /// Runs a script for an object, or for none with [`ObjectId::INVALID`].
    ///
    /// During an action the new script runs inside the one that called it. Its fault doesn't end the outer script.
    pub fn run(&mut self, host: &mut dyn Host, program: &Arc<Program>, object: ObjectId) -> Outcome {
        let bottom = self.stack.len();
        self.enter(host, program, object, 0, bottom)
    }

    /// Runs a piece of a script for an object.
    pub fn resume(&mut self, host: &mut dyn Host, piece: Continuation, object: ObjectId) -> Outcome {
        let bottom = self.stack.len();
        let outer = mem::replace(&mut self.base, bottom + piece.base as usize);
        self.stack.extend(piece.stack);
        let start = piece.program.op_at(piece.position);
        let mut outcome = self.enter(host, &piece.program, object, start, bottom);
        self.base = outer;
        // Only a whole script returns something (K1 0x005d4ad0).
        outcome.result = outcome.result.map(|_| None);
        outcome
    }

    /// The object that the running script belongs to, `OBJECT_SELF` in its source.
    pub fn object(&self) -> ObjectId {
        self.scripts.last().map_or(ObjectId::INVALID, |script| script.object)
    }

    /// The name of the running script.
    pub fn script(&self) -> Option<ResRef> {
        self.scripts.last().map(|script| script.program.name())
    }

    /// Where the running script calls an action, in bytes from the start of its code.
    pub fn position(&self) -> Option<u32> {
        self.scripts.last().map(|script| script.program.position(script.op))
    }

    /// Runs from the instruction `start` to the end. The cells from `bottom` on belong to the script.
    fn enter(
        &mut self,
        host: &mut dyn Host,
        program: &Arc<Program>,
        object: ObjectId,
        start: u32,
        bottom: usize,
    ) -> Outcome {
        if self.scripts.is_empty() {
            self.steps = 0;
            self.memory = 0;
            self.saved = None;
        }
        let (steps, base, returns) = (self.steps, self.base, self.returns.len());
        let ended = if self.scripts.len() < SCRIPT_LIMIT {
            self.returns.push(END);
            self.scripts.push(Running { program: Arc::clone(program), object, op: start });
            let ended = self.execute(host, program, start);
            self.scripts.pop();
            ended
        } else {
            Err((start, Fault::ScriptLimit))
        };
        let result = match ended {
            // One whole number and nothing else is what the script returns (K1 0x005d45d0).
            Ok(()) => Ok(match self.stack.get(bottom..) {
                Some(&[Value::Int(value)]) => Some(value),
                _ => None,
            }),
            Err((op, fault)) => Err(self.error(program, op, fault)),
        };
        self.stack.truncate(bottom);
        self.returns.truncate(returns);
        // The original leaves the base of a failed script to the script that started it, which then finds its global
        // variables in the wrong place.
        self.base = base;
        Outcome { steps: self.steps - steps, result }
    }

    fn error(&self, program: &Program, op: u32, fault: Fault) -> ScriptError {
        let action = match program.ops.get(op as usize) {
            Some(Op::Action { number, .. }) => {
                signatures(self.game).get(usize::from(*number)).map(|known| known.action)
            }
            _ => None,
        };
        ScriptError { script: program.name(), position: program.position(op), action, fault }
    }

    /// Runs until the script ends. A fault comes with the instruction it happened at.
    fn execute(&mut self, host: &mut dyn Host, program: &Program, start: u32) -> Result<(), (u32, Fault)> {
        let mut next = start;
        loop {
            let at = next;
            let Some(op) = program.ops.get(at as usize) else {
                return if at == END { Ok(()) } else { Err((at, Fault::EndOfCode)) };
            };
            if self.steps == INSTRUCTION_LIMIT {
                return Err((at, Fault::InstructionLimit));
            }
            self.steps += 1;
            #[cfg(test)]
            corpus::observe(program.position(at), self.stack.len());
            next = self.step(host, program, at, *op).map_err(|fault| (at, fault))?;
        }
    }

    /// Runs one instruction and gives the next.
    #[inline(always)]
    fn step(&mut self, host: &mut dyn Host, program: &Program, at: u32, op: Op) -> Result<u32, Fault> {
        match op {
            Op::CopyTop { origin, down, count } => {
                let first = self.cell(origin, down)?;
                if self.stack.len() > STACK_LIMIT {
                    return Err(Fault::MemoryLimit);
                }
                for index in first..first + usize::from(count) {
                    let value = self.stack.get(index).ok_or(Fault::Stack)?.clone();
                    self.stack.push(value);
                }
            }
            Op::CopyDown { origin, down, count } => {
                let first = self.cell(origin, down)?;
                let count = usize::from(count);
                let from = self.stack.len().checked_sub(count).ok_or(Fault::Stack)?;
                for offset in 0..count {
                    let value = self.stack[from + offset].clone();
                    *self.stack.get_mut(first + offset).ok_or(Fault::Stack)? = value;
                }
            }
            Op::Reserve(kind) => self.stack.push(Value::unset(kind).ok_or(Fault::BadOperands)?),
            Op::Int(value) => self.stack.push(Value::Int(value)),
            Op::Float(value) => self.stack.push(Value::Float(value)),
            Op::String(number) => self.stack.push(Value::String(program.strings[number as usize].clone())),
            Op::Object(ObjectId::SELF) => self.stack.push(Value::Object(self.object())),
            Op::Object(object) => self.stack.push(Value::Object(object)),
            Op::Action { number, passed } => self.call(host, at, number, passed)?,
            Op::Ints(op) => {
                let b = self.pop_int()?;
                let a = self.pop_int()?;
                self.stack.push(Value::Int(op.apply(a, b)?));
            }
            Op::Calculate(operator, operands) => self.calculate(operator, operands)?,
            Op::OrderFloats(order) => {
                let b = self.pop_float()?;
                let a = self.pop_float()?;
                self.stack.push(order.holds(a, b).into());
            }
            Op::Equal { count, wanted } => {
                let count = usize::from(count);
                let left = self.stack.len().checked_sub(2 * count).ok_or(Fault::Stack)?;
                let (left_cells, right_cells) = self.stack[left..].split_at(count);
                let equal = left_cells.iter().zip(right_cells).all(|(left, right)| same(left, right));
                self.stack.truncate(left);
                self.stack.push((equal == wanted).into());
            }
            Op::NegateInt => {
                let value = self.pop_int()?;
                self.stack.push(Value::Int(value.wrapping_neg()));
            }
            Op::NegateFloat => {
                let value = self.pop_float()?;
                self.stack.push(Value::Float(-value));
            }
            Op::Complement => {
                let value = self.pop_int()?;
                self.stack.push(Value::Int(!value));
            }
            Op::Not => {
                let value = self.pop_int()?;
                self.stack.push((value == 0).into());
            }
            Op::Drop { down } => {
                // A place above the top changes nothing (K1 0x005d21f0).
                let length = self.cell(Origin::Top, down)?;
                self.stack.truncate(length);
            }
            Op::StoreState { resume, base, top } => self.saved = Some(SavedState { resume, base, top }),
            Op::Jump(to) => return Ok(to),
            Op::Call(to) => {
                if self.returns.len() + 1 >= CALL_LIMIT {
                    return Err(Fault::CallLimit);
                }
                self.returns.push(at + 1);
                return Ok(to);
            }
            Op::JumpIfZero(to) => {
                if self.pop_int()? == 0 {
                    return Ok(to);
                }
            }
            Op::JumpUnlessZero(to) => {
                if self.pop_int()? != 0 {
                    return Ok(to);
                }
            }
            Op::Return => return self.returns.pop().ok_or(Fault::Stack),
            Op::Destruct { size, offset, keep } => self.destruct(size.into(), offset.into(), keep.into())?,
            Op::Increase { origin, down, by } => {
                // Cells of another type stay as they are (K1 0x005d16c0).
                let place = self.cell(origin, down)?;
                if let Some(Value::Int(value)) = self.stack.get_mut(place) {
                    *value = value.wrapping_add(by);
                }
            }
            Op::SaveBase => {
                let base = self.stack.len();
                self.stack.push(Value::Int(self.base as i32));
                self.base = base;
            }
            Op::RestoreBase => self.base = self.pop_int()?.try_into().map_err(|_| Fault::Stack)?,
            Op::Skip => {}
            Op::BadOperands => return Err(Fault::BadOperands),
            Op::Unknown => return Err(Fault::UnknownInstruction),
        }
        Ok(at + 1)
    }

    /// The place of the cell that is `down` below the origin.
    fn cell(&self, origin: Origin, down: i32) -> Result<usize, Fault> {
        let from = match origin {
            Origin::Top => self.stack.len(),
            Origin::Base => self.base,
        };
        usize::try_from(from as i64 - i64::from(down)).map_err(|_| Fault::Stack)
    }

    fn pop_int(&mut self) -> Result<i32, Fault> {
        match self.stack.pop() {
            Some(Value::Int(value)) => Ok(value),
            _ => Err(Fault::Stack),
        }
    }

    fn pop_float(&mut self) -> Result<f32, Fault> {
        match self.stack.pop() {
            Some(Value::Float(value)) => Ok(value),
            _ => Err(Fault::Stack),
        }
    }

    fn pop_string(&mut self) -> Result<Text, Fault> {
        match self.stack.pop() {
            Some(Value::String(value)) => Ok(value),
            _ => Err(Fault::Stack),
        }
    }

    fn pop_vector(&mut self) -> Result<Vec3, Fault> {
        let z = self.pop_float()?;
        let y = self.pop_float()?;
        let x = self.pop_float()?;
        Ok(Vec3::new(x, y, z))
    }

    fn push_vector(&mut self, vector: Vec3) {
        self.stack.extend(vector.to_array().map(Value::Float));
    }

    /// Arithmetic on decimal numbers, strings and vectors. Where an operator has no result for its operands, they only
    /// leave the stack.
    fn calculate(&mut self, operator: Operator, operands: Operands) -> Result<(), Fault> {
        match operands {
            Operands::FloatFloat | Operands::IntFloat | Operands::FloatInt => {
                let b = if operands == Operands::FloatInt { self.pop_int()? as f32 } else { self.pop_float()? };
                let a = if operands == Operands::IntFloat { self.pop_int()? as f32 } else { self.pop_float()? };
                self.stack.push(Value::Float(match operator {
                    Operator::Add => a + b,
                    Operator::Subtract => a - b,
                    Operator::Multiply => a * b,
                    Operator::Divide if b == 0.0 => return Err(Fault::DivisionByZero),
                    Operator::Divide => a / b,
                }));
            }
            Operands::StringString => {
                let end = self.pop_string()?;
                let start = self.pop_string()?;
                if operator == Operator::Add {
                    self.spend(start.len() + end.len())?;
                    self.stack.push(Value::String(start.join(&end)));
                }
            }
            Operands::VectorVector => {
                let b = self.pop_vector()?;
                let a = self.pop_vector()?;
                match operator {
                    Operator::Add => self.push_vector(a + b),
                    Operator::Subtract => self.push_vector(a - b),
                    Operator::Multiply | Operator::Divide => {}
                }
            }
            Operands::VectorFloat | Operands::FloatVector => {
                let (vector, scale) = if operands == Operands::VectorFloat {
                    let scale = self.pop_float()?;
                    (self.pop_vector()?, scale)
                } else {
                    (self.pop_vector()?, self.pop_float()?)
                };
                match operator {
                    Operator::Multiply => self.push_vector(vector * scale),
                    Operator::Divide if scale == 0.0 => return Err(Fault::DivisionByZero),
                    Operator::Divide => self.push_vector(self.divide(vector, scale)),
                    Operator::Add | Operator::Subtract => {}
                }
            }
        }
        Ok(())
    }

    /// Multiplies by the inverse. K1 rounds it for `x` and `y` but not for `z` (0x00437a90), K2 for all (0x0044b210).
    fn divide(&self, vector: Vec3, by: f32) -> Vec3 {
        let exact = 1.0 / f64::from(by);
        let rounded = exact as f32;
        let z = match self.game {
            Game::K1 => (exact * f64::from(vector.z)) as f32,
            Game::K2 => rounded * vector.z,
        };
        Vec3::new(rounded * vector.x, rounded * vector.y, z)
    }

    fn destruct(&mut self, size: isize, offset: isize, keep: isize) -> Result<(), Fault> {
        let place = |index: isize| usize::try_from(index).map_err(|_| Fault::Stack);
        // Cells above the kept ones go first (K1 0x005d2bd0).
        let end = self.stack.len() as isize - (size - offset - keep).max(0);
        self.stack.truncate(place(end)?);
        let first = place(end - keep - offset)?;
        let kept = place(end - keep)?;
        if first > kept || kept > self.stack.len() {
            return Err(Fault::Stack);
        }
        self.stack.drain(first..kept);
        Ok(())
    }

    fn call(&mut self, host: &mut dyn Host, at: u32, number: u16, passed: u8) -> Result<(), Fault> {
        let signature = signatures(self.game).get(usize::from(number)).ok_or(Fault::UnknownAction(number))?;
        if let Some(script) = self.scripts.last_mut() {
            script.op = at;
        }
        let mut args = mem::take(&mut self.args);
        let answer =
            self.collect(signature, passed, &mut args).and_then(|()| host.action(self, signature.action, &args));
        args.list.clear();
        self.args = args;
        let answer = answer?;
        if let Answer::Value(Value::String(text)) = &answer {
            self.spend(text.len())?;
        }
        match (answer, signature.result) {
            (Answer::Nothing | Answer::Unset, None) => {}
            (Answer::Unset, Some(kind)) => match Value::unset(kind) {
                Some(value) => self.stack.push(value),
                None => self.push_vector(Vec3::ZERO),
            },
            (Answer::Value(value), Some(kind)) if value.kind() == kind => self.stack.push(value),
            (Answer::Vector(vector), Some(Kind::Vector)) => self.push_vector(vector),
            _ => return Err(Fault::WrongAnswer),
        }
        Ok(())
    }

    /// Takes the arguments of a call from the stack.
    fn collect(&mut self, signature: &Signature, passed: u8, args: &mut Args) -> Result<(), Fault> {
        for (index, parameter) in signature.parameters.iter().enumerate() {
            let argument = match (parameter.default, parameter.kind) {
                (Some(value), _) if index >= usize::from(passed) => value.argument(self.object()),
                (_, Kind::Vector) => Argument::Vector(self.pop_vector().map_err(|_| Fault::Arguments)?),
                (_, Kind::Command) => Argument::Command(self.piece()?),
                (_, kind) => {
                    let value = self.stack.pop().filter(|value| value.kind() == kind);
                    Argument::Value(value.ok_or(Fault::Arguments)?)
                }
            };
            args.list.push(argument);
        }
        Ok(())
    }

    /// The piece of the running script that the last `STORESTATE` noted, with the stack as it is now
    /// (K1 0x005d4380, 0x005d28f0).
    fn piece(&mut self) -> Result<Continuation, Fault> {
        let saved = self.saved.ok_or(Fault::Arguments)?;
        let program = Arc::clone(&self.scripts.last().ok_or(Fault::Arguments)?.program);
        let length = self.stack.len();
        let base = self.base.min(length);
        let cells = |bytes: i32| (bytes >> 2).clamp(0, KEPT_LIMIT) as usize;
        let (globals, locals) = match (saved.base >> 2, saved.top >> 2) {
            // Two sizes of 0 stand for everything.
            (0, 0) => (base.min(KEPT_LIMIT as usize), (length - base).min(KEPT_LIMIT as usize)),
            _ => (cells(saved.base).min(base), cells(saved.top).min(length)),
        };
        self.spend((globals + locals) * size_of::<Value>())?;
        let mut stack = Vec::with_capacity(globals + locals);
        stack.extend_from_slice(&self.stack[base - globals..base]);
        stack.extend_from_slice(&self.stack[length - locals..]);
        Ok(Continuation { program, position: saved.resume, stack, base: globals as u32 })
    }

    /// Counts memory that a script has the machine make.
    fn spend(&mut self, bytes: usize) -> Result<(), Fault> {
        self.memory += bytes;
        if self.memory > MEMORY_LIMIT { Err(Fault::MemoryLimit) } else { Ok(()) }
    }
}

impl IntOp {
    #[inline(always)]
    fn apply(self, a: i32, b: i32) -> Result<i32, Fault> {
        Ok(match self {
            Self::Add => a.wrapping_add(b),
            Self::Subtract => a.wrapping_sub(b),
            Self::Multiply => a.wrapping_mul(b),
            Self::Divide | Self::Remainder if b == 0 => return Err(Fault::DivisionByZero),
            Self::Divide => a.checked_div(b).ok_or(Fault::DivisionOverflow)?,
            Self::Remainder => a.checked_rem(b).ok_or(Fault::DivisionOverflow)?,
            Self::Both => (a != 0 && b != 0).into(),
            Self::Either => (a != 0 || b != 0).into(),
            Self::BitAnd => a & b,
            Self::BitOr => a | b,
            Self::BitXor => a ^ b,
            Self::ShiftLeft => a.wrapping_shl(b as u32),
            // Shifts the amount without its sign, so it rounds towards zero (K1 0x005d2bd0).
            Self::ShiftRight if a < 0 => (a.wrapping_neg() >> (b & 31)).wrapping_neg(),
            Self::ShiftRight => a >> (b & 31),
            // Its name in the source of scripts, `>>>`, promises a shift without sign, but it keeps it (K1 0x005d36da).
            Self::ShiftRightDown => a >> (b & 31),
            Self::Order(order) => order.holds(a, b).into(),
        })
    }
}

impl Order {
    #[inline(always)]
    fn holds<T: PartialOrd>(self, a: T, b: T) -> bool {
        match self {
            Self::AtLeast => a >= b,
            Self::More => a > b,
            Self::Less => a < b,
            Self::AtMost => a <= b,
        }
    }
}

/// Whether two cells are equal to a script. The right one's type decides how they are compared (K1 0x005d2bd0).
fn same(left: &Value, right: &Value) -> bool {
    /// The 32 bits of a cell that holds a number.
    fn bits(value: &Value) -> Option<u32> {
        match value {
            Value::Int(value) => Some(*value as u32),
            Value::Float(value) => Some(value.to_bits()),
            Value::Object(object) => Some(object.raw()),
            _ => None,
        }
    }
    match (left, right) {
        // Upper and lower case letters are equal, but only in ASCII (K1 0x005e6450).
        (Value::String(a), Value::String(b)) => a.as_bytes().eq_ignore_ascii_case(b.as_bytes()),
        // An effect equals its copies and nothing else (K1 0x0052c510).
        (Value::Effect(a), Value::Effect(b)) => a.id == b.id,
        // What happened isn't compared, only its parameters (K1 0x004d7270).
        (Value::Event(a), Value::Event(b)) => {
            a.ints == b.ints && a.floats == b.floats && a.objects == b.objects && a.strings == b.strings
        }
        (Value::Location(a), Value::Location(b)) => a == b,
        (Value::Talent(a), Value::Talent(b)) => a == b,
        _ => bits(right).is_some() && bits(left) == bits(right),
    }
}

#[cfg(test)]
mod corpus;
#[cfg(test)]
mod tests;
