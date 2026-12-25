//! What bodies do: which clips play for what the rules want, one after the other.

mod common;

use std::sync::Arc;

use common::{Code, Play, resref};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::model::{Clip, ClipList, Event};
use ke_formats::{Game, Lyt, LytModel, ResId, ResRef, ResType, TwoDa, WalkBox, WalkBoxContent, WalkFace, Walkmesh};
use ke_frame::{
    Command, EffectLook, EffectTarget, Follow, Footstep, Look, Motion, ObjectId, Place, SoundChange, SoundEvent,
};
use ke_game::animation::{self, Ambient, Animation};
use ke_game::combat::kill;
use ke_game::event::{Event as Happening, What};
use ke_game::object::{Creature, Kind};
use ke_game::placeable::{Placeable, Pose};
use ke_game::trap::Trap;
use ke_game::trigger::{Trigger, jump, walk};
use ke_game::{World, snapshot, step};
use ke_math::Vec3;
use ke_script::Action;

/// The clips that the tests need: row, name, and s(tationary), p(ause), w(alking), r(unning), l(ooping), o(nce), t(op),
/// h(ides items), d(ialogue).
const ROWS: [(usize, &str, &str); 49] = [
    (0, "walk", "w"),
    (1, "walkinj", "w"),
    (2, "run", "r"),
    (5, "stealth", "w"),
    (6, "pause1", "spl"),
    (8, "pauseinj", "spl"),
    (10, "hturnr", "so"),
    (11, "hturnl", "so"),
    (12, "pausesh", "spo"),
    (13, "pausebrd", "spo"),
    (15, "pausepsn", "spl"),
    (18, "listen", "sl"),
    (20, "sitdown", "so"),
    (23, "kneel", "so"),
    (24, "meditate", "sl"),
    (25, "tlknorm", "sl"),
    (31, "greeting", "so"),
    (38, "equip", "so"),
    (47, "unlockdr", "soh"),
    (75, "whirlwind", "sl"),
    (76, "sleep", "sl"),
    (79, "prone", "sl"),
    (80, "die", "so"),
    (81, "dead", "sl"),
    (85, "g1y1", "sod"),
    (86, "g1z1", "so"),
    (249, "g8r1", "sl"),
    (253, "cwalk", "w"),
    (256, "cpause1", "spl"),
    (274, "cdie", "so"),
    (275, "cdead", "sl"),
    (304, "default", "spl"),
    (307, "dead", "sl"),
    (308, "on", "sl"),
    (310, "open", "sl"),
    (311, "close", "sl"),
    (312, "close2open", "so"),
    (313, "open2close", "so"),
    (331, "opened1", "sl"),
    (333, "closed", "sl"),
    (334, "opening1", "so"),
    (336, "closing1", "so"),
    (347, "default", "sl"),
    (350, "detect", "sl"),
    (355, "fblock", "sot"),
    (357, "pause2", "spo"),
    (367, "turnleft", "so"),
    (368, "turnright", "so"),
    (381, "getupdead", "so"),
];

fn table(play: &mut Play, name: &str, text: &str) {
    let table = TwoDa::read(text.as_bytes()).expect("a table");
    play.content.insert(ResId::new(resref(name), ResType::TWO_DA), table);
}

