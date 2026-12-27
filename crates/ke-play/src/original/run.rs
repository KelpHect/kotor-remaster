use std::collections::BTreeMap;
use std::fmt;

use ke_formats::Game;
use ke_frame::ObjectId;
use ke_script::{Action, Answer, Argument, Program, Value, signatures};

/// One run of a script, in the original or in ours.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Run {
    pub kind: RunKind,
    /// The object that runs it. The recordings don't tell it for pieces.
    pub object: Option<ObjectId>,
    /// What it called, in the order in which the actions were over.
    pub calls: Vec<Call>,
    /// Whether the recording ends before the run does.
    pub is_cut: bool,
    /// Milliseconds since the module opened.
    pub time: u32,
}

/// How a run begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RunKind {
    /// At the start of the script, by its name.
    Script,
    /// In the middle, with a piece that was put off.
    Piece,
}

/// One call of an action.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Call {
    pub action: u16,
    /// Where the script calls it, in bytes from the start of its code.
    pub position: u32,
    pub arguments: Vec<Cell>,
    pub answer: Vec<Cell>,
}

/// One cell of the stack.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Cell {
    Int(i32),
    Float(f32),
    Text(String),
    Object(ObjectId),
    /// An effect, an event, a place, a talent, or a string that isn't recorded.
    Hidden,
}

impl Run {
    pub fn new(kind: RunKind, object: Option<ObjectId>, time: u32) -> Self {
        Self { kind, object, calls: Vec::new(), is_cut: false, time }
    }

    /// Whether the code of a script has these actions in these places.
    pub fn fits(&self, program: &Program) -> bool {
        const ACTION: [u8; 2] = [0x05, 0x00];
        self.calls.iter().all(|call| {
            let place = call.position as usize;
            program.code().get(place..place + 4) == Some(&[ACTION, call.action.to_be_bytes()].concat()[..])
        })
    }

    /// How many actions two runs have in common from the start, and whether both end there. A run that is cut ends like any.
    pub fn likeness(&self, ours: &Self) -> (usize, bool) {
        let same = self.calls.iter().zip(&ours.calls).take_while(|(a, b)| a.position == b.position).count();
        (same, same == self.calls.len() && (self.is_cut || same == ours.calls.len()))
    }
}

impl Call {
    /// A call in our engine.
    pub fn of_ours(game: Game, action: Action, position: u32, arguments: &[Argument], answer: Option<&Answer>) -> Self {
        let number = signatures(game).iter().position(|other| other.action == action);
        let number = number.expect("the game declares every action it can call") as u16;
        let mut cells = Vec::new();
        for argument in arguments {
            match argument {
                Argument::Value(value) => cells.push(Cell::of(value)),
                Argument::Vector(vector) => cells.extend([vector.z, vector.y, vector.x].map(Cell::Float)),
                Argument::Command(_) => {}
            }
        }
        let answer = match answer {
            Some(Answer::Value(value)) => vec![Cell::of(value)],
            Some(Answer::Vector(vector)) => [vector.z, vector.y, vector.x].map(Cell::Float).to_vec(),
            Some(Answer::Unset) => signatures(game)[usize::from(number)]
                .result
                .map_or_else(Vec::new, |kind| vec![Value::unset(kind).map_or(Cell::Hidden, |value| Cell::of(&value))]),
            Some(Answer::Nothing) | None => Vec::new(),
        };
        Self { action: number, position, arguments: cells, answer }
    }

    /// Whether the answer is a random number.
    pub fn is_chance(&self, game: Game) -> bool {
        use Action::{Random, d2, d3, d4, d6, d8, d10, d12, d20, d100};
        let action = signatures(game).get(usize::from(self.action)).map(|signature| signature.action);
        matches!(action, Some(Random | d2 | d3 | d4 | d6 | d8 | d10 | d12 | d20 | d100))
    }

    /// The name of the action.
    pub fn name(&self, game: Game) -> String {
        signatures(game)
            .get(usize::from(self.action))
            .map_or_else(|| format!("action {}", self.action), |signature| signature.action.to_string())
    }

    /// The call as one reads it in the source of a script, with its answer. `tags` names objects.
    pub fn describe(&self, game: Game, tags: &BTreeMap<ObjectId, String>) -> String {
        let list = |cells: &[Cell]| cells.iter().map(|cell| cell.describe(tags)).collect::<Vec<_>>().join(", ");
        let call = format!("{}({})", self.name(game), list(&self.arguments));
        if self.answer.is_empty() { call } else { format!("{call} = {}", list(&self.answer)) }
    }
}

impl Cell {
    fn of(value: &Value) -> Self {
        match value {
            Value::Int(value) => Self::Int(*value),
            Value::Float(value) => Self::Float(*value),
            Value::String(value) => Self::Text(value.to_string()),
            Value::Object(value) => Self::Object(*value),
            _ => Self::Hidden,
        }
    }

    fn describe(&self, tags: &BTreeMap<ObjectId, String>) -> String {
        match self {
            Self::Int(value) => value.to_string(),
            Self::Float(value) => format!("{value:?}"),
            Self::Text(value) => format!("{value:?}"),
            Self::Object(ObjectId::INVALID) => "nobody".to_owned(),
            Self::Object(value) => {
                tags.get(value).map_or_else(|| format!("#{:x}", value.raw()), |tag| format!("{tag}#{:x}", value.raw()))
            }
            Self::Hidden => "?".to_owned(),
        }
    }
}

impl fmt::Display for RunKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Script => "script",
            Self::Piece => "piece",
        })
    }
}
