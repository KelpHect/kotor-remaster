//! Races and turrets made in code.
//!
//! All tracks go north at one metre a step, so that a test can count where somebody is.

use std::collections::BTreeMap;

use ke_formats::area::Are;
use ke_formats::gff::{Struct, Value};
use ke_formats::ifo::Ifo;
use ke_formats::{CodePage, Game, Lyt, LytModel, ResId, ResType};
use ke_frame::{Command, MinigameButton, MinigameView, ObjectId, StepInput};
use ke_game::{step, view};
use ke_math::{Vec2, Vec3};

use super::figure::Figure;
use super::goods::{fields, name};
use super::{Play, resref};

/// A race or a turret, and what is in it.
pub struct Course {
    minigame: Struct,
    player: Struct,
    enemies: Vec<Struct>,
    obstacles: Vec<Struct>,
    layout: Lyt,
    figures: BTreeMap<String, Figure>,
}

/// How long the tracks are, in metres and steps.
pub const LENGTH: f32 = 600.0;

impl Course {
    /// A race with nothing on the track. The swoop is a cube with sides of one metre, and it steers up to 10 metres to each
    /// side.
    pub fn race() -> Self {
        let tunnel = [("TunnelXPos", 10.0), ("TunnelXNeg", -10.0), ("Sphere_Radius", 1.0)];
        Self::new(1, "swoop").numbers(&tunnel)
    }

    /// A turret that turns around without end, and up to 45 degrees up and down.
    pub fn turret() -> Self {
        let tunnel = [("TunnelXPos", 45.0), ("TunnelXNeg", -45.0), ("Sphere_Radius", 1.0)];
        let endless = Value::Vec3(Vec3::Z);
        let camera = Figure::new("Seat").node("camerahook", Vec3::Z).clip("ready", 1.0, &[]);
        let turret = Self::new(2, "turret").numbers(&tunnel).player("TunnelInfinite", endless).figure("seat", camera);
        turret.player("Camera", name("seat")).player("CameraRotate", Value::U8(1)).still("track")
    }

    fn new(kind: u32, body: &str) -> Self {
        let swoop = Figure::new(body).cube("hitbullet", Vec3::ZERO, 0.5).node("gunbank0", Vec3::Y);
        let swoop = swoop.node("camerahook", Vec3::new(0.0, -5.0, 2.0));
        let mut minigame = fields(&[("Type", Value::U32(kind)), ("LateralAccel", Value::F32(0.0))]);
        minigame.set("MovementPerSec", Value::F32(60.0));
        let course = Self {
            minigame,
            player: rider("track", body),
            enemies: Vec::new(),
            obstacles: Vec::new(),
            layout: Lyt::default(),
            figures: BTreeMap::new(),
        };
        let gun = Figure::new("Gun").node("bullethook0", Vec3::Y).clip("ready", 1.0, &[]);
        let gun = gun.clip("fire", 0.2, &[(0.0, "fire0")]);
        let bullet = Figure::new("Bullet").clip("ready", 1.0, &[]).clip("explode", 0.5, &[]);
        let bullet = bullet.cube("glow", Vec3::ZERO, 0.1);
        course.track("track", Vec3::ZERO).figure(body, clips(swoop)).figure("gun", gun).figure("bullet", bullet)
    }

    /// Changes something of the whole.
    pub fn set(mut self, label: &str, value: Value) -> Self {
        self.minigame.set(label, value);
        self
    }

    /// Changes something of the player.
    pub fn player(mut self, label: &str, value: Value) -> Self {
        self.player.set(label, value);
        self
    }

    /// Changes numbers of the player.
    pub fn numbers(self, numbers: &[(&str, f32)]) -> Self {
        numbers.iter().fold(self, |course, (label, value)| course.player(label, Value::F32(*value)))
    }

    /// Adds a model, or puts another one in its place.
    pub fn figure(mut self, name: &str, figure: Figure) -> Self {
        self.figures.insert(name.to_owned(), figure);
        self
    }

    /// Adds a track that begins here. Its name in the file has a capital letter, as those of the games.
    fn track(mut self, name: &str, position: Vec3) -> Self {
        self.layout.tracks.push(LytModel { model: resref(name), position });
        let hook = Figure::new(&capital(name)).node("modelhook", Vec3::ZERO);
        let clip = hook.clip("track", LENGTH / 60.0, &[(1.0, "custom_Mark")]);
        self.figure(name, clip.moving("modelhook", Vec3::Y * LENGTH))
    }

    /// Lets a track stand still.
    pub fn still(self, name: &str) -> Self {
        let hook = Figure::new(&capital(name)).node("modelhook", Vec3::ZERO);
        self.figure(name, hook.clip("track", LENGTH / 60.0, &[]))
    }

    /// Adds an enemy on a track of its own that begins here, a cube with sides of two metres.
    pub fn enemy(mut self, name: &str, position: Vec3, more: &[(&str, Value)]) -> Self {
        let body = format!("{name}b");
        let mut enemy = rider(name, &body);
        enemy.set("Sphere_Radius", Value::F32(1.0));
        more.iter().for_each(|(label, value)| enemy.set(label, value.clone()));
        self.enemies.push(enemy);
        let cube = Figure::new(&body).cube("hitbullet", Vec3::ZERO, 1.0).node("gunbank0", Vec3::Y);
        self.track(name, position).figure(&body, clips(cube))
    }