/// A person, a beast, a door and a box, whose clips are as many seconds long as given here.
fn world(game: Game) -> Play {
    let mut play = Play::new(game);
    let mut text =
        "2DA V2.0\n\nname stationary pause walking running looping fireforget overlay hideequippeditems dialog\n"
            .to_owned();
    for row in 0..=400 {
        let (name, flags) =
            ROWS.iter().find(|(at, ..)| *at == row).map_or(("****", ""), |(_, name, flags)| (name, flags));
        let cells = "spwrlothd".chars().map(|flag| if flags.contains(flag) { " 1" } else { " 0" });
        text += &format!("{row} {name}{}\n", cells.collect::<String>());
    }
    table(&mut play, "animations", &text);
    let looks = "modeltype race modela normalhead driveanimwalk driveanimrun disableinjuredanim destroyobjectdelay \
                 moverate perspace creperspace height driveaccl drivemaxspeed headtrack head_arc_h head_arc_v hitradius footsteptype soundapptype \
                 groundtilt deathvfx cameraspace cameraheightoffset";
    let rows = "0 F p_man **** **** 1.6 5.4 0 0.5 FAST 0.35 0.4 1.6 50 5.4 1 30 15 0.25 1 1 0 **** 0.5 0.1\n\
                1 S c_beast **** **** 2 6 1 0.5 SLOW 0.35 0.4 1.6 50 5.4 0 30 15 0.25 2 0 1 4034 1.5 ****\n";
    table(&mut play, "footstepsounds", "2DA V2.0\n\nrolling pitchoffset\n0 **** 0\n1 **** 0\n2 wheels 0.25\n");
    table(&mut play, "appearancesndset", "2DA V2.0\n\nfalldirt fallhard\n0 **** ****\n1 fall_dirt fall_hard\n");
    let swings = "2DA V2.0\n\nswingshort0 swingshort1 swingshort2 pitchoffset\n0 swing swing swing 0.1\n";
    table(&mut play, "weaponsounds", swings);
    table(&mut play, "creaturespeed", "2DA V2.0\n\n2daname walkrate runrate\n0 FAST 1.6 5.4\n1 SLOW 1 1.5\n");
    table(&mut play, "appearance", &format!("2DA V2.0\n\n{looks}\n{rows}"));
    table(&mut play, "genericdoors", "2DA V2.0\n\nmodelname\n0 door_a\n");
    table(&mut play, "traps", "2DA V2.0\n\nmodel\n0 v_mine\n");
    table(&mut play, "placeables", "2DA V2.0\n\nmodelname hostile\n0 plc_box 0\n");
    let talk = "2DA V2.0\n\nlooping fireforget dialog overlay\n";
    let talks = (0..=40).map(|row| format!("{row} {}\n", if row == 38 { "1 0 1 1" } else { "0 0 0 0" }));
    table(&mut play, "dialoganimations", &format!("{talk}{}", talks.collect::<String>()));

    let mut clips = |model: &str, supermodel: Option<&str>, clips: &[(&str, f32)]| {
        let clip = |(name, length): &(&str, f32)| Clip {
            name: (*name).into(),
            length: *length,
            transition: 0.25,
            events: match *name {
                "opening1" => vec![Event { time: 0.75, name: "Door".into() }],
                "walk" => [0.25, 0.75].map(|time| Event { time, name: "snd_Footstep".into() }).to_vec(),
                "die" => vec![Event { time: 1.0, name: "snd_hitground".into() }],
                "greeting" => vec![Event { time: 0.5, name: "SwingShort".into() }],
                _ => Vec::new(),
            },
        };
        let list = ClipList { supermodel: supermodel.map(resref), clips: clips.iter().map(clip).collect() };
        play.content.insert_clips(resref(model), list);
    };
    clips("p_man", Some("s_man"), &[]);
    let man = [
        ("pause1", 3.0),
        ("pauseinj", 3.0),
        ("walk", 1.0),
        ("walkinj", 2.0),
        ("stealth", 1.0),
        ("run", 0.5),
        ("tlknorm", 4.0),
        ("listen", 4.0),
        ("greeting", 2.0),
        ("equip", 1.0),
        ("hturnl", 1.0),
        ("hturnr", 1.0),
        ("pausesh", 1.0),
        ("pausebrd", 1.0),
        ("pause2", 1.0),
        ("turnleft", 0.5),
        ("turnright", 0.5),
        ("pausepsn", 2.0),
        ("kneel", 1.5),
        ("meditate", 2.0),
        ("sleep", 2.0),
        ("prone", 0.0),
        ("die", 2.0),
        ("dead", 0.0),
        ("getupdead", 3.0),
        ("g1y1", 0.5),
        ("g1z1", 1.0),
        ("g8r1", 1.0),
        ("fblock", 1.0),
        ("unlockdr", 1.5),
        ("cut002w", 1.0),
    ];
    clips("s_man", None, &man);
    clips("c_beast", None, &[("cpause1", 2.0), ("cwalk", 1.0), ("cdie", 1.0), ("cdead", 0.0)]);
    clips("door_a", None, &[("closed", 0.0), ("opened1", 0.0), ("opening1", 1.5), ("closing1", 1.0)]);
    clips("v_mine", None, &[("default", 0.0), ("detect", 1.0)]);
    clips("plc_box", None, &[("default", 0.0), ("open", 0.0), ("close", 0.0), ("close2open", 0.5), ("on", 1.0)]);
    play
}

impl Play {
    fn man(&mut self) -> ObjectId {
        let id = self.creature("man", 7.0);
        let object = self.world.objects.get_mut(id).expect("it is there");
        (object.hit_points, object.max_hit_points) = (10, 10);
        id
    }

    fn set(&mut self, id: ObjectId, animation: Animation) {
        animation::set(&mut self.world, &self.content, id, animation, 1.0);
    }

    fn steps(&mut self, count: u32) {
        (0..count).for_each(|_| drop(self.step()));
    }

    /// What moves the model after the last step.
    fn motions(&self, id: ObjectId) -> Vec<Motion> {
        let picture = snapshot(&self.world, &self.content);
        let instance = picture.instances.into_iter().find(|instance| instance.object == id);
        instance.expect("it is in the picture").motions
    }

    /// The clips that go on, by their names.
    fn clips(&self, id: ObjectId) -> Vec<String> {
        let now = self.world.clock.step();
        let goes_on = |motion: &Motion| motion.cut.is_none_or(|step| step > now) && motion.fade.is_none();
        self.motions(id).iter().filter(|motion| goes_on(motion)).map(|motion| motion.clip.to_string()).collect()
    }

    /// Makes steps, and lists the clip that moves the whole body every time it changes, with the step.
    fn course(&mut self, id: ObjectId, count: u32) -> Vec<(u32, String)> {
        let mut course: Vec<(u32, String)> = Vec::new();
        for step in 1..=count {
            self.step();
            let clip = self.clips(id).remove(0);
            if course.last().is_none_or(|(_, last)| *last != clip) {
                course.push((step, clip));
            }
        }
        course
    }
}

fn course(steps: &[(u32, &str)]) -> Vec<(u32, String)> {
    steps.iter().map(|(step, clip)| (*step, (*clip).to_owned())).collect()
}

