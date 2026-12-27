//! Doors, boxes and what they are called.

use std::sync::Arc;

use crate::common::{Code, Play, nothing, ran, resref};
use ke_formats::gff::LocString;
use ke_formats::model::{Clip, ClipList};
use ke_formats::{Game, ResId, ResType, Walkmesh};
use ke_frame::{ObjectId, SoundEvent};
use ke_game::combat::kill;
use ke_game::door::{Door, Leaf};
use ke_game::event::{Event, What};
use ke_game::module::Passage;
use ke_game::object::{Hook, Kind, Object, Solid};
use ke_game::placeable::{Placeable, Pose};
use ke_math::Vec3;
use ke_script::Action;

fn door(play: &mut Play, tag: &str, x: f32, behind: &str) -> ObjectId {
    let id = play.place(Kind::Door(Box::<Door>::default()), tag, x);
    let object = play.object(id);
    object.orientation = Vec3::X;
    let passage = (!behind.is_empty()).then(|| Passage { target: behind.into(), ..Passage::default() });
    object.door_mut().expect("a door").passage = passage;
    id
}

/// Lets doors take a second to open and to shut. They are out of the way after three quarters of that.
fn let_doors_take_time(play: &mut Play) {
    let clips = ["opened1", "opened2", "closed", "opening1", "opening2", "closing1", "closing2"];
    let mut text = "2DA V2.0\n\nname looping fireforget\n".to_owned();
    for row in 0..338 {
        let name = if row < 331 { "****" } else { clips[row - 331] };
        text += &format!("{row} {name} {} {}\n", u8::from(row < 334), u8::from(row >= 334));
    }
    play.table("animations", &text);
    play.table("genericdoors", "2DA V2.0\n\nmodelname\n0 dor_a\n");
    let clip = |name: &str| Clip {
        name: name.into(),
        length: 1.0,
        transition: 0.25,
        events: vec![ke_formats::model::Event { time: 0.75, name: "Door".into() }],
    };
    let list = ClipList { supermodel: None, clips: clips.iter().map(|name| clip(name)).collect() };
    play.content.insert_clips(resref("dor_a"), list);
}

fn post(play: &mut Play, target: ObjectId, caller: ObjectId, what: What) {
    let due = play.world.clock.now();
    play.world.events.post(Event { due, caller, target, what });
}

fn leaf(play: &Play, id: ObjectId) -> Leaf {
    play.world.objects.get(id).and_then(Object::door).expect("a door").leaf()
}

/// A script that prints what an action says about the object that runs it.
fn own(action: Action) -> Code {
    Code::new().object(0).call(action).call(Action::PrintInteger)
}

#[test]
fn a_door_swings_away_from_who_opens_it_and_takes_its_other_half_along() {
    let mut play = Play::new(Game::K1);
    let_doors_take_time(&mut play);
    let (left, right) = (door(&mut play, "left", 5.0, "right"), door(&mut play, "right", 5.0, "left"));
    for id in [left, right] {
        play.script("open", nothing());
        play.hook(id, Hook::Open, "open");
        play.hook(id, Hook::Close, "open");
    }
    let (before, behind) = (play.creature("before", 9.0), play.creature("behind", 1.0));

    post(&mut play, left, before, What::Open);
    assert_eq!(play.step(), [ran("open", left)], "only the one that was opened hears of it");
    assert_eq!((leaf(&play, left), leaf(&play, right)), (Leaf::Closed, Leaf::Closed), "they still move");
    let printed = play.printed(left, own(Action::GetIsOpen));
    assert_eq!(printed, ["0"]);
    for _ in 0..60 {
        play.step();
    }
    assert_eq!((leaf(&play, left), leaf(&play, right)), (Leaf::OpenFromFront, Leaf::OpenFromFront));
    assert_eq!(play.printed(left, own(Action::GetIsOpen)), ["1"]);
    let who = Code::new().call(Action::GetLastOpenedBy).call(Action::GetTag).call(Action::PrintString);
    let who = who.call(Action::GetLastUsedBy).call(Action::GetTag).call(Action::PrintString);
    assert_eq!(play.printed(left, who), ["before", "before"], "to open a door is to use it");

    post(&mut play, left, behind, What::Close);
    assert_eq!(play.step(), [ran("open", left)]);
    post(&mut play, left, behind, What::Open);
    for _ in 0..70 {
        play.step();
    }
    assert_eq!(leaf(&play, left), Leaf::OpenFromBehind, "it turned around on its way");
}

