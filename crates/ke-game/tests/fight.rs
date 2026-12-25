//! Rounds, attacks and who fights whom.

mod common;

use common::goods::{PISTOL, STAFF, SWORD, fields};
use common::{Code, Play, nothing, ran, resref};
use ke_formats::gff::Value;
use ke_formats::{Game, ResId, ResType, TwoDa};
use ke_frame::{ActionView, Alert, Command, FightNews, Notice, ObjectId, PlayerAction, StepInput};
use ke_game::ai::Senses;
use ke_game::animation::Animation;
use ke_game::combat::{self, Role};
use ke_game::effect::State;
use ke_game::faction::Factions;
use ke_game::object::{Hook, Kind, by_rules};
use ke_game::{step, view};
use ke_rules::testing::table;
use ke_rules::{Abilities, FeatId, Skill};
use ke_script::Action;

/// The places of weapons, by their numbers in scripts.
const RIGHT: i32 = 4;
const LEFT: i32 = 5;

/// How many steps a second has.
const SECOND: u32 = 60;

/// An area with the player's character, who has bare hands, and made-up tables. A blow lands after half a second.
struct Fight {
    play: Play,
    hero: ObjectId,
}

impl Fight {
    fn new(game: Game) -> Self {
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
    fn strengthen(&mut self, id: ObjectId) {
        let object = self.play.object(id);
        (object.hit_points, object.max_hit_points) = (30, 30);
        object.creature_mut().expect("a creature").routine.senses = Senses::new(20.0, 20.0);
    }

    /// Puts a weapon into somebody's hand.
    fn arm(&mut self, id: ObjectId, weapon: &str, slot: i32) -> ObjectId {
        let item = self.play.give(id, weapon, 1);
        self.play.put_on(id, item, slot);
        item
    }

    /// An enemy, who does nothing by itself.
    fn foe(&mut self, tag: &str, x: f32) -> ObjectId {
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
    fn settle(&mut self) {
        for _ in 0..5 * SECOND {
            self.play.step();
        }
    }

    /// Makes a step with a command of the player.
    fn command(&mut self, command: Command) {
        let input = StepInput { commands: vec![command], ..StepInput::default() };
        step(&mut self.play.world, &self.play.content, &input, &mut self.play.output);
    }

    fn attack(&mut self, target: ObjectId) {
        self.command(Command::Act { action: PlayerAction::Attack, target });
    }

    fn state(&self, id: ObjectId) -> &combat::State {
        &self.play.world.objects.get(id).expect("it is there").creature().expect("a creature").combat
    }

    /// Makes steps, and gives back when a script ran on an object, counted in steps from now.
    fn times(&mut self, steps: u32, script: &str, object: ObjectId) -> Vec<u32> {
        let mut times = Vec::new();
        for step in 1..=steps {
            let runs = self.play.step();
            times.extend(runs.iter().filter(|run| **run == ran(script, object)).map(|_| step));
        }
        times
    }
}

#[test]
fn the_players_character_strikes_every_three_seconds_until_told_otherwise() {
    let mut fight = Fight::new(Game::K1);
    let foe = fight.foe("foe", 2.2);
    fight.settle();
    fight.attack(foe);
    assert_eq!(fight.state(fight.hero).targets.attacked, foe);
    assert_eq!(fight.times(9 * SECOND, "attacked", foe), [31, 211, 391], "half a second into each round");
    fight.command(Command::Disengage);
    let later = fight.times(9 * SECOND, "attacked", foe);
    assert_eq!(later, [], "nothing more was ordered");
}

#[test]
fn two_who_fight_each_other_take_turns() {
    let mut fight = Fight::new(Game::K1);
    let foe = fight.foe("foe", 2.2);
    let hero = fight.hero;
    // Whoever is attacked strikes back in every round.
    let back = Code::new().int(0).object(0).call(Action::GetLastAttacker).call(Action::ActionAttack).end();
    fight.play.script("back", back);
    fight.play.hook(foe, Hook::EndRound, "back");
    fight.play.hook(foe, Hook::Attacked, "back");
    fight.play.script("felt", nothing());
    fight.play.hook(hero, Hook::Attacked, "felt");
    fight.settle();
    fight.attack(foe);
    let duel = |fight: &Fight, id| fight.state(id).round.duel().map(|duel| (duel.partner, duel.role));
    assert_eq!(duel(&fight, hero), Some((foe, Role::First)));
    assert_eq!(duel(&fight, foe), Some((hero, Role::Second)));
    let mut blows = Vec::new();
    for step in 1..=9 * SECOND {
        let runs = fight.play.step();
        for (script, object) in runs {
            match script.as_str() {
                "back" if object == foe => blows.push(("hero", step)),
                "felt" => blows.push(("foe", step)),
                _ => {}
            }
        }
    }
    // The enemy's script also runs when its round is over, at 180 steps.
    assert_eq!(blows[..5], [("hero", 31), ("foe", 121), ("hero", 180), ("hero", 211), ("foe", 301)]);
}

#[test]
fn friends_near_by_stand_ready_until_eight_quiet_seconds_are_over() {
    let mut fight = Fight::new(Game::K1);
    let foe = fight.foe("foe", 2.2);
    let (near, far) = (fight.foe("near", 12.0), fight.foe("far", 40.0));
    let stranger = fight.foe("stranger", 3.0);
    fight.play.object(stranger).faction = 2;
    fight.settle();
    fight.attack(foe);
    let alert = |fight: &Fight, id| fight.state(id).alert.map(|alert| alert.is_involved);
    assert_eq!([foe, near].map(|id| alert(&fight, id)), [None, None], "nobody has seen a blow yet");
    fight.times(31, "attacked", foe);
    let alerts = [fight.hero, foe, near, far, stranger].map(|id| alert(&fight, id));
    assert_eq!(alerts, [Some(false), Some(true), Some(false), None, None], "only the one attacked is involved");
    fight.command(Command::Disengage);
    let calm = (1..=900).find(|_| {
        fight.play.step();
        !fight.state(near).is_alert()
    });
    // 480 turns and the one that notices it. Two have passed already: that of the blow and that of the command.
    assert_eq!(calm, Some(479));
    assert!(!fight.state(foe).is_alert());
}

#[test]
fn the_character_turns_to_the_next_enemy_in_reach_when_one_falls() {
    let mut fight = Fight::new(Game::K1);
    let (first, second) = (fight.foe("first", 2.2), fight.foe("second", -2.2));
    let distant = fight.foe("distant", 9.0);
    fight.settle();
    fight.attack(first);
    fight.play.act(|ctx| combat::kill(ctx, first, ObjectId::INVALID));
    fight.times(4 * SECOND, "", first);
    assert_eq!(fight.state(fight.hero).targets.attacked, second);
    fight.play.act(|ctx| combat::kill(ctx, second, ObjectId::INVALID));
    fight.times(4 * SECOND, "", first);
    assert_eq!(fight.state(fight.hero).targets.attacked, ObjectId::INVALID, "nobody walks off by himself");
    assert_eq!(fight.times(3 * SECOND, "attacked", distant), []);
}

#[test]
fn a_script_can_write_down_an_attack() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 2.2), fight.hero);
    let assault = |result, damage| {
        let script = combat::Scripted { clip: 248, result, damage };
        combat::Assault { script: Some(script), ..combat::Assault::on(foe) }
    };
    let points = |fight: &Fight| fight.play.world.objects.get(foe).expect("it is there").hit_points;
    fight.settle();
    fight.play.act(|ctx| combat::order_attack(ctx, hero, assault(1, 7)));
    assert_eq!(fight.times(2 * SECOND, "attacked", foe), [32], "it begins with the next step");
    assert_eq!(points(&fight), 23);
    // The round of such an attack is over without a word: the character doesn't go on by itself.
    assert_eq!(fight.times(4 * SECOND, "attacked", foe), []);
    fight.play.act(|ctx| combat::order_attack(ctx, hero, assault(4, 7)));
    assert_eq!(fight.times(2 * SECOND, "attacked", foe), [32]);
    assert_eq!(points(&fight), 23, "a miss does nothing, whatever the script says");
}

