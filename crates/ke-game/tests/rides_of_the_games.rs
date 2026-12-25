//! Every race and every turret of both games, played by pilots that see only what the interface shows.
//!
//! `cargo nextest run -p ke-game --run-ignored only rides_of_the_games --no-capture` also says how each one went.

mod common;

use std::collections::BTreeMap;

use common::pilot::{self, Gunner};
use common::{install, load, resref};
use ke_formats::Install;
use ke_frame::{Command, MinigameButton, MinigameView, StepInput};
use ke_game::{Content, Global, Output, World, module, step, view};
use ke_math::{Vec2, Vec3};

/// A campaign that goes from module to module.
struct Trip {
    install: Install,
    content: Content,
    world: World,
    output: Output,
    /// The scripts that ended early, with the reason and how often.
    failures: BTreeMap<String, u32>,
}

impl Trip {
    /// Starts in a module, with a player's character of no particular kind.
    fn new(variable: &str, name: &str) -> Self {
        let install = install(variable);
        let content = load(&install, name);
        let world = common::begin(&content, name);
        Self { install, content, world, output: Output::default(), failures: BTreeMap::new() }
    }

    fn module(&self) -> String {
        self.world.module.name.to_string()
    }

    /// Makes a step, and goes on to the next module when the game wants it.
    fn step(&mut self, input: &StepInput) {
        step(&mut self.world, &self.content, input, &mut self.output);
        for error in &self.output.failed {
            *self.failures.entry(error.to_string()).or_default() += 1;
        }
        if let Some(destination) = self.world.destination.clone() {
            self.content = load(&self.install, destination.module.as_str());
            module::open(&mut self.world, &self.content, &destination).expect("the next module opens");
        }
    }

    /// Makes steps until this is so. Whether it ever was.
    fn wait(&mut self, steps: usize, is_so: impl Fn(&Self) -> bool) -> bool {
        (0..steps).any(|_| {
            self.step(&StepInput::default());
            is_so(self)
        })
    }

    fn is_in(&self, module: &str) -> bool {
        self.world.module.name.as_str().eq_ignore_ascii_case(module)
    }

    /// Goes to a race or a turret by the script with which the story does it.
    fn enter(&mut self, script: &str, module: &str) {
        self.run(script);
        assert!(
            self.wait(600, |trip| trip.is_in(module) && trip.ride().is_some()),
            "{script} leads to {}",
            self.module()
        );
    }

    /// No script may have called an action of a race or a turret that isn't there, or in vain. One does so in the original,
    /// too: the script of the mines of K2 gives this action a number but nobody whom it is for, and ends there (K2 0x006f77a0).
    fn check_failures(&self) {
        let is_known =
            |failure: &str| failure.starts_with("script mine,") && failure.contains("SWMG_SetPlayerInvincibility");
        let own = self.failures.keys().filter(|failure| failure.contains("SWMG") && !is_known(failure));
        let own: Vec<&String> = own.collect();
        assert!(own.is_empty(), "{own:?}");
    }

    fn steps(&mut self, count: usize) {
        (0..count).for_each(|_| self.step(&StepInput::default()));
    }

    /// Runs a script on the player's character.
    fn run(&mut self, script: &str) {
        let command = Command::RunScript { script: resref(script), object: self.world.party.player };
        self.step(&StepInput { commands: vec![command], ..StepInput::default() });
    }

    fn ride(&self) -> Option<MinigameView> {
        view(&self.world, &self.content, &self.output).minigame
    }

    fn number(&self, name: &str) -> i32 {
        match self.world.globals.get(name) {
            Some(Global::Number(value)) => i32::from(*value),
            other => panic!("{name} is {other:?}"),
        }
    }

    fn set(&mut self, name: &str, value: i8) {
        self.world.globals.set(name, Global::Number(value));
    }
}

/// A race: the module where the story begins it and the script that does it, or nothing when the race is entered straight
/// away; the race; the module to which it goes back; and what the names of its best time begin with.
struct Race {
    from: Option<(&'static str, &'static str)>,
    module: &'static str,
    back: &'static str,
    time: &'static str,
}

const RACES: [Race; 3] = [
    Race { from: Some(("tar_m03af", "k_ptar_swooprun")), module: "tar_m03mg", back: "tar_m03af", time: "TAR_SWOOP" },
    Race { from: Some(("tat_m17ae", "k_ptat_swoop04")), module: "tat_m17mg", back: "tat_m17ae", time: "TAT_SWOOP" },
    Race { from: Some(("manm26ab", "k_pman_swoop42")), module: "manm26mg", back: "manm26ab", time: "MAN_SWOOP" },
];