#[test]
fn everybody_stands_about_in_a_way_of_its_own() {
    let mut play = world(Game::K1);
    let man = play.man();
    let beast = play.place(Kind::Creature(Box::new(Creature { appearance: 1, ..Creature::default() })), "beast", 1.0);
    let door = play.place(Kind::Door(Box::default()), "door", 2.0);
    let thing = play.place(Kind::Placeable(Box::default()), "box", 3.0);
    play.set(door, Animation::CLOSED);
    play.step();
    assert_eq!(
        [man, beast, door, thing].map(|id| play.clips(id).remove(0)),
        ["pause1", "cpause1", "closed", "default"]
    );
    let [motion] = play.motions(man)[..] else { panic!("one clip") };
    assert!(motion.looping && !motion.overlay);
    assert_eq!((motion.blend, motion.speed, motion.since), (0.0, 1.0, 1), "it was never in another pose");
}

#[test]
fn a_walk_begins_as_far_into_its_clip_as_the_pause_had_come() {
    let mut play = world(Game::K1);
    let man = play.man();
    play.steps(91);
    play.set(man, Animation::WALK);
    play.step();
    let motions = play.motions(man);
    let [pause, walk] = motions[..] else { panic!("{motions:?}") };
    assert_eq!((pause.cut, walk.since, walk.blend), (Some(92), 92, 0.25));
    // 91 steps are half of three seconds, and half of the walk's one.
    assert!((walk.from - 0.505).abs() < 0.01, "{}", walk.from);
    play.steps(16);
    assert_eq!(play.motions(man).len(), 1, "nothing of the pause is left");
    play.set(man, Animation::PAUSE);
    play.step();
    assert_eq!(play.clips(man), ["pause1"]);
}

/// K1 0x0063e930: between two loops there is what a body has to do to get from one to the other.
#[test]
fn a_body_falls_before_it_lies_and_gets_up_before_it_stands() {
    let mut play = world(Game::K1);
    let man = play.man();
    play.step();
    play.world.objects.get_mut(man).expect("it is there").hit_points = 0;
    animation::set_ambient(&mut play.world, &play.content, man, Ambient::Dead);
    assert_eq!(play.course(man, 200), course(&[(1, "die"), (122, "dead")]));
    assert_eq!(play.motions(man)[0].clip, resref("dead"));
    play.set(man, Animation::WALK);
    assert_eq!(play.course(man, 2), course(&[(1, "dead")]), "the dead don't walk");
    play.world.objects.get_mut(man).expect("it is there").hit_points = 5;
    animation::set_ambient(&mut play.world, &play.content, man, Ambient::None);
    assert_eq!(play.course(man, 200), course(&[(1, "getupdead"), (182, "pause1")]));
}

#[test]
fn a_body_that_was_there_before_the_player_came_only_lies() {
    let mut play = world(Game::K1);
    let man = play.man();
    animation::set_ambient(&mut play.world, &play.content, man, Ambient::Dead);
    assert_eq!(play.course(man, 100), course(&[(1, "dead")]));
}

#[test]
fn whoever_is_gone_still_falls_to_the_ground() {
    let mut play = world(Game::K1);
    let man = play.man();
    play.step();
    animation::set_ambient(&mut play.world, &play.content, man, Ambient::Dead);
    play.act(|ctx| kill(ctx, man, ObjectId::INVALID));
    let mut course = Vec::new();
    while play.world.objects.contains(man) {
        play.step();
        course.push(play.clips(man));
    }
    assert!(course.len() < 60 && course.last().is_some_and(|clips| clips == &["die"]), "{course:?}");
    play.steps(120);
    assert_eq!(play.clips(man), ["dead"]);
}

#[test]
fn a_fall_is_followed_by_getting_up() {
    let mut play = world(Game::K1);
    let man = play.man();
    animation::set_ambient(&mut play.world, &play.content, man, Ambient::InWhirlwind);
    play.step();
    animation::set_ambient(&mut play.world, &play.content, man, Ambient::None);
    // Half a second for the fall. Getting up has to be over a second after the fall began.
    assert_eq!(play.course(man, 100), course(&[(1, "g1y1"), (32, "g1z1"), (62, "pause1")]));
}

#[test]
fn talking_plays_on_top_of_standing_about() {
    let mut play = world(Game::K1);
    let man = play.man();
    play.step();
    let is_acting = |play: &Play| animation::is_acting(&play.world, &play.content, man);
    animation::act(&mut play.world, &play.content, man, Animation::TALK);
    play.step();
    assert_eq!((play.clips(man), is_acting(&play)), (vec!["pause1".to_owned(), "tlknorm".to_owned()], true));
    assert!(play.motions(man)[1].overlay && play.motions(man)[1].looping);
    animation::act(&mut play.world, &play.content, man, Animation::GREETING);
    play.step();
    assert_eq!(play.clips(man), ["pause1", "greeting"]);
    play.steps(150);
    assert_eq!((play.clips(man), is_acting(&play)), (vec!["pause1".to_owned()], false));
    // This one leads through the whole area, so it doesn't matter where the man stands.
    let place = |play: &Play| snapshot(&play.world, &play.content).instances[0].place;
    assert_eq!(place(&play).position, Vec3::new(7.0, 0.0, 0.0));
    animation::act(&mut play.world, &play.content, man, Animation(1201));
    play.step();
    assert_eq!((play.clips(man), is_acting(&play)), (vec!["cut002w".to_owned()], true));
    assert_eq!(place(&play), Place::default());
    animation::stop_acting(&mut play.world, &play.content, man);
    play.step();
    assert_eq!((play.clips(man), is_acting(&play)), (vec!["pause1".to_owned()], false));
}