#[test]
fn a_door_makes_the_noise_of_its_kind_at_the_height_of_an_ear() {
    let mut play = Play::new(Game::K1);
    play.table("genericdoors", "2DA V2.0\n\nmodelname soundapptype\n0 dor_a 1\n");
    play.table("placeableobjsnds", "2DA V2.0\n\nopened closed\n0 no no\n1 creak bang\n");
    let id = door(&mut play, "door", 5.0, "");
    let creature = play.creature("creature", 9.0);
    let heard = |play: &mut Play, what: What| {
        post(play, id, creature, what);
        play.step();
        let sounds = play.output.sounds.iter().map(|sound| match sound {
            SoundEvent::Play(sound) => (sound.name, sound.place),
            other => panic!("{other:?}"),
        });
        sounds.collect::<Vec<_>>()
    };
    let place = Some(Vec3::new(5.0, 0.0, 1.5));
    assert_eq!(heard(&mut play, What::Open), [(resref("creak"), place)]);
    assert_eq!(heard(&mut play, What::Close), [(resref("bang"), place)]);
    assert_eq!(heard(&mut play, What::Close), [], "it is shut");
}

#[test]
fn scripts_lock_doors_and_boxes_and_nothing_else() {
    let mut play = Play::new(Game::K1);
    let door = door(&mut play, "door", 1.0, "");
    let chest = play.place(Kind::Placeable(Box::default()), "chest", 2.0);
    let creature = play.creature("creature", 3.0);
    for id in [door, chest] {
        let lock = play.object(id).lock_mut().expect("a lock");
        (lock.key, lock.key_required, lock.open_dc) = ("key".into(), true, 25);
    }
    let lock = Code::new().int(1).object(0).call(Action::SetLocked);
    let ask = lock
        .with_call(own(Action::GetLocked))
        .with_call(own(Action::GetLockKeyRequired))
        .with_call(own(Action::GetLockUnlockDC))
        .with_call(own(Action::GetLockLockDC))
        .with_call(Code::new().object(0).call(Action::GetLockKeyTag).call(Action::PrintString));
    assert_eq!(play.printed(door, ask.clone()), ["1", "1", "25", "0", "key"]);
    assert_eq!(play.printed(chest, ask.clone()), ["1", "1", "25", "0", "key"]);
    assert_eq!(play.printed(creature, ask), ["0", "0", "0", "0", ""]);
}

#[test]
fn a_box_is_open_only_while_it_stands_open() {
    let mut play = Play::new(Game::K1);
    let poses = [Pose::Resting, Pose::Open, Pose::Closed, Pose::Destroyed, Pose::Loop(1)];
    let open: Vec<String> = poses
        .into_iter()
        .flat_map(|pose| {
            let chest = play.place(Kind::Placeable(Box::new(Placeable { pose, ..Placeable::default() })), "chest", 1.0);
            play.printed(chest, own(Action::GetIsOpen))
        })
        .collect();
    assert_eq!(open, ["0", "1", "0", "0", "0"]);
}

#[test]
fn a_creature_has_two_names_and_a_door_one() {
    let mut play = Play::new(Game::K1);
    let words = |text: &str| LocString { strref: None, texts: vec![(0, text.as_bytes().to_vec())] };
    let name = || Code::new().object(0).call(Action::GetName).call(Action::PrintString);
    let creature = play.creature("end_trask", 0.0);
    play.object(creature).name = words("Trask");
    assert_eq!(play.printed(creature, name()), ["Trask"]);
    play.object(creature).creature_mut().expect("a creature").last_name = words("Ulgo");
    assert_eq!(play.printed(creature, name()), ["Trask Ulgo"]);
    let door = door(&mut play, "door", 0.0, "");
    play.object(door).name = words("Hatch");
    assert_eq!(play.printed(door, name()), ["Hatch"]);
    let area = play.world.area.object;
    assert_eq!(play.printed(area, name()), [""]);
}

#[test]
fn a_plot_flag_is_yes_or_no_whatever_number_a_script_gives() {
    let mut play = Play::new(Game::K1);
    let creature = play.creature("creature", 0.0);
    let set = |number: i32| Code::new().int(number).object(0).call(Action::SetPlotFlag);
    assert_eq!(play.printed(creature, own(Action::GetPlotFlag)), ["0"]);
    assert_eq!(play.printed(creature, set(5).with_call(own(Action::GetPlotFlag))), ["1"]);
    assert_eq!(play.printed(creature, set(0).with_call(own(Action::GetPlotFlag))), ["0"]);
}

/// A mesh of one point, one metre before its object and half a metre up from where the mesh is.
fn mesh(x: f32) -> Arc<Walkmesh> {
    Arc::new(Walkmesh {
        in_area: false,
        position: Vec3::new(0.0, 0.0, 0.5),
        use_points: [Vec3::new(x, 1.0, 0.0), Vec3::ZERO],
        vertices: Vec::new(),
        faces: Vec::new(),
        neighbours: Vec::new(),
        boxes: Vec::new(),
        borders: Vec::new(),
    })
}

