//! Whole fights in the modules of the games. The scripts that come with them lead everybody but the player's character.

mod common;

use common::{begin, install, load};
use ke_frame::{Command, ObjectId, PlayerAction, StepInput};
use ke_game::ai::Senses;
use ke_game::object::{Object, ObjectType};
use ke_game::{Output, combat, step, view};
use ke_math::Vec3;
use ke_rules::testing::sheet;
use ke_rules::{ClassId, PowerId};

const SECOND: u32 = 60;

/// Puts the player's character beside some of the enemies in a module, one after the other, and lets it fight for a minute.
/// It has nothing but its hands, so the enemy is nearly dead already. No script may fail, nearly every enemy has to strike by
/// itself, and some have to fall.
fn fight(variable: &str, module: &str) {
    const FIGHTS: usize = 4;
    let install = install(variable);
    let content = load(&install, module);
    let mut quiet = begin(&content, module);
    let mut output = Output::default();
    for _ in 0..5 * SECOND {
        step(&mut quiet, &content, &StepInput::default(), &mut output);
        assert!(output.failed.is_empty(), "{module}: {:?}", output.failed);
    }
    let hero = quiet.party.leader();
    let is_foe = |other: &&Object| other.id() != hero && combat::hates(&quiet, other.id(), hero);
    let foes: Vec<ObjectId> =
        quiet.objects.of_type(ObjectType::Creature).filter(is_foe).map(Object::id).take(FIGHTS).collect();
    assert_eq!(foes.len(), FIGHTS, "{module} has too few enemies");

    let (mut attacked, mut fell) = (0, 0);
    for foe in foes {
        let mut world = quiet.clone();
        let object = world.objects.get_mut(foe).expect("it is there");
        (object.hit_points, object.max_hit_points) = (5, 5);
        let place = object.position();
        let object = world.objects.get_mut(hero).expect("the player's character");
        (object.hit_points, object.max_hit_points) = (5000, 5000);
        let creature = object.creature_mut().expect("a creature");
        (creature.sheet, creature.routine.senses) = (sheet(0, 10), Senses::new(20.0, 20.0));
        ke_game::trigger::jump(&mut world, hero, place + Vec3::new(3.0, 0.0, 0.0));
        for number in 0..60 * SECOND {
            let is_time = number % (5 * SECOND) == SECOND && !combat::is_out(&world, foe);
            let attack = Command::Act { action: PlayerAction::Attack, target: foe };
            let input = StepInput { commands: is_time.then_some(attack).into_iter().collect(), ..StepInput::default() };
            step(&mut world, &content, &input, &mut output);
            assert!(output.failed.is_empty(), "{module}, second {}: {:?}", number / SECOND, output.failed);
        }
        let hero = world.objects.get(hero).expect("the player's character");
        attacked += u32::from(hero.harm.attacker.is_valid());
        fell += u32::from(combat::is_out(&world, foe));
    }
    assert!(attacked >= 3 && fell >= 2, "{module}: {attacked} attacked by themselves, {fell} fell");
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_enemies_of_the_first_game_fight_by_themselves() {
    fight("KOTOR_INSTALL", "tar_m05aa");
    fight("KOTOR_INSTALL", "tat_m18aa");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_enemies_of_the_second_game_fight_by_themselves() {
    fight("KOTOR2_INSTALL", "102per");
    fight("KOTOR2_INSTALL", "231tel");
}

/// Lets the player's character beat an enemy of a module with nothing but the powers that the display offers for it, which
/// have to be more than one. All of them come from the script of the power, so that has to work as well.
fn win_by_force(variable: &str, module: &str) {
    let install = install(variable);
    let content = load(&install, module);
    let mut world = begin(&content, module);
    let mut output = Output::default();
    let hero = world.party.leader();
    let object = world.objects.get_mut(hero).expect("the player's character");
    (object.hit_points, object.max_hit_points) = (5000, 5000);
    let creature = object.creature_mut().expect("a creature");
    creature.sheet = sheet(3, 10);
    creature.sheet.classes[0].class = ClassId(4);
    // Shock, wound, fear and, for himself, a cure.
    creature.sheet.classes[0].powers = [43, 50, 16, 10].map(PowerId).to_vec();
    creature.routine.senses = Senses::new(20.0, 20.0);
    for _ in 0..5 * SECOND {
        step(&mut world, &content, &StepInput::default(), &mut output);
    }
    let is_foe = |other: &&Object| other.id() != hero && combat::hates(&world, other.id(), hero);
    let foe = world.objects.of_type(ObjectType::Creature).find(is_foe).expect("an enemy");
    let (foe, place) = (foe.id(), foe.position());
    ke_game::trigger::jump(&mut world, hero, place + Vec3::new(6.0, 0.0, 0.0));
    let mut chosen = Vec::new();
    for number in 0..120 * SECOND {
        let mut commands = vec![Command::SetTarget(foe)];
        let creature = world.objects.get_mut(hero).and_then(Object::creature_mut).expect("a creature");
        creature.force_points = 200;
        let playing = view(&world, &content, &output).playing;
        if number % (3 * SECOND) == SECOND
            && let Some(target) = playing.target.filter(|target| target.object == foe)
        {
            let able: Vec<_> = target.actions[1].iter().filter(|offer| offer.hindrance.is_none()).collect();
            assert!(able.len() > 1, "{module}: {:?}", target.actions[1]);
            let action = able[chosen.len() % able.len()].action;
            commands.push(Command::Act { action, target: foe });
            chosen.push(action);
        }
        step(&mut world, &content, &StepInput { commands, ..StepInput::default() }, &mut output);
        assert!(output.failed.is_empty(), "{module}: {:?}", output.failed);
        if combat::is_out(&world, foe) {
            let killer = world.objects.get(foe).map(|foe| foe.harm.hostile);
            assert_eq!(killer, Some(hero), "{module}: somebody else did it");
            println!("{module}: {} powers in {} seconds", chosen.len(), number / SECOND);
            return;
        }
    }
    panic!("{module}: the enemy has {:?} hit points", world.objects.get(foe).map(|foe| foe.hit_points));
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn powers_from_the_display_beat_an_enemy_of_the_first_game() {
    win_by_force("KOTOR_INSTALL", "tar_m05aa");
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn powers_from_the_display_beat_an_enemy_of_the_second_game() {
    win_by_force("KOTOR2_INSTALL", "231tel");
}
