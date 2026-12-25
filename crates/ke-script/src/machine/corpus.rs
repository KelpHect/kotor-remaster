//! Runs every script of both games with a made-up host and compares what happens, instruction by instruction, with what
//! the C++ engine's machine did.
//!
//! The host answers from a hash of a seed, the number of the call and the number of the action, starts the scripts that
//! `ExecuteScript` names and runs the pieces that scripts leave for later. A digest takes in every instruction with the
//! height of the stack, every argument, every kept piece and every end. The expected numbers come from `engine/src/script`
//! of commit 13743d2b with this host and with the signatures of [`signatures`]; its own don't know K2 or the handlers that
//! don't do what is declared.
//!
//! One difference is taken out here: the C++ machine gives a script inside another a stack of its own. In the original
//! they share one, so a piece that keeps the whole stack also keeps the cells of the outer script.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, VecDeque};

use ke_formats::{Install, ResType, Sha256};

use super::*;
use crate::{Effect, Event, Location, Talent};

/// How many pieces run for each script.
const PIECES: usize = 100;

thread_local! {
    static SEEN: Cell<Seen> = const { Cell::new(Seen { digest: 0, bottom: 0 }) };
}

#[derive(Clone, Copy)]
struct Seen {
    digest: u64,
    /// Where the running script's part of the stack starts. The C++ machine gives each script a stack of its own.
    bottom: usize,
}

/// Called before each instruction.
pub(super) fn observe(position: u32, height: usize) {
    let seen = SEEN.get();
    note([position + 13, (height - seen.bottom.min(height)) as u32]);
}

fn note<const N: usize>(words: [u32; N]) {
    let mut seen = SEEN.get();
    for word in words {
        seen.digest = (seen.digest ^ u64::from(word)).wrapping_mul(FNV_PRIME);
    }
    SEEN.set(seen);
}

const FNV_START: u64 = 0xCBF2_9CE4_8422_2325;
const FNV_PRIME: u64 = 0x100_0000_01B3;

/// What happened to all scripts.
#[derive(Debug, Default, PartialEq, Eq)]
struct Totals {
    calls: u64,
    pieces: u64,
    returned: u64,
    failed: u64,
    limited: u64,
    digest: u64,
}

/// A piece that a script left for later.
struct Later {
    piece: Continuation,
    object: ObjectId,
    /// How many of its cells belong to an outer script.
    outer: usize,
}

struct MadeUp<'a> {
    scripts: &'a HashMap<ResRef, Arc<Program>>,
    seed: u32,
    calls: u32,
    later: VecDeque<Later>,
    totals: Totals,
    faults: BTreeMap<String, u32>,
}

impl<'a> MadeUp<'a> {
    fn new(scripts: &'a HashMap<ResRef, Arc<Program>>, seed: u32) -> Self {
        Self { scripts, seed, calls: 0, later: VecDeque::new(), totals: Totals::default(), faults: BTreeMap::new() }
    }

    fn run(&mut self, machine: &mut Machine, program: &Arc<Program>, object: ObjectId) {
        let outer = enter(machine.stack.len());
        let outcome = machine.run(self, program, object);
        leave(outer);
        if machine.scripts.len() == SCRIPT_LIMIT {
            return note([0xDEAD]);
        }
        self.note_end(machine, &outcome);
    }

    fn resume(&mut self, machine: &mut Machine, later: Later) {
        let outer = enter(machine.stack.len() + later.outer);
        let outcome = machine.resume(self, later.piece, later.object);
        leave(outer);
        self.note_end(machine, &outcome);
    }

    fn note_end(&mut self, machine: &Machine, outcome: &Outcome) {
        let (code, counter) = match &outcome.result {
            Ok(_) => (1, &mut self.totals.returned),
            Err(ScriptError { fault: Fault::InstructionLimit, .. }) => (3, &mut self.totals.limited),
            Err(_) => (2, &mut self.totals.failed),
        };
        note([code]);
        if let Some(value) = outcome.returned() {
            note([7, value as u32]);
        }
        if machine.scripts.is_empty() {
            *counter += 1;
            if let Err(error) = &outcome.result {
                *self.faults.entry(format!("{}: {:?}", error.script, error.fault)).or_default() += 1;
            }
        }
    }