#[test]
fn a_door_blocks_the_way_as_it_stands_and_not_as_it_will() {
    let mut play = Play::new(Game::K1);
    let_doors_take_time(&mut play);
    for (state, x) in [("dor_a0", 0.0), ("dor_a1", 1.0), ("dor_a2", 2.0)] {
        play.content.insert(ResId::new(resref(state), ResType::DWK), mesh(x));
    }
    let id = door(&mut play, "door", 10.0, "");
    // A quarter turn to the left: what lies before the model now lies in the direction of -x.
    play.object(id).door_mut().expect("a door").bearing = std::f32::consts::FRAC_PI_2;
    let point = |play: &Play| {
        let object = play.world.objects.get(id).expect("it is there");
        let solid = Solid::of(object, &play.content)?;
        let [first, _] = solid.use_points();
        assert!(solid.to_mesh(first).distance(solid.mesh.use_points[0]) < 1e-5);
        Some([first.x, first.y, first.z].map(|number| (number * 100.0).round() as i32))
    };
    assert_eq!(point(&play), Some([900, 0, 50]));
    let creature = play.creature("creature", 20.0);
    post(&mut play, id, creature, What::Open);
    play.step();
    let mut steps = 1;
    while point(&play) == Some([900, 0, 50]) {
        play.step();
        steps += 1;
    }
    assert_eq!(point(&play), Some([900, 100, 50]), "open, from the front");
    assert_eq!(steps, 46, "three quarters of a second, and the step in which it began");

    play.act(|ctx| kill(ctx, id, creature));
    for _ in 0..60 {
        play.step();
    }
    let broken = play.world.objects.get(id).and_then(Object::door).expect("a door");
    assert_eq!((broken.leaf(), broken.goal()), (Leaf::OpenFromFront, Leaf::Destroyed));
    assert_eq!(point(&play), Some([900, 100, 50]), "until it is gone it is in the way as it was");
}

/// A door never shuts that somebody opens again while it moves.
#[test]
fn a_door_arrives_where_it_was_sent_last() {
    let mut play = Play::new(Game::K1);
    let_doors_take_time(&mut play);
    let (id, creature) = (door(&mut play, "door", 0.0, ""), play.creature("creature", 5.0));
    for what in [What::Open, What::Close] {
        post(&mut play, id, creature, what);
        for _ in 0..30 {
            assert_eq!(leaf(&play, id), Leaf::Closed);
            play.step();
        }
    }
    for _ in 0..60 {
        play.step();
        assert_eq!(leaf(&play, id), Leaf::Closed);
    }
}

#[test]
fn whoever_fails_to_open_a_door_counts_as_the_one_who_clicked_it() {
    let mut play = Play::new(Game::K1);
    let id = door(&mut play, "door", 0.0, "");
    let creature = play.creature("creature", 5.0);
    let who = |action: Action| Code::new().call(action).call(Action::GetTag).call(Action::PrintString);
    play.script("fail", who(Action::GetClickingObject).with_call(who(Action::GetEnteringObject)).end());
    play.hook(id, Hook::FailToOpen, "fail");
    let now = play.world.clock.now();
    let signal = ke_game::event::Signal::Touched(ke_game::object::Touch::FailedToOpen);
    play.world.events.signal(now, creature, id, signal);
    play.step();
    assert_eq!(play.output.printed, ["creature", "creature"]);
}

/// Placeables of K2 beat at once in the first six seconds of a day. Those of K1 only note when they could have.
#[test]
fn placeables_of_k2_beat_as_soon_as_a_day_begins() {
    for (game, steps) in [(Game::K1, vec![720]), (Game::K2, vec![1, 361, 721])] {
        let mut play = Play::new(game);
        play.script("beat", nothing());
        let chest = play.place(Kind::Placeable(Box::default()), "chest", 2.0);
        play.hook(chest, Hook::Heartbeat, "beat");
        let beats: Vec<u32> = (1..=721).filter(|_| !play.step().is_empty()).collect();
        assert_eq!(beats, steps, "{game:?}");
    }
}

/// Creatures of K2 think when a script tells them to, and notice some from any distance.
#[test]
fn k2_wakes_creatures_up_and_lets_them_notice_from_afar() {
    let mut play = Play::new(Game::K2);
    play.script("beat", nothing());
    let creature = play.creature("creature", 0.0);
    play.step();
    play.hook(creature, Hook::Heartbeat, "beat");
    play.script("force", Code::new().object(0).call(Action::ForceHeartbeat).end());
    let runs = play.run("force", creature);
    assert_eq!(runs, [ran("force", creature), ran("beat", creature)]);
    let (steps, _) = play.until_something_runs();
    assert!(steps >= 180, "the next one is due three seconds later: {steps}");

    let far = play.creature("far", 8.0);
    play.world.objects.set_position(far, Vec3::new(8.0, 50.0, 0.0));
    play.object(creature).creature_mut().expect("a creature").routine.senses = ke_game::ai::Senses::new(10.0, 5.0);
    let sees = |play: &Play| {
        let observer = play.world.objects.get(creature).and_then(Object::creature).expect("a creature");
        observer.routine.senses.of(far).map(|noticed| (noticed.seen, noticed.heard))
    };
    (0..600).for_each(|_| drop(play.step()));
    assert_eq!(sees(&play), None);
    play.printed(far, Code::new().int(1).object(0).call(Action::SetForceAlwaysUpdate));
    (0..600).for_each(|_| drop(play.step()));
    assert_eq!(sees(&play), Some((true, false)));
}
