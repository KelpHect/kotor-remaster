use std::fmt;
use std::sync::Arc;

use ke_formats::{Reader, ResRef, Result};
use ke_frame::ObjectId;
use ke_reflect::{DecodeError, Decoder as Input, Edit, Encoder, Reflect, Type};

use crate::{Kind, Text};

/// A compiled script, ready to run. It never changes, so everything that runs or keeps it shares one.
///
/// Damage doesn't show here but when the script gets there, as in the original: the code is read up to the first
/// instruction that doesn't exist or is cut off, and running past that place is a fault.
pub struct Program {
    name: ResRef,
    code: Box<[u8]>,
    pub(crate) ops: Box<[Op]>,
    /// Where each instruction starts in `code`.
    positions: Box<[u32]>,
    pub(crate) strings: Box<[Text]>,
}

impl Program {
    /// Reads the file of a compiled script.
    ///
    /// # Errors
    ///
    /// Fails when the file doesn't start like one.
    pub fn read(name: ResRef, file: &[u8]) -> Result<Arc<Self>> {
        let mut reader = Reader::new("NCS", file);
        let start = reader.clone();
        if reader.bytes(9)? != b"NCS V1.0B" {
            return Err(start.error("not a compiled script of version 1.0"));
        }
        // The size of the file follows. The original never looks at it (K1 0x005d2260).
        reader.bytes(4)?;
        Ok(Self::new(name, reader.bytes(reader.remaining())?))
    }

    /// The script with this code, as saves keep it: the file without its first 13 bytes.
    pub fn new(name: ResRef, code: &[u8]) -> Arc<Self> {
        Arc::new(Self::decoded(name, code))
    }

    fn decoded(name: ResRef, code: &[u8]) -> Self {
        let mut decoder = Decoder { code, at: 0, strings: Vec::new() };
        let (mut ops, mut positions) = (Vec::new(), Vec::new());
        loop {
            let start = decoder.at;
            let Some(op) = decoder.op(start as u32) else { break };
            ops.push(op);
            positions.push(start as u32);
            if matches!(op, Op::Unknown) {
                break;
            }
        }
        // Jumps were read as places in the code. A place without an instruction becomes the end of the code.
        for op in &mut ops {
            if let Op::Jump(to) | Op::Call(to) | Op::JumpIfZero(to) | Op::JumpUnlessZero(to) = op {
                *to = positions.binary_search(to).unwrap_or(positions.len()) as u32;
            }
        }
        Self { name, code: code.into(), ops: ops.into(), positions: positions.into(), strings: decoder.strings.into() }
    }

    /// The name of the script.
    pub fn name(&self) -> ResRef {
        self.name
    }

    /// The code without the file's header.
    pub fn code(&self) -> &[u8] {
        &self.code
    }

    /// The numbers of the actions that the code can call, one for each place that calls one.
    pub fn actions(&self) -> impl Iterator<Item = u16> {
        self.ops.iter().filter_map(|op| if let Op::Action { number, .. } = op { Some(*number) } else { None })
    }

    /// Where an instruction starts, in bytes from the start of the code.
    pub(crate) fn position(&self, op: u32) -> u32 {
        self.positions.get(op as usize).copied().unwrap_or(self.code.len() as u32)
    }

    /// The instruction that starts there, or the end of the code.
    pub(crate) fn op_at(&self, position: u32) -> u32 {
        self.positions.binary_search(&position).unwrap_or(self.positions.len()) as u32
    }
}

/// How a script is stored: with its code, as in the saves of the original. A piece of it that waits then goes on in the same
/// place, even if a mod has changed the script since.
#[derive(Reflect)]
#[reflect(name = "Program")]
struct StoredProgram {
    /// The name of the script.
    name: ResRef,
    /// The file without its first 13 bytes.
    code: Vec<u8>,
}

impl Reflect for Program {
    fn describe() -> &'static Type {
        StoredProgram::describe()
    }

    fn encode(&self, out: &mut Encoder) {
        self.name.encode(out);
        out.count(self.code.len());
        out.bytes(&self.code);
    }

    fn decode(input: &mut Input<'_>) -> std::result::Result<Self, DecodeError> {
        let stored = StoredProgram::decode(input)?;
        Ok(Self::decoded(stored.name, &stored.code))
    }

    fn edit(&mut self, path: &[usize], edit: Edit, input: &mut Input<'_>) -> std::result::Result<(), DecodeError> {
        let mut stored = StoredProgram { name: self.name, code: self.code.to_vec() };
        stored.edit(path, edit, input)?;
        *self = Self::decoded(stored.name, &stored.code);
        Ok(())
    }
}