#[test]
fn doors_and_boxes_open_before_they_are_open() {
    let mut play = world(Game::K1);
    let door = play.place(Kind::Door(Box::default()), "door", 2.0);
    let thing = play.place(Kind::Placeable(Box::default()), "box", 3.0);
    let before = play.creature("before", 4.0);
    play.world.objects.get_mut(door).expect("it is there").orientation = Vec3::X;
    let post = |play: &mut Play, what| {
        let due = play.world.clock.now();
        play.world.events.post(Happening { due, caller: before, target: door, what });
    };
    let pose = |play: &mut Play, pose| {
        let object = play.world.objects.get_mut(thing).expect("it is there");
        object.placeable_mut().expect("a placeable").pose = pose;
    };
    pose(&mut play, Pose::Closed);
    play.step();
    assert_eq!(
        [door, thing].map(|id| play.clips(id).remove(0)),
        ["closed", "close"],
        "that is how they stand at first"
    );
    post(&mut play, What::Open);
    assert_eq!(play.course(door, 120), course(&[(1, "opening1"), (92, "opened1")]));
    post(&mut play, What::Close);
    assert_eq!(play.course(door, 120), course(&[(1, "closing1"), (62, "closed")]));
    pose(&mut play, Pose::Open);
    assert_eq!(play.course(thing, 120), course(&[(1, "close2open"), (32, "open")]));

    let object = play.world.objects.get(door).expect("it is there");
    let millis = |animation| animation::millis(&play.content, object, animation);
    assert_eq!((millis(Animation::DOOR_OPENS), millis(Animation::CLOSED)), (1500, 0));
    let until = |animation, event| animation::millis_to(&play.content, object, animation, event);
    assert_eq!((until(Animation::DOOR_OPENS, "door"), until(Animation::DOOR_SHUTS, "door")), (750, 1000));
}

/// K1 0x004f0d70 and 0x004eff30.
#[test]
fn whoever_is_wounded_limps_and_whoever_sneaks_is_careful() {
    let mut play = world(Game::K1);
    let man = play.man();
    play.world.objects.get_mut(man).expect("it is there").hit_points = 1;
    play.steps(2);
    assert_eq!(play.clips(man), ["pauseinj"]);
    play.set(man, Animation::WALK);
    play.step();
    assert_eq!(play.clips(man), ["walkinj"]);
    let object = play.world.objects.get_mut(man).expect("it is there");
    object.hit_points = 2;
    object.creature_mut().expect("a creature").manner.sneaks = true;
    play.set(man, Animation::WALK);
    play.step();
    assert_eq!(play.clips(man), ["stealth"], "a fifth is enough");
}

#[test]
fn a_creature_stands_ready_for_a_fight() {
    let mut play = world(Game::K1);
    let man = play.man();
    play.step();
    animation::set_ready(&mut play.world, &play.content, man, true);
    play.steps(2);
    assert_eq!(play.clips(man), ["g8r1"]);
    animation::set_ready(&mut play.world, &play.content, man, false);
    play.steps(2);
    assert_eq!(play.clips(man), ["pause1"]);
}

/// K1 0x0061ad60: after one to two and a half minutes it moves its head or scratches it, and then every 15 to 30 seconds.
#[test]
fn whoever_stands_about_for_long_gets_bored() {
    let mut play = world(Game::K1);
    let man = play.man();
    let course = play.course(man, 60 * 240);
    let gestures: Vec<_> = course.iter().filter(|(_, clip)| clip != "pause1").collect();
    assert!((3600..=9060).contains(&gestures[0].0), "{gestures:?}");
    for pair in gestures.windows(2) {
        assert!((900..=1900).contains(&(pair[1].0 - pair[0].0)), "{gestures:?}");
    }
    let kinds = ["hturnl", "hturnr", "pausesh", "pausebrd", "pause2"];
    assert!(gestures.iter().all(|(_, clip)| kinds.contains(&clip.as_str())), "{gestures:?}");
}

#[test]
fn scripts_let_somebody_do_something_for_a_time() {
    let mut play = world(Game::K1);
    let man = play.man();
    play.step();
    // Meditating for two seconds, and going on with it for a greeting. The loop has a way down and a way up.
    let task =
        |code: Code, constant, seconds| code.float(seconds).float(1.0).int(constant).call(Action::ActionPlayAnimation);
    play.printed(man, task(task(Code::new(), 3, 2.0), 106, 0.0));
    assert_eq!(play.course(man, 400), course(&[(1, "kneel"), (90, "meditate"), (240, "kneel"), (331, "pause1")]));
    // For ever, and at once.
    play.printed(man, task(Code::new(), 22, -1.0));
    play.steps(500);
    assert_eq!(play.clips(man), ["sleep"]);
    play.printed(man, task(Code::new(), 100, -1.0));
    assert_eq!(play.clips(man), ["sleep"], "what is done once needs a time");
    play.printed(man, Code::new().float(0.0).float(2.0).int(106).call(Action::PlayAnimation));
    play.step();
    let greeting = *play.motions(man).last().expect("it greets");
    assert_eq!((greeting.clip, greeting.overlay, greeting.speed), (resref("greeting"), true, 1.0));
}

