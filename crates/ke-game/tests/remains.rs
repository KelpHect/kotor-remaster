//! How objects go, and what is still to be seen of them.

mod common;

use common::{Code, Play, nothing, ran};
use ke_formats::Game;
use ke_frame::ObjectId;
use ke_game::combat::kill;
use ke_game::door::Leaf;
use ke_game::module::Passage;
use ke_game::object::{Hook, Kind, Object};
use ke_script::Action;

/// The first kind of creature fades half a second after its death, the second stays, and the third is a beast that one
/// searches itself.
fn play() -> Play {
    let mut play = Play::new(Game::K1);
    play.table(
        "appearance",
        "2DA V2.0\n\ndestroyobjectdelay fadedelayondeath body_bag\n0 0.5 500 0\n1 0.5 **** 0\n2 0.5 **** 1\n",
    );
    play.table("bodybag", "2DA V2.0\n\ncorpse\n0 0\n1 1\n");
    play
}

fn creature(play: &mut Play, tag: &str, appearance: i32) -> ObjectId {
    let id = play.creature(tag, 1.0);
    play.object(id).creature_mut().expect("a creature").appearance = appearance;
    id
}

/// What is still to be seen of those that are gone.
fn seen(play: &Play) -> Vec<(String, f32)> {
    let ghosts = play.world.ghosts.visible(play.world.clock.now());
    ghosts.map(|(object, alpha)| (object.tag().to_string(), alpha)).collect()
}

fn wait(play: &mut Play, millis: u64) {
    // Not by the clock, which stands still while the player looks into a box.
    for _ in 0..millis * 60 / 1000 {
        play.step();
    }
}

fn destroy(seconds: f32, no_fade: i32, fade_after: f32) -> Code {
    let code = Code::new().int(0).float(fade_after).int(no_fade).float(seconds);
    code.object(0).call(Action::DestroyObject)
}

#[test]
fn a_script_lets_an_object_fade_or_takes_it_away_at_once() {
    let mut play = play();
    let (slow, sudden) = (creature(&mut play, "slow", 1), creature(&mut play, "sudden", 1));
    play.printed(slow, destroy(0.0, 0, 1.0));
    play.printed(sudden, destroy(0.0, 1, 1.0));
    wait(&mut play, 100);
    assert!(!play.world.objects.contains(slow) && !play.world.objects.contains(sudden));
    assert_eq!(seen(&play), [("slow".into(), 1.0)]);
    wait(&mut play, 1800);
    assert!((0.4..0.7).contains(&seen(&play)[0].1), "it fades in two seconds: {:?}", seen(&play));
    wait(&mut play, 1300);
    assert_eq!(seen(&play), []);
}

#[test]
fn bodies_stay_until_there_are_four_unless_their_kind_fades() {
    let mut play = play();
    let dying = [("a", 1), ("b", 1), ("fading", 0), ("beast", 2), ("c", 1), ("d", 1)];
    let ids = dying.map(|(tag, appearance)| {
        let id = creature(&mut play, tag, appearance);
        play.act(|ctx| kill(ctx, id, ObjectId::INVALID));
        wait(&mut play, 100);
        id
    });
    wait(&mut play, 500);
    let whole = |play: &Play| seen(play).into_iter().map(|(tag, _)| tag).collect::<Vec<_>>().join(" ");
    assert_eq!(whole(&play), "a b fading beast c d");
    assert_eq!(ids.map(|id| play.world.ghosts.lies(id)), [false, true, false, true, true, true]);
    wait(&mut play, 3000);
    assert_eq!(whole(&play), "b beast c d", "the first body had to go, and the beast doesn't count");
}

#[test]
fn a_creature_that_a_script_made_indestructible_lies_there_as_it_is() {
    let mut play = play();
    let id = creature(&mut play, "body", 1);
    let stay = Code::new().int(1).int(0).int(0).call(Action::SetIsDestroyable);
    play.printed(id, stay);
    play.act(|ctx| kill(ctx, id, ObjectId::INVALID));
    play.printed(id, destroy(0.0, 0, 0.0));
    wait(&mut play, 1000);
    assert!(play.world.objects.contains(id) && play.world.is_dead(id));
}

#[test]
fn a_broken_door_that_leads_somewhere_leaves_an_open_hole_on_both_sides() {
    let mut play = play();
    let mut door = |tag: &str, behind: Option<&str>| {
        let id = play.place(Kind::Door(Box::default()), tag, 1.0);
        let passage = behind.map(|tag| Passage { target: tag.into(), ..Passage::default() });
        play.object(id).door_mut().expect("a door").passage = passage;
        id
    };
    let (left, right, single) = (door("left", Some("right")), door("right", Some("left")), door("single", None));
    play.script("broken", nothing());
    for id in [left, right, single] {
        play.hook(id, Hook::Death, "broken");
    }
    for id in [left, single] {
        play.act(|ctx| kill(ctx, id, ObjectId::INVALID));
    }
    assert_eq!(play.step(), [ran("broken", right), ran("broken", left), ran("broken", single)]);
    let leaf = |play: &Play, id: ObjectId| play.world.objects.get(id).and_then(Object::door).map(|door| door.goal());
    assert_eq!(leaf(&play, single), Some(Leaf::Destroyed));
    wait(&mut play, 2100);
    assert_eq!([left, right, single].map(|id| leaf(&play, id)), [Some(Leaf::Destroyed), Some(Leaf::Destroyed), None]);
}