/// Two scripts are the same when their names and their code are.
impl PartialEq for Program {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name && self.code == other.code
    }
}

impl Eq for Program {}

impl fmt::Debug for Program {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Program({}, {} bytes)", self.name, self.code.len())
    }
}

/// From where the place of a cell is counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Origin {
    /// The top of the stack.
    Top,
    /// The start of the running function's part of the stack; the script's global variables lie below it.
    Base,
}

/// The instructions that take two whole numbers and give one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IntOp {
    Add,
    Subtract,
    Multiply,
    Divide,
    Remainder,
    Both,
    Either,
    BitAnd,
    BitOr,
    BitXor,
    ShiftLeft,
    ShiftRight,
    ShiftRightDown,
    Order(Order),
}

/// How two numbers are compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    AtLeast,
    More,
    Less,
    AtMost,
}

/// Arithmetic on everything but two whole numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
}

/// The types of the lower and the upper operand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Operands {
    FloatFloat,
    IntFloat,
    FloatInt,
    StringString,
    VectorVector,
    VectorFloat,
    FloatVector,
}

/// An instruction with its operands. Places and sizes are counted in cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Op {
    /// Copies the top cells to the cells that start `down` below the origin.
    CopyDown {
        origin: Origin,
        down: i32,
        count: u16,
    },
    /// Copies the cells that start `down` below the origin to the top.
    CopyTop {
        origin: Origin,
        down: i32,
        count: u16,
    },
    /// Pushes a variable that isn't set yet.
    Reserve(Kind),
    Int(i32),
    Float(f32),
    /// Pushes the string with this number in the program's list.
    String(u32),
    Object(ObjectId),
    Action {
        number: u16,
        passed: u8,
    },
    Ints(IntOp),
    Calculate(Operator, Operands),
    OrderFloats(Order),
    /// Compares the top cells with the ones below them.
    Equal {
        count: u16,
        wanted: bool,
    },
    NegateInt,
    NegateFloat,
    Complement,
    Not,
    /// Drops the cells above the one that is `down` below the top.
    Drop {
        down: i32,
    },
    /// Notes the place in the code and the bytes of the stack that the next action argument of the type `action` keeps.
    StoreState {
        resume: u32,
        base: i32,
        top: i32,
    },
    Jump(u32),
    Call(u32),
    JumpIfZero(u32),
    JumpUnlessZero(u32),
    Return,
    /// Of the top `size` cells, leaves only `keep` from `offset` on.
    Destruct {
        size: i16,
        offset: i16,
        keep: i16,
    },
    Increase {
        origin: Origin,
        down: i32,
        by: i32,
    },
    SaveBase,
    RestoreBase,
    /// An instruction that the original skips.
    Skip,
    /// A form that the original refuses when it gets there.
    BadOperands,
    /// Not an instruction. What follows can't be read, because its length is unknown.
    Unknown,
}

struct Decoder<'a> {
    code: &'a [u8],
    at: usize,
    strings: Vec<Text>,
}