#[test]
fn a_box_answers_to_other_numbers() {
    let mut play = world(Game::K1);
    let thing = play.place(Kind::Placeable(Box::default()), "box", 3.0);
    play.step();
    play.printed(thing, Code::new().float(0.0).float(1.0).int(200).call(Action::ActionPlayAnimation));
    play.steps(120);
    assert_eq!(play.clips(thing), ["on"]);
}

#[test]
fn what_bodies_do_goes_on_after_loading() {
    let mut play = world(Game::K1);
    let man = play.man();
    play.step();
    play.set(man, Animation::MEDITATE);
    play.steps(40);
    let mut other = World::restore(&play.world.store()).expect("the file is whole");
    for _ in 0..200 {
        play.step();
        step(&mut other, &play.content, &Default::default(), &mut Default::default());
    }
    assert_eq!(play.world, other);
    assert_eq!(play.clips(man), ["meditate"]);
}

/// The only clip that moves the whole body, with its speed.
fn pace(play: &Play, id: ObjectId) -> (String, f32) {
    let now = play.world.clock.step();
    let motions = play.motions(id);
    let motion = motions.iter().rfind(|motion| !motion.overlay && motion.cut.is_none_or(|step| step > now));
    let motion = motion.expect("it moves");
    (motion.clip.to_string(), (motion.speed * 100.0).round() / 100.0)
}

/// K1 0x00611f50: a round of the clip for walking covers 1.6 metres and takes a second, one for running covers 5.4 metres in
/// half a second.
#[test]
fn feet_keep_up_with_the_ground() {
    let mut play = world(Game::K1);
    let man = play.man();
    play.step();
    let go = |play: &mut Play, animation, share, metres_per_second: f32| {
        for _ in 0..3 {
            animation::set(&mut play.world, &play.content, man, animation, share);
            let place = play.object(man).position() + Vec3::X * metres_per_second / 60.0;
            walk(&mut play.world, man, place);
            play.step();
        }
        pace(play, man)
    };
    assert_eq!(go(&mut play, Animation::WALK, 1.0, 1.6), ("walk".into(), 1.0));
    assert_eq!(go(&mut play, Animation::WALK, 1.0, 0.8), ("walk".into(), 0.5));
    assert_eq!(go(&mut play, Animation::RUN, 0.3, 1.6), ("walk".into(), 1.0), "a run begins as a walk");
    assert_eq!(go(&mut play, Animation::RUN, 0.6, 3.24), ("run".into(), 0.3));
    assert_eq!(go(&mut play, Animation::RUN, 1.0, 5.4), ("run".into(), 0.5));
    assert_eq!(go(&mut play, Animation::WALK_BACK, 1.0, 1.6), ("walk".into(), -1.0));
    // A jump is no walk.
    jump(&mut play.world, man, Vec3::X * 90.0);
    play.step();
    assert_eq!(pace(&play, man), ("walk".into(), -1.0));
    // Somebody so slow has no run that fits.
    play.object(man).creature_mut().expect("a creature").movement.speed = 1;
    assert_eq!(go(&mut play, Animation::RUN, 1.0, 1.6), ("walk".into(), 1.0));
}

/// K1 0x00611850: 126 to 229 degrees in a second, and a step to the side for more than 15.
#[test]
fn the_picture_turns_bit_by_bit() {
    let mut play = world(Game::K1);
    let man = play.man();
    play.object(man).orientation = Vec3::X;
    play.step();
    let facing = |play: &Play| {
        let picture = snapshot(&play.world, &play.content);
        picture.instances[0].place.turn * Vec3::Y
    };
    assert!(facing(&play).distance(Vec3::X) < 1e-5, "it is there as it stands");
    play.object(man).orientation = Vec3::NEG_X;
    let mut steps = 0;
    let mut angles = vec![0.0];
    while facing(&play).distance(Vec3::NEG_X) > 1e-5 {
        play.step();
        steps += 1;
        angles.push(facing(&play).dot(Vec3::X).clamp(-1.0, 1.0).acos().to_degrees());
    }
    assert!((angles[1] - 3.82).abs() < 0.01, "as fast as it can at first: {angles:?}");
    assert!((50..=60).contains(&steps), "{steps}");
    assert!(angles.is_sorted(), "{angles:?}");
    let clips: Vec<_> = play.motions(man).iter().map(|motion| motion.clip.to_string()).collect();
    assert!(clips.contains(&"turnleft".to_owned()), "{clips:?}");

    // Somebody who can't move doesn't turn.
    animation::set_ambient(&mut play.world, &play.content, man, Ambient::Paralyzed);
    play.object(man).orientation = Vec3::X;
    play.steps(60);
    assert!(facing(&play).distance(Vec3::NEG_X) < 1e-5);
}

