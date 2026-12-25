//! Plays a module without a window and writes what happens, to compare with another engine or another version.
//!
//! `cargo run -p ke-game --example trace -- <install> <module> <steps> <file>`

use std::error::Error;
use std::sync::Arc;
use std::{env, fs};

use ke_formats::{Install, ResRef};
use ke_frame::StepInput;
use ke_game::area::Destination;
use ke_game::object::{Creature, Kind, Object};
use ke_game::{Content, Lengths, Output, Trace, World, module, step};

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let [install, name, steps, file] = arguments.as_slice() else {
        return Err("give an install, a module, a number of steps and a file".into());
    };
    let install = Install::open(install)?;
    let name = ResRef::new(name).ok_or("a module has at most 16 letters")?;
    let mut resources = install.resources().clone();
    resources.mount_module(name, None)?;
    let (texts, lengths) = (Arc::new(install.talk_table()?), Arc::new(Lengths::read(&resources)?));
    let content = Content::read(install.game(), texts, &resources)?.with_lengths(lengths);

    let mut world = World::new(1);
    module::begin(&mut world, &content);
    module::add_player(&mut world, Object::new(Kind::Creature(Box::<Creature>::default()), "player"));
    module::open(&mut world, &content, &Destination::entry(name))?;
    let mut output = Output::recording();
    let mut trace = Trace::new(content.game());
    trace.add(&world, &content, &output);
    for _ in 0..steps.parse()? {
        step(&mut world, &content, &StepInput::default(), &mut output);
        trace.add(&world, &content, &output);
    }
    fs::write(file, trace.text())?;
    Ok(())
}
