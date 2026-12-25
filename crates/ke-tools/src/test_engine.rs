//! A small engine for trying the tools out, and for their tests: a garden, and commands that go wrong in every way.

use std::collections::BTreeMap;
use std::io;
use std::thread;
use std::time::Duration;

use ke_reflect::{CommandError, Deadline, Reflect, commands};
use ke_tools::{Server, Tools};

/// Answers the calls of the program that started this one until that ends, or for ever those of others, through a pipe with
/// a label.
pub fn run(label: Option<&str>) -> io::Result<()> {
    let server = label.map_or_else(Server::on_standard_streams, Server::on_pipe)?;
    let mut engine = TestEngine { garden: Garden::default() };
    let mut tools = Tools::new()
        .with_commands(|engine: &mut TestEngine| engine)
        .with_commands(|engine: &mut TestEngine| &mut engine.garden)
        .with_target("garden", |engine| &mut engine.garden, Garden::count);
    while server.answer_next(&mut tools, &mut engine, Duration::from_secs(60)) {}
    Ok(())
}

struct TestEngine {
    garden: Garden,
}

/// Where plants grow.
#[derive(Reflect)]
struct Garden {
    /// In the order in which they were planted.
    plants: Vec<Plant>,
    /// What is left in the can.
    #[reflect(unit = "l", range = 0.0..=10.0)]
    water: f32,
    /// How many plants there are of a kind.
    #[reflect(rebuilt)]
    kinds: BTreeMap<String, u32>,
}

/// Something that grows.
#[derive(Reflect)]
struct Plant {
    kind: String,
    #[reflect(unit = "m", range = 0.0..=100.0, default = 0.1)]
    height: f32,
    #[reflect(default)]
    state: State,
}

/// How a plant is.
#[derive(Default, Reflect)]
enum State {
    #[default]
    Green,
    /// It carries this many fruits.
    Ripe(u32),
}

impl Default for Garden {
    fn default() -> Self {
        let plant = |kind: &str, height, state| Plant { kind: kind.to_owned(), height, state };
        let plants = vec![plant("rose", 0.8, State::Green), plant("apple", 4.0, State::Ripe(12))];
        let mut garden = Self { plants, water: 5.0, kinds: BTreeMap::new() };
        garden.count();
        garden
    }
}

impl Garden {
    fn count(&mut self) {
        self.kinds.clear();
        for plant in &self.plants {
            *self.kinds.entry(plant.kind.clone()).or_default() += 1;
        }
    }
}

/// How many plants there are.
#[derive(Reflect)]
struct Census {
    kinds: BTreeMap<String, u32>,
}

#[commands]
impl Garden {
    /// Counts the plants of every kind.
    fn census(&self) -> Census {
        Census { kinds: self.kinds.clone() }
    }

    /// Waters all plants, so that they grow. It takes a litre for each.
    fn water(
        &mut self,
        /// How many times as high they get.
        #[reflect(range = 1.0..=2.0, default = 1.5)]
        factor: f32,
    ) -> Result<(), CommandError> {
        let needed = self.plants.len() as f32;
        if self.water < needed {
            return Err(format!("{needed} l of water are needed, and {} l are left", self.water).into());
        }
        self.water -= needed;
        self.plants.iter_mut().for_each(|plant| plant.height *= factor);
        Ok(())
    }
}

/// What came in.
#[derive(Reflect)]
struct Echo {
    text: String,
}

/// How long a command has waited.
#[derive(Reflect)]
struct Waited {
    #[reflect(unit = "s")]
    seconds: f32,
    /// Whether it had to stop early.
    out_of_time: bool,
}

#[commands]
impl TestEngine {
    /// Gives back the text it gets.
    fn echo(&self, text: String) -> Echo {
        Echo { text }
    }

    /// Waits, but not longer than the call allows.
    fn wait(&self, #[reflect(unit = "s", range = 0.0..=60.0)] seconds: f32, deadline: Deadline) -> Waited {
        let allowed = deadline.left().as_secs_f32();
        let seconds_waited = seconds.min(allowed);
        thread::sleep(Duration::from_secs_f32(seconds_waited));
        Waited { seconds: seconds_waited, out_of_time: allowed < seconds }
    }

    /// Stops answering for a while, whatever the call allows.
    fn hang(&self, #[reflect(unit = "s", range = 0.0..=60.0)] seconds: f32) {
        eprintln!("hanging for {seconds} s");
        thread::sleep(Duration::from_secs_f32(seconds));
    }

    /// Writes to standard output, which belongs to the answers.
    fn chatter(&self) {
        println!("a forgotten line");
    }

    /// Ends the engine with a fault.
    fn crash(&self) -> Result<(), CommandError> {
        panic!("this crash was asked for")
    }
}