#[test]
fn whoever_fights_faces_the_opponent_at_once() {
    let mut play = world(Game::K1);
    let (man, other) = (play.man(), play.creature("other", 9.0));
    play.object(man).orientation = Vec3::NEG_X;
    play.step();
    play.object(man).creature_mut().expect("a creature").combat.faces = other;
    play.step();
    let picture = snapshot(&play.world, &play.content);
    assert!((picture.instances[0].place.turn * Vec3::Y).distance(Vec3::X) < 1e-5);
    assert_eq!(play.object(man).orientation, Vec3::NEG_X, "only its picture");
}

#[test]
fn a_head_follows_who_is_near_until_the_fight() {
    let mut play = world(Game::K1);
    let (man, other) = (play.man(), play.creature("other", 9.0));
    let look = |play: &Play| {
        let picture = snapshot(&play.world, &play.content);
        picture.instances.iter().find(|instance| instance.object == man).expect("it is there").look
    };
    animation::look_at(&mut play.world, man, Some(other), 10.0);
    play.step();
    let expected = Look { at: other, sideways: 30_f32.to_radians(), upwards: 15_f32.to_radians() };
    assert_eq!(look(&play), Some(expected));
    jump(&mut play.world, other, Vec3::X * 18.0);
    assert_eq!(look(&play), None, "too far away");
    jump(&mut play.world, other, Vec3::X * 16.0);
    assert_eq!(look(&play), Some(expected));
    animation::set_ready(&mut play.world, &play.content, man, true);
    assert_eq!(look(&play), None);
    animation::look_at(&mut play.world, man, Some(other), 10.0);
    assert_eq!(look(&play), None);
    play.object(man).creature_mut().expect("a creature").appearance = 1;
    animation::set_ready(&mut play.world, &play.content, man, false);
    animation::look_at(&mut play.world, man, Some(other), 10.0);
    assert_eq!(look(&play), None, "a beast doesn't do that");
}

#[test]
fn the_leader_looks_at_his_target() {
    let mut play = world(Game::K1);
    let player = play.player(7.0);
    let look = |play: &Play| {
        let picture = snapshot(&play.world, &play.content);
        let leader = picture.instances.into_iter().find(|instance| instance.object == player);
        leader.expect("it is there").look.map(|look| look.at)
    };
    let things = [8.0, 9.0].map(|x| {
        let kind = Kind::Placeable(Box::new(Placeable { usable: true, ..Placeable::default() }));
        play.place(kind, "thing", x)
    });
    play.object(player).orientation = Vec3::X;
    play.steps(2);
    assert_eq!(look(&play), Some(things[0]));
    play.obey(Command::SetTarget(things[1]));
    assert_eq!(look(&play), Some(things[1]));
    for thing in things {
        play.object(thing).placeable_mut().expect("a placeable").usable = false;
    }
    play.step();
    assert_eq!(look(&play), None, "straight ahead");
}

/// The sounds of the last step.
fn sounds(play: &Play) -> Vec<String> {
    let sounds = play.output.sounds.iter().filter_map(|event| match event {
        SoundEvent::Footstep(Footstep { feet, surface, maker, .. }) => {
            Some(format!("foot {feet} on {surface} of {:?}", maker.role))
        }
        SoundEvent::Play(sound) => Some(sound.name.to_string()),
        SoundEvent::Start(_, sound) => Some(format!("start {}", sound.name)),
        SoundEvent::Change(_, SoundChange::Rate(rate)) => Some(format!("rate {rate}")),
        SoundEvent::Change(_, SoundChange::Place(_)) => None,
        SoundEvent::Stop(_) => Some("stop".to_owned()),
        other => Some(format!("{other:?}")),
    });
    sounds.collect()
}

/// Makes steps, and lists what is heard with the step.
fn heard(play: &mut Play, count: u32) -> Vec<(u32, String)> {
    let mut heard = Vec::new();
    for step in 1..=count {
        play.step();
        heard.extend(sounds(play).into_iter().map(|sound| (step, sound)));
    }
    heard
}

#[test]
fn steps_and_falls_are_heard_when_the_clip_comes_to_them() {
    let mut play = world(Game::K1);
    add_floor(&mut play, 5);
    let man = play.man();
    play.step();
    let walk_on = |play: &mut Play| {
        animation::set(&mut play.world, &play.content, man, Animation::WALK, 1.0);
        let place = play.object(man).position() + Vec3::X * 1.6 / 60.0;
        walk(&mut play.world, man, place);
        play.step();
        sounds(play)
    };
    let steps: Vec<(i32, String)> =
        (1..=120).flat_map(|step| walk_on(&mut play).into_iter().map(move |sound| (step, sound))).collect();
    let foot = "foot 1 on 5 of Other".to_owned();
    // The pause had come a sixtieth of a third of its way. The walk goes on from there.
    let expected = [16, 46, 76, 106].map(|step| (step, foot.clone()));
    assert_eq!(steps, expected);
    play.set(man, Animation::PAUSE);
    assert_eq!(heard(&mut play, 120), []);

    animation::act(&mut play.world, &play.content, man, Animation::GREETING);
    assert_eq!(heard(&mut play, 120), [(31, "swing".to_owned())], "whatever the hand holds");
    animation::set_ambient(&mut play.world, &play.content, man, Ambient::Dead);
    assert_eq!(heard(&mut play, 200), [(61, "fall_hard".to_owned())]);
}