const K2_RACES: [Race; 3] = [
    Race { from: None, module: "211tel", back: "207tel", time: "211TEL_SWOOP" },
    Race { from: None, module: "371nar", back: "301nar", time: "371NAR_SWOOP" },
    Race { from: None, module: "510ond", back: "503ond", time: "510OND_SWOOP" },
];

/// How a race went.
#[derive(Debug, PartialEq)]
struct Finish {
    /// The time that the scripts have noted, in seconds.
    seconds: i32,
    top_speed: f32,
    pads: usize,
    /// How far to the side the player went at most.
    farthest: f32,
    /// The state of the world at the finish.
    hash: u64,
}

impl Race {
    /// Goes to the start.
    fn begin(&self, variable: &str) -> Trip {
        let Some((module, script)) = self.from else {
            let mut trip = Trip::new(variable, self.module);
            assert!(trip.wait(600, |trip| trip.ride().is_some()), "the race begins");
            return trip;
        };
        let mut trip = Trip::new(variable, module);
        trip.steps(30);
        trip.enter(script, self.module);
        trip
    }

    /// Rides until the scripts have noted the time. The pilot shifts no higher than to the last gear.
    fn ride(&self, trip: &mut Trip, last_gear: i32, pilot: impl Fn(&MinigameView, usize) -> StepInput) -> Finish {
        /// The scripts of all races say with this gear that the race is over.
        const OVER: i32 = 6;
        let (mut top_speed, mut farthest) = (0.0_f32, 0.0_f32);
        let pads = trip.ride().expect("a race goes on").others.len();
        for step in 0..9000 {
            let ride = trip.ride().expect("the race goes on");
            (top_speed, farthest) = (top_speed.max(ride.speed), farthest.max(ride.offset.x.abs()));
            let gear = trip.number("MIN_RACE_GEAR");
            if gear == OVER {
                let [minutes, seconds] = ["_MIN", "_SEC"].map(|part| trip.number(&format!("{}{part}", self.time)));
                let pads = pads - ride.others.len();
                return Finish { seconds: minutes * 60 + seconds, top_speed, pads, farthest, hash: trip.world.hash() };
            }
            let mut input = pilot(&ride, step);
            input.commands.retain(|_| gear < last_gear);
            trip.step(&input);
        }
        panic!("the race has no end");
    }
}

/// Shifts and does nothing else.
fn no_hands(_: &MinigameView, step: usize) -> StepInput {
    let shift = step.is_multiple_of(16).then_some(Command::Minigame(MinigameButton::Fire));
    StepInput { commands: shift.into_iter().collect(), ..StepInput::default() }
}

