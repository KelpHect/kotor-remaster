//! How many instructions the machine runs in a second.
//!
//! `cargo bench -p ke-script --bench machine`. With `KOTOR_INSTALL` or `KOTOR2_INSTALL` set, the scripts of that game run too.

use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ke_formats::{Game, Install, ResRef, ResType};
use ke_frame::ObjectId;
use ke_script::{Action, Answer, Args, Fault, Host, Machine, Program};

/// Answers every action as if it knew nothing.
struct Nobody;

impl Host for Nobody {
    fn action(&mut self, _: &mut Machine, _: Action, _: &Args) -> Result<Answer, Fault> {
        Ok(Answer::Unset)
    }
}

/// `int a; int b; while (a < 7000) { b = b * 3 + a; a = a + 1; }` as the games' compiler writes it: 17 instructions for
/// each turn.
fn sum() -> Arc<Program> {
    let int = |value: i32| [&[4, 3][..], &value.to_be_bytes()].concat();
    let copy = |code: u8, offset: i32| [&[code, 1][..], &offset.to_be_bytes(), &[0, 4]].concat();
    let offset = |code: u8, offset: i32| [&[code, 0][..], &offset.to_be_bytes()].concat();
    let binary = |code: u8| vec![code, 0x20];
    let (top, down, drop) = (|at| copy(3, at), |at| copy(1, at), |bytes| offset(0x1B, bytes));
    let condition = [top(-8), int(7000), binary(0x0F)].concat();
    let body = [
        [top(-4), int(3), binary(0x16), top(-12), binary(0x14), down(-8), drop(-4)].concat(),
        [top(-8), int(1), binary(0x14), down(-12), drop(-4)].concat(),
    ]
    .concat();
    let leave = offset(0x1F, 6 + body.len() as i32 + 6);
    let back = offset(0x1D, -((condition.len() + leave.len() + body.len()) as i32));
    let code = [vec![2, 3, 2, 3], condition, leave, body, back, drop(-8), vec![0x20, 0]].concat();
    Program::new(ResRef::new("sum").expect("short"), &code)
}

/// Runs scripts again and again for two seconds and prints the best rate of a round.
///
/// Scripts with a fault are left out. Most of them wait for something that [`Nobody`] never answers and make a string
/// longer and longer meanwhile, which would be all that is measured.
fn measure(what: &str, game: Game, mut programs: Vec<Arc<Program>>) {
    let mut machine = Machine::new(game);
    programs.retain(|program| machine.run(&mut Nobody, program, ObjectId::new(1)).result.is_ok());
    let start = Instant::now();
    let (mut best, mut steps) = (0.0_f64, 0);
    while start.elapsed() < Duration::from_secs(2) {
        let round = Instant::now();
        steps = 0;
        for program in &programs {
            steps += u64::from(black_box(machine.run(&mut Nobody, program, ObjectId::new(1))).steps);
        }
        best = best.max(steps as f64 / round.elapsed().as_secs_f64());
    }
    println!("{what}: {} scripts, {steps} instructions, {:.0} million a second", programs.len(), best / 1e6);
}

fn main() {
    measure("a loop", Game::K1, vec![sum(); 20]);
    for variable in ["KOTOR_INSTALL", "KOTOR2_INSTALL"] {
        let Some(folder) = std::env::var_os(variable) else { continue };
        let install = Install::open(folder).expect("an install");
        let resources = install.every_resource().expect("whole archives");
        let scripts = resources.iter().filter(|resource| resource.id().kind == ResType::NCS);
        let read = |resource: &ke_formats::Resource| {
            Program::read(resource.id().name, &resource.read().expect("a readable file")).expect("a script")
        };
        let start = Instant::now();
        let programs: Vec<_> = scripts.map(read).collect();
        println!("{}: {} scripts read in {:.2?}", install.game(), programs.len(), start.elapsed());
        measure("  run once each", install.game(), programs);
    }
}