impl Decoder<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let bytes = self.code.get(self.at..)?.first_chunk()?;
        self.at += N;
        Some(*bytes)
    }

    fn int(&mut self) -> Option<i32> {
        self.take().map(i32::from_be_bytes)
    }

    /// A number of cells, given in bytes with a sign (K1 0x005d2cc2).
    fn cells(&mut self) -> Option<i16> {
        self.take().map(|bytes| i16::from_be_bytes(bytes) >> 2)
    }

    /// How many cells a place lies below its origin. It is given in bytes, below zero (K1 0x005d2cae).
    fn down(&mut self) -> Option<i32> {
        self.int().map(|offset| offset.wrapping_neg() >> 2)
    }

    fn copy(&mut self) -> Option<(i32, u16)> {
        Some((self.down()?, self.cells()?.max(0) as u16))
    }

    /// The place a jump leads to, given in bytes from the jump itself.
    fn target(&mut self, start: u32) -> Option<u32> {
        self.int().map(|offset| start.wrapping_add_signed(offset))
    }

    /// The next instruction, or `None` when the code ends before it does.
    fn op(&mut self, start: u32) -> Option<Op> {
        use {Operands::*, Operator::*, Order::*, Origin::*};

        let [code, form] = self.take()?;
        let ints = |op| if form == 0x20 { Op::Ints(op) } else { Op::BadOperands };
        let on_ints = |op| if form == 3 { op } else { Op::BadOperands };
        Some(match code {
            0x01 | 0x26 => {
                let (down, count) = self.copy()?;
                Op::CopyDown { origin: if code == 0x01 { Top } else { Base }, down, count }
            }
            0x03 | 0x27 => {
                let (down, count) = self.copy()?;
                Op::CopyTop { origin: if code == 0x03 { Top } else { Base }, down, count }
            }
            0x02 => match form {
                3 => Op::Reserve(Kind::Int),
                4 => Op::Reserve(Kind::Float),
                5 => Op::Reserve(Kind::String),
                6 => Op::Reserve(Kind::Object),
                0x10 => Op::Reserve(Kind::Effect),
                0x11 => Op::Reserve(Kind::Event),
                0x12 => Op::Reserve(Kind::Location),
                0x13 => Op::Reserve(Kind::Talent),
                // The original also reserves the engine types 4 to 9, which don't exist in either game.
                _ => Op::BadOperands,
            },
            0x04 => match form {
                3 => Op::Int(self.int()?),
                4 => Op::Float(self.take().map(f32::from_be_bytes)?),
                5 => {
                    let length = self.take().map(u16::from_be_bytes)?;
                    let bytes = self.code.get(self.at..self.at + usize::from(length))?;
                    self.at += bytes.len();
                    self.strings.push(Text::new(bytes));
                    Op::String(self.strings.len() as u32 - 1)
                }
                // 0 is the object that runs the script; every other number is no object (K1 0x005d2bd0).
                6 => Op::Object(if self.int()? == 0 { ObjectId::SELF } else { ObjectId::INVALID }),
                _ => Op::BadOperands,
            },
            0x05 => Op::Action { number: self.take().map(u16::from_be_bytes)?, passed: self.take::<1>()?[0] },
            0x06 => ints(IntOp::Both),
            0x07 => ints(IntOp::Either),
            0x08 => ints(IntOp::BitOr),
            0x09 => ints(IntOp::BitXor),
            0x0A => ints(IntOp::BitAnd),
            0x0B | 0x0C => {
                let wanted = code == 0x0B;
                match form {
                    0x24 => Op::Equal { count: self.cells()?.max(0) as u16, wanted },
                    0x20..=0x23 | 0x30..=0x39 => Op::Equal { count: 1, wanted },
                    _ => Op::BadOperands,
                }
            }
            0x0D..=0x10 => {
                let order = [AtLeast, More, Less, AtMost][usize::from(code - 0x0D)];
                if form == 0x21 { Op::OrderFloats(order) } else { ints(IntOp::Order(order)) }
            }
            0x11 => ints(IntOp::ShiftLeft),
            0x12 => ints(IntOp::ShiftRight),
            0x13 => ints(IntOp::ShiftRightDown),
            0x14..=0x17 => {
                let place = usize::from(code - 0x14);
                let operator = [Add, Subtract, Multiply, Divide][place];
                match form {
                    0x20 => Op::Ints([IntOp::Add, IntOp::Subtract, IntOp::Multiply, IntOp::Divide][place]),
                    0x21 => Op::Calculate(operator, FloatFloat),
                    0x23 => Op::Calculate(operator, StringString),
                    0x25 => Op::Calculate(operator, IntFloat),
                    0x26 => Op::Calculate(operator, FloatInt),
                    0x3A => Op::Calculate(operator, VectorVector),
                    0x3B => Op::Calculate(operator, VectorFloat),
                    0x3C => Op::Calculate(operator, FloatVector),
                    _ => Op::BadOperands,
                }
            }
            0x18 => ints(IntOp::Remainder),
            0x19 if form == 4 => Op::NegateFloat,
            0x19 => on_ints(Op::NegateInt),
            0x1A => on_ints(Op::Complement),
            0x1B => Op::Drop { down: self.down()? },
            0x1C => Op::StoreState { resume: start + u32::from(form), base: 0, top: 0 },
            0x1D => Op::Jump(self.target(start)?),
            0x1E => Op::Call(self.target(start)?),
            0x1F => Op::JumpIfZero(self.target(start)?),
            0x20 => Op::Return,
            0x21 => Op::Destruct { size: self.cells()?, offset: self.cells()?, keep: self.cells()? },
            0x22 => on_ints(Op::Not),
            0x23 | 0x24 | 0x28 | 0x29 => {
                let origin = if code < 0x28 { Top } else { Base };
                let by = if code == 0x24 || code == 0x29 { 1 } else { -1 };
                let down = self.down()?;
                if form == 3 { Op::Increase { origin, down, by } } else { Op::Skip }
            }
            0x25 => Op::JumpUnlessZero(self.target(start)?),
            0x2A => Op::SaveBase,
            0x2B => Op::RestoreBase,
            0x2C => Op::StoreState { resume: start + u32::from(form), base: self.int()?, top: self.int()? },
            _ => Op::Unknown,
        })
    }
}