/// Rides every race well, then again in the same way, and once badly.
fn ride_all(variable: &str, races: &[Race], check: impl Fn(&Race, &Finish)) {
    for race in races {
        let mut trip = race.begin(variable);
        let finish = race.ride(&mut trip, 5, pilot::race);
        println!("{}: {finish:?}", race.module);
        check(race, &finish);
        assert!(trip.wait(1200, |trip| trip.is_in(race.back)), "it goes back from {}", trip.module());
        trip.steps(60);
        assert_eq!(trip.ride(), None, "the race is over");
        trip.check_failures();
        assert_eq!(race.ride(&mut race.begin(variable), 5, pilot::race), finish, "the same inputs give the same race");
        let slow = race.ride(&mut race.begin(variable), 1, no_hands);
        println!("{} without a hand: {} seconds", race.module, slow.seconds);
        assert!(slow.seconds > finish.seconds, "{}", race.module);
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn all_races_of_the_first_game_can_be_won() {
    ride_all("KOTOR_INSTALL", &RACES, |race, finish| {
        // The last gear goes up to 210 without any pad.
        assert!(finish.top_speed > 210.0 && finish.pads > 5 && finish.seconds < 35, "{}: {finish:?}", race.module);
        assert!(finish.farthest <= 20.0, "it stays in the tunnel: {finish:?}");
    });
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn all_races_of_the_second_game_can_be_finished() {
    ride_all("KOTOR2_INSTALL", &K2_RACES, |race, finish| {
        assert!(finish.top_speed > 170.0 && finish.farthest <= 20.0, "{}: {finish:?}", race.module);
    });
}

impl Trip {
    /// Shoots until nobody is left and the scripts lead somewhere else. Where to.
    fn shoot(&mut self) -> String {
        let (mut gunner, module) = (Gunner::default(), self.world.module.name);
        let mut left = self.ride().expect("a turret").others.len();
        for step in 0..18_000 {
            let Some(ride) = self.ride().filter(|_| self.world.module.name == module) else { return self.module() };
            assert!(ride.others.iter().all(|enemy| (100 - enemy.hit_points) % 30 == 0), "each hit takes 30");
            if ride.others.len() < left {
                left = ride.others.len();
                println!("{module}: {left} are left after {step} steps, with {} hit points", ride.player.hit_points);
            }
            self.step(&gunner.shoot(&ride));
        }
        panic!("{left} are still left in {module}");
    }
}

/// Enters the turret of KOTOR 1 as the flight from Taris does.
fn flee_from_taris() -> Trip {
    let mut trip = Trip::new("KOTOR_INSTALL", "stunt_07");
    trip.set("K_KOTOR_MASTER", 10);
    trip.set("K_STAR_MAP", 0);
    trip.enter("k_ren_taris03", "m12ab");
    trip
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_turret_of_the_first_game_can_be_won() {
    let mut trip = flee_from_taris();
    let ride = trip.ride().expect("the fight has begun");
    assert_eq!((ride.others.len(), ride.player.hit_points), (6, 3000));
    // Every fighter has counted itself in its first script.
    assert_eq!((trip.number("ebo_num_fighters"), trip.number("K_TURRET_SKYBOX")), (6, 5));
    assert_eq!(trip.shoot(), "ebo_m12aa");
    assert_eq!(trip.number("K_TURRET_SKYBOX"), -1);
    trip.check_failures();
}

/// How far the barrels turn. The start is 7 degrees up, and the limits of 2 and 45 count from there (K1 0x0066cfd0).
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_turret_of_the_first_game_turns_as_far_as_the_original() {
    let mut trip = flee_from_taris();
    let turn = |trip: &mut Trip, mouse: Vec2, steps: usize| {
        (0..steps).for_each(|_| trip.step(&StepInput { mouse, ..StepInput::default() }));
        trip.ride().expect("a turret").offset
    };
    assert_eq!(turn(&mut trip, Vec2::ZERO, 1), Vec3::new(9.0, 0.0, 0.0));
    let left = turn(&mut trip, Vec2::new(-20.0, 0.0), 30);
    assert!((left.z - 50.0).abs() < 0.01, "100 degrees in a second: {left:?}");
    assert_eq!(turn(&mut trip, Vec2::new(0.0, 20.0), 60).x, 52.0);
    assert_eq!(turn(&mut trip, Vec2::new(0.0, -20.0), 60).x, 9.0);
}

/// Nobody shoots back, and the scripts end the game.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_turret_of_the_first_game_can_be_lost() {
    let mut trip = flee_from_taris();
    let is_lost = |trip: &Trip| view(&trip.world, &trip.content, &trip.output).ending.is_some();
    let mut last = 3000;
    for _ in 0..20_000 {
        trip.steps(1);
        let Some(ride) = trip.ride() else { break };
        assert_eq!((last - ride.player.hit_points) % 10, 0, "each hit takes 10");
        last = ride.player.hit_points;
        if is_lost(&trip) {
            println!("lost with {last} hit points");
            assert!(last < 2000 && trip.is_in("m12ab"));
            return;
        }
    }
    // The script of the end calls an action that another family still has to write.
    let is_cut_short = trip.failures.keys().any(|failure| failure.contains("DisableVideoEffect"));
    assert!(last < 2000 && is_cut_short, "the ship still flies with {last} hit points in {}", trip.module());
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn both_turrets_with_fighters_of_the_second_game_can_be_won() {
    for (module, enemies, next) in [("505ond", 8, "504ond"), ("421dxn", 6, "003ebo")] {
        let mut trip = Trip::new("KOTOR2_INSTALL", module);
        assert!(trip.wait(600, |trip| trip.ride().is_some()));
        assert_eq!(trip.ride().map(|ride| ride.others.len()), Some(enemies));
        assert_eq!(trip.shoot(), next);
        assert_eq!(trip.failures, BTreeMap::new(), "{module}");
    }
}
