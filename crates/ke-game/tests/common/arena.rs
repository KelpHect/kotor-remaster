//! Two sides and their weapons, for tests of fights.

use ke_formats::{Game, ResId, ResType, TwoDa};
use ke_frame::{Command, ObjectId, PlayerAction, StepInput};
use ke_game::ai::Senses;
use ke_game::faction::Factions;
use ke_game::object::Hook;
use ke_game::{combat, step};
use ke_rules::testing::table;

use super::goods::{PISTOL, STAFF, SWORD};
use super::{Play, nothing, ran, resref};

/// The places of weapons, by their numbers in scripts.
pub const RIGHT: i32 = 4;
pub const LEFT: i32 = 5;

/// How many steps a second has.
pub const SECOND: u32 = 60;

/// An area with the player's character, who has bare hands, and made-up tables. A blow lands after half a second.
pub struct Fight {
    pub play: Play,
    pub hero: ObjectId,
}

impl Fight {
    pub fn new(game: Game) -> Self {
        let mut play = Play::with_rules(game);
        let mut add = |name: &str, table: TwoDa| {
            play.content.insert(ResId::new(resref(name), ResType::TWO_DA), table);
        };
        add(
            "appearance",
            table(
                "label moverate modeltype sizecategory race perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk
0 Person PLAYER F 3 P_Person 0.35 0.4 0.25 1.6 50 5.4 1.7
1 Beast  PLAYER S 3 C_Beast  0.6  0.7 1    1   50 5.4 1.7",
            ),
        );
        add("creaturespeed", table("2daname walkrate runrate\n0 PLAYER 3.2 5.4"));
        // The rows are those of the attacks with bare hands, with a blade against another, against anything and with two.
        let attacks = [247, 248, 94, 95, 96, 97, 98, 122, 123, 204, 205].map(|row| {
            format!("\n{row} 500 {} {} {} {} {} {}", row + 200, row + 300, row + 400, row + 500, row + 600, row + 700)
        });
        add(
            "combatanimations",
            table(&format!("hit1 damage8 dodge8 parry8 damage2 dodge2 parry2{}", attacks.concat())),
        );
        // The pistol fires twice, the staff has no shots.
        add("weapondischarge", table("droid shots shot1 shot2 switchmask\n217 0 2 300 700 00\n231 0 2 300 700 01"));
        add("difficultyopt", table("multiplier\n0 0.5\n1 1\n2 1.5"));
        add("excitedduration", table("duration\n0 10000\n1 10000"));
        play.world.factions =
            Factions::read(&table("label hostile friendly\n0 Player 0 100\n1 Hostile 100 0\n2 Friendly 0 100"));
        for (template, base) in [("sword", SWORD), ("staff", STAFF), ("pistol", PISTOL)] {
            play.uti(template, base, &[]);
        }
        let hero = play.hero();
        let mut this = Self { play, hero };
        this.strengthen(hero);
        this
    }

    /// Gives somebody eyes and hit points for some rounds.
    pub fn strengthen(&mut self, id: ObjectId) {
        let object = self.play.object(id);
        (object.hit_points, object.max_hit_points) = (30, 30);
        object.creature_mut().expect("a creature").routine.senses = Senses::new(20.0, 20.0);
    }

    /// Puts a weapon into somebody's hand.
    pub fn arm(&mut self, id: ObjectId, weapon: &str, slot: i32) -> ObjectId {
        let item = self.play.give(id, weapon, 1);
        self.play.put_on(id, item, slot);
        item
    }

    /// An enemy, who does nothing by itself.
    pub fn foe(&mut self, tag: &str, x: f32) -> ObjectId {
        let foe = self.play.fighter(tag, x);
        self.strengthen(foe);
        self.play.object(foe).faction = 1;
        for (hook, script) in [(Hook::Attacked, "attacked"), (Hook::Death, "dies")] {
            self.play.script(script, nothing());
            self.play.hook(foe, hook, script);
        }
        foe
    }

    /// Lets everybody come to himself and look around once.
    pub fn settle(&mut self) {
        for _ in 0..5 * SECOND {
            self.play.step();
        }
    }

    /// Makes a step with a command of the player.
    pub fn command(&mut self, command: Command) {
        let input = StepInput { commands: vec![command], ..StepInput::default() };
        step(&mut self.play.world, &self.play.content, &input, &mut self.play.output);
    }

    pub fn attack(&mut self, target: ObjectId) {
        self.command(Command::Act { action: PlayerAction::Attack, target });
    }

    pub fn state(&self, id: ObjectId) -> &combat::State {
        &self.play.world.objects.get(id).expect("it is there").creature().expect("a creature").combat
    }

    /// Makes steps, and gives back when a script ran on an object, counted in steps from now.
    pub fn times(&mut self, steps: u32, script: &str, object: ObjectId) -> Vec<u32> {
        let mut times = Vec::new();
        for step in 1..=steps {
            let runs = self.play.step();
            times.extend(runs.iter().filter(|run| **run == ran(script, object)).map(|_| step));
        }
        times
    }
}