#[test]
fn nobody_attacks_a_friend_or_somebody_who_has_given_up() {
    let mut fight = Fight::new(Game::K1);
    let (foe, friend) = (fight.foe("foe", 2.2), fight.foe("friend", -2.2));
    fight.play.object(friend).faction = 2;
    fight.settle();
    fight.attack(friend);
    assert_eq!(fight.times(3 * SECOND, "attacked", friend), []);
    fight.attack(foe);
    assert_eq!(fight.times(SECOND, "attacked", foe), [31]);
    let gives_up = Code::new().call(Action::SurrenderToEnemies).end();
    fight.play.script("gives_up", gives_up);
    fight.command(Command::RunScript { script: resref("gives_up"), object: foe });
    assert_eq!(fight.play.world.objects.get(foe).map(|foe| foe.faction), Some(5));
    let is_alert = |id| fight.state(id).is_alert();
    assert!(!is_alert(foe) && !is_alert(fight.hero));
    assert_eq!(fight.times(5 * SECOND, "attacked", foe), []);
}

#[test]
fn the_list_has_four_places_and_gives_the_last_one_back() {
    let mut fight = Fight::new(Game::K1);
    let foe = fight.foe("foe", 2.2);
    fight.settle();
    for _ in 0..7 {
        fight.attack(foe);
    }
    let hero = fight.hero;
    assert_eq!(fight.state(hero).list().len(), 4, "the first attack has begun already");
    fight.command(Command::TakeBackAction);
    assert_eq!(fight.state(hero).list().len(), 3);
    for _ in 0..3 {
        fight.command(Command::TakeBackAction);
    }
    assert_ne!(fight.play.world.objects.get(hero).expect("it is there").tasks.waiting().len(), 0);
    fight.command(Command::TakeBackAction);
    assert_eq!(fight.play.world.objects.get(hero).expect("it is there").tasks.waiting().len(), 0);
}