    /// Adds an obstacle here, a cube with sides of two metres, and scripts for it.
    pub fn obstacle(mut self, model: &str, position: Vec3, scripts: &[(&str, &str)]) -> Self {
        self.layout.obstacles.push(LytModel { model: resref(model), position });
        self.obstacles.push(fields(&[("Name", name(model)), ("Scripts", names(scripts))]));
        let cube = Figure::new(&capital(model)).cube("hitbump", Vec3::ZERO, 1.0).cube("hitbullet", Vec3::ZERO, 1.0);
        self.figure(model, cube.clip("ready", 1.0, &[]))
    }

    /// A world in which this begins with the next step.
    pub fn play(mut self, game: Game) -> Play {
        let mut play = Play::new(game);
        self.minigame.set("Player", Value::Struct(self.player));
        self.minigame.set("Enemies", Value::List(self.enemies));
        self.minigame.set("Obstacles", Value::List(self.obstacles));
        let area = Value::List(vec![fields(&[("Area_Name", name("area"))])]);
        let information = Ifo::read(&fields(&[("Mod_Area_list", area)]), CodePage::Western);
        let area = Are::read(&fields(&[("MiniGame", Value::Struct(self.minigame))]), CodePage::Western);
        let content = &mut play.content;
        content.insert(ResId::new(resref("module"), ResType::IFO), information);
        content.insert(ResId::new(resref("area"), ResType::ARE), area);
        content.insert(ResId::new(resref("area"), ResType::LYT), self.layout);
        for (name, figure) in self.figures {
            content.insert_model(resref(&name), figure.model());
        }
        play
    }
}

/// The clips of somebody.
fn clips(figure: Figure) -> Figure {
    figure.clip("Ready_01", 1.0, &[]).clip("damage", 0.2, &[]).clip("die", 0.5, &[])
}

fn capital(name: &str) -> String {
    name[..1].to_ascii_uppercase() + &name[1..]
}

/// The player or an enemy on a track.
fn rider(track: &str, body: &str) -> Struct {
    let models = Value::List(vec![fields(&[("Model", name(body))])]);
    let numbers = [("Hit_Points", Value::U32(100)), ("Max_HPs", Value::U32(100)), ("Num_Loops", Value::I32(-1))];
    let mut rider = fields(&numbers);
    rider.set("Track", name(track));
    rider.set("Models", models);
    rider
}

/// Scripts or sounds by their labels.
pub fn names(of: &[(&str, &str)]) -> Value {
    Value::Struct(fields(&of.iter().map(|(label, script)| (*label, name(script))).collect::<Vec<_>>()))
}

/// A bank of guns that fires every half a second. Its bullets fly 120 metres a second for a second, take 40 hit points and
/// hurt whom `target` says: 1 the player, 2 enemies.
pub fn guns(target: u32) -> Value {
    let mut bullet = fields(&[("Bullet_Model", name("bullet")), ("Damage", Value::U32(40))]);
    let numbers = [("Lifespan", 1.0), ("Speed", 120.0), ("Rate_Of_Fire", 0.5)];
    numbers.iter().for_each(|(label, value)| bullet.set(label, Value::F32(*value)));
    bullet.set("Target_Type", Value::U32(target));
    bullet.set("Collision_Sound", name("hit"));
    let mut bank = fields(&[("BankID", Value::U32(0)), ("Gun_Model", name("gun")), ("Fire_Sound", name("shot"))]);
    bank.set("Bullet", Value::Struct(bullet));
    let aim = [("Sensing_Radius", 60.0), ("Horiz_Spread", 180.0), ("Vert_Spread", 45.0)];
    aim.iter().for_each(|(label, value)| bank.set(label, Value::F32(*value)));
    Value::List(vec![bank])
}

impl Play {
    /// What can be seen of the race or the turret.
    pub fn ride(&self) -> MinigameView {
        view(&self.world, &self.content, &self.output).minigame.expect("a race or a turret goes on")
    }

    /// Makes some steps while the player steers like this. Gives back which scripts ran.
    pub fn steer(&mut self, steering: Vec2, steps: usize) -> Vec<(String, ObjectId)> {
        let mut runs = Vec::new();
        for _ in 0..steps {
            let input = StepInput { steering, ..StepInput::default() };
            step(&mut self.world, &self.content, &input, &mut self.output);
            runs.extend(self.runs());
        }
        runs
    }

    /// Makes some steps. Gives back which scripts ran.
    pub fn ride_on(&mut self, steps: usize) -> Vec<(String, ObjectId)> {
        self.steer(Vec2::ZERO, steps)
    }

    /// Presses a button for the next step. Gives back which scripts ran.
    pub fn press(&mut self, button: MinigameButton) -> Vec<(String, ObjectId)> {
        self.step_with(vec![Command::Minigame(button)])
    }
}