    fn answer(&self, result: Option<Kind>, hash: u32) -> Answer {
        let number = hash >> 8;
        let tag = number % 20 + 1;
        match result {
            _ if self.seed == 0 => Answer::Unset,
            None => Answer::Nothing,
            Some(Kind::Int) => match hash & 7 {
                0 => 0,
                1 | 2 => 1,
                3 => -1,
                4 => (number % 10) as i32,
                5 => (number % 100) as i32,
                6 => number as i32,
                _ => -((number % 50) as i32),
            }
            .into(),
            Some(Kind::Float) => made_up_float(hash).into(),
            Some(Kind::String) => Text::from(&*match hash & 3 {
                0 => String::new(),
                1 => format!("x{}", number % 100),
                2 => (number % 1000).to_string(),
                _ => "K_Test_Name".into(),
            })
            .into(),
            Some(Kind::Object) if hash & 3 == 0 => ObjectId::INVALID.into(),
            Some(Kind::Object) => ObjectId::new(number % 40 + 1).into(),
            Some(Kind::Vector) => Vec3::from([0, 7, 13].map(|turn| made_up_float(hash.rotate_left(turn)))).into(),
            Some(Kind::Effect) => Effect::new(tag.into(), 0).into(),
            Some(Kind::Event) => Event { ints: vec![tag as i32], ..Event::default() }.into(),
            Some(Kind::Location) => Location { position: Vec3::X * tag as f32, ..Location::default() }.into(),
            Some(Kind::Talent) => Talent { id: tag as i32, ..Talent::default() }.into(),
            Some(Kind::Command) => unreachable!("no action gives one"),
        }
    }
}

fn enter(bottom: usize) -> usize {
    let seen = SEEN.get();
    SEEN.set(Seen { bottom, ..seen });
    seen.bottom
}

fn leave(bottom: usize) {
    SEEN.set(Seen { bottom, ..SEEN.get() });
}

fn made_up_float(hash: u32) -> f32 {
    let value = ((hash >> 8) % 1000) as f32 / 10.0;
    [0.0, value, -value, 1.0][(hash & 3) as usize]
}

fn hash(seed: u32, call: u32, number: u32) -> u32 {
    let parts = [(seed, 0x9E37_79B1), (call, 0x85EB_CA77), (number, 0xC2B2_AE3D_u32)];
    let mut x = parts.iter().fold(0, |x, (part, factor)| x ^ factor.wrapping_mul(*part));
    x = (x ^ x >> 15).wrapping_mul(0x2C1B_3C6D);
    x = (x ^ x >> 12).wrapping_mul(0x297A_2D39);
    x ^ x >> 15
}

fn note_value(value: &Value) {
    match value {
        Value::Int(value) => note([1, *value as u32]),
        Value::Float(value) => note([2, value.to_bits()]),
        Value::String(text) => {
            note([3, text.len() as u32]);
            text.as_bytes().iter().for_each(|byte| note([u32::from(*byte)]));
        }
        Value::Object(object) => note([4, object.raw()]),
        Value::Effect(effect) => note([5, effect.id as u32]),
        Value::Event(event) => note([5, event.ints.first().copied().unwrap_or(0) as u32]),
        Value::Location(location) => note([5, location.position.x as u32]),
        Value::Talent(talent) => note([5, talent.id.max(0) as u32]),
    }
}

fn note_argument(argument: &Argument, outer: usize) {
    match argument {
        Argument::Value(value) => note_value(value),
        Argument::Vector(vector) => vector.to_array().iter().for_each(|value| note([2, value.to_bits()])),
        Argument::Command(piece) => {
            let base = piece.base.saturating_sub(outer as u32);
            note([6, piece.position + 13, base, (piece.stack.len() - outer) as u32]);
            piece.stack[outer..].iter().for_each(note_value);
        }
    }
}

impl Host for MadeUp<'_> {
    fn action(&mut self, machine: &mut Machine, action: Action, args: &Args) -> Result<Answer, Fault> {
        let script = machine.scripts.last().expect("a script calls");
        let Op::Action { number, passed } = script.program.ops[script.op as usize] else { panic!("not a call") };
        let hash = hash(self.seed, self.calls, number.into());
        self.calls += 1;
        note([0xAC71_0000 + u32::from(number)]);
        let whole = |piece: &Continuation| piece.stack.len() == machine.stack.len();
        let outer = |piece: &Continuation| if whole(piece) { SEEN.get().bottom } else { 0 };
        for argument in args.list.iter().take(passed.into()) {
            note_argument(argument, if let Argument::Command(piece) = argument { outer(piece) } else { 0 });
        }
        let mut keep = |piece: &Continuation, object| {
            self.later.push_back(Later { piece: piece.clone(), object, outer: outer(piece) });
        };
        match action {
            Action::AssignCommand => keep(args.command(1)?, args.object(0)?),
            Action::DelayCommand => keep(args.command(1)?, machine.object()),
            Action::ActionDoCommand => keep(args.command(0)?, machine.object()),
            Action::ExecuteScript => {
                let name = ResRef::from_bytes(args.string(0)?.as_bytes());
                if let Some(program) = name.and_then(|name| self.scripts.get(&name)) {
                    self.run(machine, &Arc::clone(program), args.object(1)?);
                }
            }
            _ => {}
        }
        Ok(self.answer(signatures(machine.game)[usize::from(number)].result, hash))
    }
}