/// Gives the area one room with a level floor of this surface, from x = 0 to 100.
fn add_floor(play: &mut Play, surface: u32) {
    add_slope(play, surface, 0.0);
}

/// The same with a floor that rises to the east by so many degrees.
fn add_slope(play: &mut Play, surface: u32, degrees: f32) {
    let (sin, cos) = degrees.to_radians().sin_cos();
    let corners = [(0.0, -50.0), (100.0, -50.0), (100.0, 50.0), (0.0, 50.0)];
    let vertices: Vec<Vec3> = corners.map(|(x, y)| Vec3::new(x, y, x * sin / cos)).to_vec();
    let normal = Vec3::new(-sin, 0.0, cos);
    let face = |vertices| WalkFace { vertices, surface, normal, distance: 0.0 };
    let boxed = |content| WalkBox { min: vertices[0], max: vertices[2], content };
    let both = WalkBoxContent::Boxes { children: [1, 2], first_when: 0 };
    let mesh = Walkmesh {
        in_area: true,
        position: Vec3::ZERO,
        use_points: [Vec3::ZERO; 2],
        faces: vec![face([0, 1, 2]), face([0, 2, 3])],
        boxes: vec![boxed(both), boxed(WalkBoxContent::Face(0)), boxed(WalkBoxContent::Face(1))],
        neighbours: vec![[None; 3]; 2],
        borders: Vec::new(),
        vertices: vertices.clone(),
    };
    let mut area = Struct::new(6);
    area.set("Area_Name", Value::ResRef(b"area".to_vec()));
    let mut information = Struct::new(u32::MAX);
    information.set("Mod_Area_list", Value::List(vec![area]));
    let id = |name: &str, kind: ResType| ResId::new(resref(name), kind);
    play.world.area.name = resref("area");
    play.content.add(id("module", ResType::IFO), Gff::new(*b"IFO ", information).write());
    let rooms = vec![LytModel { model: resref("room"), position: Vec3::ZERO }];
    play.content.insert(id("area", ResType::LYT), Lyt { rooms, ..Lyt::default() });
    play.content.insert(id("room", ResType::WOK), Arc::new(mesh));
    let rows: String = (1..=20).map(|row| format!("{row} 1 1 0\n")).collect();
    table(play, "surfacemat", &format!("2DA V2.0\n\nwalk walkcheck lineofsight\n0 0 0 0\n{rows}"));
}

#[test]
fn the_player_sees_the_area_from_the_last_room_of_the_leader() {
    let mut play = world(Game::K1);
    add_floor(&mut play, 1);
    let player = play.player(-5.0);
    play.step();
    let room = |play: &Play| snapshot(&play.world, &play.content).room;
    assert_eq!(room(&play), ResRef::default(), "nobody knows");
    jump(&mut play.world, player, Vec3::X * 5.0);
    play.step();
    assert_eq!(room(&play), resref("room"));
    jump(&mut play.world, player, Vec3::X * -5.0);
    play.step();
    assert_eq!(room(&play), resref("room"));
}

#[test]
fn wheels_are_heard_as_long_as_they_turn() {
    let mut play = world(Game::K1);
    let droid = play.place(Kind::Creature(Box::new(Creature { appearance: 1, ..Creature::default() })), "droid", 1.0);
    play.step();
    let go = |play: &mut Play, animation| {
        play.set(droid, animation);
        play.step();
        sounds(play)
    };
    assert_eq!(go(&mut play, Animation::WALK), ["start wheels", "rate 1"]);
    assert_eq!(go(&mut play, Animation::WALK), Vec::<String>::new());
    assert_eq!(go(&mut play, Animation::RUN), ["rate 1.25"]);
    assert_eq!(go(&mut play, Animation::PAUSE), ["stop"]);
}

/// How far the picture of an object leans, in degrees.
fn leaning(play: &Play, id: ObjectId) -> f32 {
    let picture = snapshot(&play.world, &play.content);
    let instance = picture.instances.iter().find(|instance| instance.object == id).expect("it is there");
    (instance.place.turn * Vec3::Z).dot(Vec3::Z).clamp(-1.0, 1.0).acos().to_degrees().round()
}

/// K1 0x0061ad60.
#[test]
fn bodies_lie_along_a_slope_and_some_creatures_stand_so() {
    for (slope, dead, beast) in [(5.0, 0.0, 5.0), (15.0, 15.0, 15.0), (30.0, 0.0, 30.0), (55.0, 0.0, 0.0)] {
        let mut play = world(Game::K1);
        add_slope(&mut play, 1, slope);
        let (man, body) = (play.man(), play.creature("body", 9.0));
        let kind = Kind::Creature(Box::new(Creature { appearance: 1, ..Creature::default() }));
        let id = play.place(kind, "beast", 11.0);
        play.object(body).hit_points = 0;
        for walker in [man, id] {
            (play.object(walker).hit_points, play.object(walker).max_hit_points) = (5, 5);
        }
        play.steps(30);
        assert_eq!([man, body, id].map(|id| leaning(&play, id)), [0.0, dead, beast], "a slope of {slope} degrees");
    }
}

