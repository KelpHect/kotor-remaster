//! Whole fights in the modules of the games. The scripts that come with them lead everybody but the player's character.

mod common;

use common::{begin, install, load};
use ke_frame::{Command, ObjectId, PlayerAction, StepInput};
use ke_game::ai::Senses;
use ke_game::object::{Object, ObjectType};
use ke_game::{Output, combat, step};
use ke_math::Vec3;

const SECOND: u32 = 60;

/// Puts the player's character beside some of the enemies in a module, one after the other, and lets it fight for a minute.
/// It has just begun to play, so the enemy is nearly dead already. No script may fail, nearly every enemy has to strike by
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
        object.creature_mut().expect("a creature").routine.senses = Senses::new(20.0, 20.0);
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