/// Every different script of an install, and which one a name stands for: of several, the one with the smallest hash.
fn scripts(install: &Install) -> (Vec<Arc<Program>>, HashMap<ResRef, Arc<Program>>) {
    let mut known = HashMap::new();
    let mut names: HashMap<ResRef, (u64, Arc<Program>)> = HashMap::new();
    for resource in install.every_resource().expect("the archives are whole") {
        if resource.id().kind != ResType::NCS {
            continue;
        }
        let name = resource.id().name;
        let file = resource.read().expect("a readable script");
        let hash = file.iter().fold(FNV_START, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME));
        let program = known.entry(Sha256::of(&file)).or_insert_with(|| Program::read(name, &file).expect("a script"));
        if names.get(&name).is_none_or(|(least, _)| hash < *least) {
            names.insert(name, (hash, Arc::clone(program)));
        }
    }
    let names = names.into_iter().map(|(name, (_, program))| (name, program)).collect();
    (known.into_values().collect(), names)
}

fn run_all(install: &Install, seeds: u32) -> Vec<Totals> {
    let (programs, names) = scripts(install);
    let mut machine = Machine::new(install.game());
    let mut results = Vec::new();
    for seed in 0..seeds {
        let mut totals = Totals::default();
        let mut faults = BTreeMap::new();
        for program in &programs {
            SEEN.set(Seen { digest: FNV_START, bottom: 0 });
            let mut host = MadeUp::new(&names, seed);
            host.totals = mem::take(&mut totals);
            host.faults = mem::take(&mut faults);
            host.run(&mut machine, program, ObjectId::new(0x100));
            for _ in 0..PIECES {
                let Some(later) = host.later.pop_front() else { break };
                host.resume(&mut machine, later);
                host.totals.pieces += 1;
            }
            host.totals.calls += u64::from(host.calls);
            // Added up, so that the order of the scripts doesn't matter.
            host.totals.digest = host.totals.digest.wrapping_add(SEEN.get().digest);
            totals = host.totals;
            faults = host.faults;
        }
        println!("seed {seed}: {totals:?} {faults:?}");
        results.push(totals);
    }
    results
}

/// Runs every script several times with a few of its bytes changed.
fn run_damaged(install: &Install) {
    let (programs, names) = scripts(install);
    let mut machine = Machine::new(install.game());
    let mut state = 1;
    let mut scramble = move || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state as usize
    };
    for (seed, program) in programs.iter().enumerate() {
        for _ in 0..4 {
            let mut code = program.code().to_vec();
            for _ in 0..=scramble() % 4 {
                let place = scramble() % code.len();
                code[place] = scramble() as u8;
            }
            let program = Program::new(program.name(), &code);
            let mut host = MadeUp::new(&names, seed as u32);
            host.run(&mut machine, &program, ObjectId::new(0x100));
            for _ in 0..PIECES {
                let Some(later) = host.later.pop_front() else { break };
                host.resume(&mut machine, later);
            }
            assert!(machine.stack.is_empty() && machine.returns.is_empty() && machine.scripts.is_empty());
        }
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn damaged_scripts_of_k1_end() {
    run_damaged(&install("KOTOR_INSTALL"));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn damaged_scripts_of_k2_end() {
    run_damaged(&install("KOTOR2_INSTALL"));
}

fn install(variable: &str) -> Install {
    let folder = std::env::var_os(variable).expect("the variable names the folder of the game");
    Install::open(folder).expect("an install")
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_script_of_k1_runs_as_on_the_cpp_engine() {
    let install = install("KOTOR_INSTALL");
    assert_eq!(scripts(&install).0.len(), 8_666);
    let expected = [
        totals([113_431, 8_888, 17_468, 86, 0], 0x2722_20a2_2d64_c02d),
        totals([173_843, 11_696, 20_358, 4, 0], 0x7934_9e9e_c5fa_6a38),
        totals([182_201, 11_081, 19_742, 4, 1], 0xf786_57ae_767c_3743),
        totals([321_046, 12_013, 20_663, 9, 7], 0x7f69_6163_4c1e_3626),
        totals([331_589, 11_340, 19_991, 8, 7], 0x0e11_de15_7cd4_aede),
    ];
    assert_eq!(run_all(&install, 5), expected);
}

/// The faults are the original's as well: divisions by a made-up 0, endless waits for an answer, and three calls to an
/// action whose handler wants an argument that no script passes.
#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_script_of_k2_runs_as_on_the_cpp_engine() {
    let install = install("KOTOR2_INSTALL");
    assert_eq!(scripts(&install).0.len(), 3_732);
    let expected = [
        totals([373_339, 3_313, 6_992, 25, 28], 0x77c8_639d_2493_6a2e),
        totals([103_235, 4_270, 7_999, 0, 3], 0xa3ab_a741_c226_a85c),
        totals([111_343, 3_896, 7_621, 3, 4], 0xc497_d2ed_0777_ca21),
        totals([217_770, 4_197, 7_903, 1, 25], 0x3879_d704_f674_d3d5),
        totals([311_329, 4_624, 8_318, 0, 38], 0x1985_1398_bb0b_46f9),
    ];
    assert_eq!(run_all(&install, 5), expected);
}

fn totals([calls, pieces, returned, failed, limited]: [u64; 5], digest: u64) -> Totals {
    Totals { calls, pieces, returned, failed, limited, digest }
}