#[test]
fn a_power_takes_the_turn_of_both() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 2.2), fight.hero);
    fight.settle();
    fight.play.act(|ctx| {
        assert!(combat::begin_deed(ctx, hero, foe, None, 2000, false));
        assert!(!combat::begin_deed(ctx, hero, foe, None, 2000, false), "one deed is enough for a round");
    });
    let steps = |fight: &mut Fight, id| {
        (1..=900).find(|_| {
            fight.play.step();
            !fight.state(id).round.is_held()
        })
    };
    assert_eq!(steps(&mut fight, foe), Some(120), "two seconds");
    fight.play.step();
    assert!(!fight.state(hero).round.is_held() && fight.state(hero).round.is_running());
}

#[test]
fn two_blades_against_each_other_have_clips_that_fit() {
    let mut fight = Fight::new(Game::K1);
    // Such clips are made for 0.7 metres between the bodies.
    let (foe, hero) = (fight.foe("foe", 1.6), fight.hero);
    let sword = fight.arm(hero, "sword", RIGHT);
    fight.arm(foe, "sword", RIGHT);
    fight.settle();
    let mut last = 0;
    let mut answers = [0; 3];
    for _ in 0..40 {
        fight.attack(foe);
        let shown = |id| fight.play.world.objects.get(id).map(|object| object.animation.wanted());
        let (Some(Animation(attack)), Some(Animation(answer))) = (shown(hero), shown(foe)) else { panic!("both move") };
        assert!((94..=98).contains(&attack), "a duel has five attacks, but this is {attack}");
        assert_ne!(attack, last, "never the same one twice");
        let kind = (answer - attack) / 100;
        assert!((5..=7).contains(&kind) && answer == attack + kind * 100, "{answer} doesn't fit {attack}");
        answers[usize::from(kind) - 5] += 1;
        last = attack;
        fight.times(SECOND, "", foe);
        fight.command(Command::Disengage);
        fight.play.object(foe).hit_points = 30;
        fight.times(2 * SECOND, "", foe);
    }
    assert!(answers[0] > 5 && answers[1] > 5 && answers[2] == 0, "some hit, some miss, no bolt to stop: {answers:?}");
    assert_eq!(fight.state(hero).weapon, sword);
}

#[test]
fn a_second_weapon_strikes_once_more() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 2.2), fight.hero);
    fight.arm(hero, "sword", RIGHT);
    let left = fight.arm(hero, "sword", LEFT);
    fight.settle();
    fight.attack(foe);
    assert_eq!(fight.times(3 * SECOND - 1, "attacked", foe), [31, 32], "the tables only time the first blow");
    assert_eq!(fight.state(hero).weapon, left);
}