/// What is seen of effects after the last step, and where.
fn effects(play: &Play) -> Vec<(EffectLook, EffectTarget)> {
    let picture = snapshot(&play.world, &play.content);
    picture.effects.into_iter().map(|effect| (effect.look, effect.on)).collect()
}

#[test]
fn a_droid_goes_up_in_smoke_when_it_dies_and_not_when_it_lay_there() {
    let mut play = world(Game::K1);
    let droid = |play: &mut Play| {
        play.place(Kind::Creature(Box::new(Creature { appearance: 1, ..Creature::default() })), "droid", 3.0)
    };
    let (one, other) = (droid(&mut play), droid(&mut play));
    animation::set_ambient(&mut play.world, &play.content, one, Ambient::Dead);
    play.steps(2);
    assert_eq!(effects(&play), []);
    animation::set_ambient(&mut play.world, &play.content, other, Ambient::Dead);
    play.step();
    assert_eq!(effects(&play), [(EffectLook::Row(4034), EffectTarget::Node(other, resref("impact")))]);
    play.steps(60);
    assert_eq!(effects(&play), [], "once");
}

/// K1 0x00619e10.
#[test]
fn feet_stir_up_dirt_and_water() {
    for (surface, model, ahead, height) in [(1, "fx_step_dust", 0.1, 0.0), (11, "fx_step_splash", 0.5, 0.35)] {
        let mut play = world(Game::K1);
        add_floor(&mut play, surface);
        let man = play.man();
        play.object(man).orientation = Vec3::X;
        play.step();
        while effects(&play).is_empty() {
            play.set(man, Animation::WALK);
            let place = play.object(man).position() + Vec3::X * 1.6 / 60.0;
            walk(&mut play.world, man, place);
            play.step();
        }
        let (look, target) = effects(&play).remove(0);
        assert_eq!(look, EffectLook::Model(resref(model)));
        let EffectTarget::Place(place) = target else { panic!("{target:?} is no place") };
        let way = place.position - play.object(man).position();
        assert!((way.x - ahead).abs() < 1e-4 && (way.z - height).abs() < 1e-4 && way.y.abs() < 0.2, "{way:?}");
    }
}

#[test]
fn the_free_camera_follows_the_leader() {
    let mut play = world(Game::K1);
    let picture = |play: &Play| snapshot(&play.world, &play.content);
    assert_eq!(picture(&play).follow, None);
    let player = play.player(1.0);
    assert_eq!(picture(&play).follow, Some(Follow { object: player, height: 0.1 }));
    assert_eq!(picture(&play).instances[0].camera_space, 0.5);
}

/// K1 0x00613930, 0x006655e0, K2 0x0076d9e0.
#[test]
fn the_picture_bends_behind_somebody_who_hides() {
    for (game, clips) in [(Game::K1, vec!["pause1", "equip"]), (Game::K2, vec!["pause1"])] {
        let mut play = world(game);
        let player = play.player(1.0);
        play.steps(2);
        let mut hide = |hides| {
            play.object(player).creature_mut().expect("a creature").manner.sneaks = hides;
            play.step();
            let is_heard =
                |sound: &SoundEvent| matches!(sound, SoundEvent::Play(sound) if sound.name == resref("sdr_invisible"));
            assert!(play.output.sounds.iter().any(is_heard));
            assert_eq!(play.clips(player), clips);
            let seen = effects(&play);
            play.steps(100);
            (seen, effects(&play))
        };
        let on = |number| (EffectLook::Program(number), EffectTarget::Object(player));
        assert_eq!(hide(true), (vec![on(8000)], vec![on(8000)]));
        assert_eq!(hide(false), (vec![on(8001)], vec![]));
    }
}

/// K1 0x006e6100.
#[test]
fn a_mine_shows_that_it_was_found() {
    let mut play = world(Game::K1);
    let player = play.player(0.0);
    let trap = Box::new(Trap { kind: Some(0), detect_dc: 100, ..Trap::default() });
    let mine = play.place(Kind::Trigger(Box::new(Trigger { trap: Some(trap), ..Trigger::default() })), "mine", 5.0);
    // It isn't one of the player's friends.
    play.object(mine).faction = 1;
    play.steps(2);
    assert_eq!(play.clips(mine), ["default"]);
    let trap = play.object(mine).trigger_mut().and_then(|trigger| trigger.trap.as_mut()).expect("a mine");
    trap.noticed_by.push(player);
    play.steps(20);
    assert_eq!(play.clips(mine), ["detect"]);
}

#[test]
fn whoever_comes_and_speaks_at_once_stands_on_his_feet() {
    let mut play = world(Game::K1);
    let man = play.man();
    let kind = Kind::Creature(Box::new(Creature { appearance: 1, ..Creature::default() }));
    let beast = play.place(kind, "beast", 9.0);
    for id in [man, beast] {
        animation::act(&mut play.world, &play.content, id, Animation(10038));
    }
    play.step();
    assert_eq!(play.clips(man), ["pause1", "tlknorm"]);
    assert_eq!(play.clips(beast), ["cpause1"], "it has no clip for talking");
}