#[test]
fn bolts_take_their_time_to_the_target() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 21.0), fight.hero);
    fight.arm(hero, "pistol", RIGHT);
    fight.settle();
    let mut hits = 0;
    for _ in 0..20 {
        fight.attack(foe);
        let (mut shot, mut hurt) = (None, None);
        for step in 1..3 * SECOND {
            if fight.play.step().contains(&ran("attacked", foe)) {
                assert_eq!(shot.replace(step), None, "one of the two bolts is only for the eye");
            }
            if fight.play.object(foe).hit_points < 30 {
                hurt.get_or_insert(step);
                fight.play.object(foe).hit_points = 30;
            }
        }
        let shot = shot.expect("one of the bolts counts");
        assert!([19, 43].contains(&shot), "the bolts leave after 0.3 and 0.7 seconds, but it was step {shot}");
        if let Some(hurt) = hurt {
            assert_eq!(hurt - shot, 30, "21 metres take half a second");
            hits += 1;
        }
        fight.command(Command::Disengage);
        fight.play.step();
    }
    assert!((3..20).contains(&hits), "{hits} of 20 have hit");
}

#[test]
fn whoever_attacks_from_afar_runs_there_first() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 10.0), fight.hero);
    fight.settle();
    fight.attack(foe);
    let place = |fight: &Fight, id| fight.play.world.objects.get(id).expect("it is there").position().x;
    // 7.9 metres at 5.4 metres a second, a little slower at both ends, and then half a second for the blow.
    let blows = fight.times(3 * SECOND, "attacked", foe);
    assert_eq!(blows.len(), 1);
    assert!((110..150).contains(&blows[0]), "the first blow lands after {} steps", blows[0]);
    let gap = place(&fight, foe) - place(&fight, hero);
    assert!((2.0..=2.6).contains(&gap), "near enough for the clips: {gap} metres");

    // Strangers keep the distance that their clips are made for.
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 1.0), fight.hero);
    fight.settle();
    fight.play.act(|ctx| combat::order_attack(ctx, foe, combat::Assault::on(hero)));
    fight.times(2 * SECOND, "", foe);
    let gap = place(&fight, foe) - place(&fight, hero);
    assert!((2.05..=2.2).contains(&gap), "it has stepped back to {gap} metres");
}

/// The hero has stopped, but the fight isn't over for him yet.
#[test]
fn whoever_fights_takes_a_chance_with_a_lock() {
    let mut fight = Fight::new(Game::K1);
    fight.play.texts(&[(329, "Security"), (1392, "Success"), (1408, "<CUSTOM2> <CUSTOM4>")]);
    let (hero, foe) = (fight.hero, fight.foe("foe", 2.2));
    let door = fight.play.place(Kind::Door(Box::default()), "door", 0.5);
    let sheet = &mut fight.play.object(hero).creature_mut().expect("a creature").sheet;
    sheet.skills.set(Skill::Security, 1);
    fight.settle();
    fight.attack(foe);
    fight.times(31, "attacked", foe);
    fight.command(Command::Disengage);
    let pick = Code::new().int(0).string("door").call(Action::GetObjectByTag).call(Action::ActionUnlockObject);
    fight.play.script("pick", pick.end());
    let rolls: Vec<String> = (0..4)
        .map(|_| {
            fight.play.object(door).lock_mut().expect("a lock").locked = true;
            fight.command(Command::RunScript { script: resref("pick"), object: hero });
            fight.times(100, "", door);
            fight.play.world.messages.view().pop().expect("a line").text
        })
        .collect();
    assert!(fight.state(hero).is_alert());
    assert!(rolls.iter().all(|line| line.starts_with("Success ")), "{rolls:?}");
    assert!(rolls.iter().any(|line| line != "Success 20"), "{rolls:?}");
}

#[test]
fn the_display_shows_what_the_leader_does_and_will_do() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 2.2), fight.hero);
    fight.arm(hero, "sword", RIGHT);
    fight.settle();
    let shown = |fight: &Fight| view(&fight.play.world, &fight.play.content, &fight.play.output).playing.fight;
    assert_eq!(shown(&fight), None, "the weapon is put away");
    let offers = combat::offers(&fight.play.world, &fight.play.content, foe);
    assert_eq!(
        offers.map(|slot| slot.iter().map(|offer| offer.action).collect::<Vec<_>>()),
        [vec![PlayerAction::Attack], vec![], vec![]]
    );
    fight.attack(foe);
    fight.attack(foe);
    let attack = resref("i_attack");
    let now = shown(&fight).expect("it fights");
    assert_eq!((now.queue, now.is_acting, now.news), (vec![attack; 2], true, FightNews::Engaged));
    // The round ends, the character goes on by itself, and the player may want to pause there.
    let alert = (1..=200).find(|_| {
        fight.play.step();
        fight.play.output.notices.contains(&Notice::Alert(Alert::RoundOver))
    });
    assert_eq!(alert, Some(179));
    fight.command(Command::Disengage);
    assert_eq!(shown(&fight), None);
    assert_eq!(combat::offers(&fight.play.world, &fight.play.content, hero), <[Vec<ActionView>; 3]>::default());
}

#[test]
fn a_critical_strike_stuns_and_costs_defence() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 2.2), fight.hero);
    fight.arm(hero, "sword", RIGHT);
    let sheet = &mut fight.play.object(hero).creature_mut().expect("a creature").sheet;
    sheet.feats.push(FeatId::CRITICAL_STRIKE);
    // The stronger he is, the harder it is to resist: here the target needs 13.
    sheet.abilities = Abilities::new([30, 10, 10, 10, 10, 10]);
    fight.settle();
    let defence = |fight: &Fight| {
        by_rules(&fight.play.world, &fight.play.content, hero, |hero| hero.defence().total()).expect("there are rules")
    };
    let before = defence(&fight);
    let mut stunned = 0;
    for round in 0..20 {
        fight.command(Command::Act { action: PlayerAction::Feat(FeatId::CRITICAL_STRIKE.0), target: foe });
        assert_eq!(defence(&fight), before - 5, "round {round}");
        fight.times(SECOND, "", foe);
        let state = fight.play.object(foe).creature().expect("a creature").condition.state;
        stunned += u32::from(state == Some(State::Stunned));
        fight.command(Command::Disengage);
        fight.play.object(foe).hit_points = 30;
        fight.times(7 * SECOND, "", foe);
        assert_eq!(defence(&fight), before, "the cost is for three seconds");
        assert_eq!(
            fight.play.object(foe).creature().expect("a creature").condition.state,
            None,
            "six seconds are over"
        );
    }
    assert!((3..18).contains(&stunned), "{stunned} of 20 attacks have stunned");
    assert_eq!(fight.state(hero).last_deed.feat, Some(FeatId::CRITICAL_STRIKE));
}

#[test]
fn a_weapon_can_do_more_than_hurt() {
    let mut fight = Fight::new(Game::K1);
    let (foe, hero) = (fight.foe("foe", 2.2), fight.hero);
    // Whoever is hit falls asleep for two rounds, one time in four, if he fails a saving throw against 14.
    let sleep = fields(&[
        ("PropertyName", Value::U16(32)),
        ("Subtype", Value::U16(0)),
        ("CostTable", Value::U8(25)),
        ("CostValue", Value::U16(1)),
        ("Param1", Value::U8(0)),
        ("Param1Value", Value::U8(0)),
    ]);
    fight.play.uti("dreamer", SWORD, &[("PropertiesList", Value::List(vec![sleep]))]);
    fight.arm(hero, "dreamer", RIGHT);
    fight.settle();
    fight.attack(foe);
    let slept = (0..200 * SECOND).any(|_| {
        fight.play.step();
        fight.play.object(foe).hit_points = 30;
        fight.play.object(foe).creature().expect("a creature").condition.state == Some(State::Asleep)
    });
    assert!(slept, "nobody fell asleep in three minutes");
    fight.command(Command::Disengage);
    let awake = (1..1000).find(|_| {
        fight.play.step();
        fight.play.object(foe).creature().expect("a creature").condition.state.is_none()
    });
    assert_eq!(awake, Some(720), "twelve seconds after the step in which it fell asleep");

    // Whoever is asleep and has no more than four levels dies of the next blow.
    fight.play.act(|ctx| combat::order_attack(ctx, hero, combat::Assault::on(foe)));
    while fight.play.object(foe).creature().expect("a creature").condition.state.is_none() {
        fight.play.step();
        fight.play.object(foe).hit_points = 30;
    }
    fight.play.object(foe).hit_points = 1000;
    fight.times(6 * SECOND, "", foe);
    assert!(fight.play.world.is_dead(foe) || !fight.play.world.objects.contains(foe));
}
