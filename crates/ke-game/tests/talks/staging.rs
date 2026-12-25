//! What everybody does during a conversation, and what the picture shows.

use crate::common::talks::{Scene, Shown, asks, dlg, line, says, to};
use crate::common::{Code, resref};
use ke_formats::dlg::{Dlg, DlgAnimation, DlgNode, Fade, Stunt};
use ke_formats::gff::{Gff, Struct, Value};
use ke_formats::model::{
    Animation as Clip, AnimationNode, Keys, Model, ModelClass, Node, NodeKind, Property, Track, TrackSpan, Tracks,
};
use ke_formats::{Game, ResId, ResType};
use ke_frame::{Camera, ObjectId, SoundEvent};
use ke_game::animation::{self, Animation};
use ke_game::{snapshot, view};
use ke_math::{Quat, Vec3};
use ke_script::Action;

const TALKS: Animation = Animation(10038);
const LISTENS: Animation = Animation(10030);

/// A guard who says some lines one after the other, and the player who has nothing to say to that but "Hm." at the end.
fn monologue(lines: Vec<DlgNode>) -> Dlg {
    let last = lines.len();
    let entries = lines.into_iter().zip(0..).map(|(line, place)| DlgNode { links: vec![to(place)], ..line });
    let mut replies: Vec<DlgNode> = (1..last).map(|next| DlgNode { links: vec![to(next)], ..line("") }).collect();
    replies.push(line("Hm."));
    dlg(vec![to(0)], entries.collect(), replies)
}

fn acts(line: DlgNode, participant: &str, animation: u16) -> DlgNode {
    let mut line = line;
    line.animations.push(DlgAnimation { participant: participant.into(), animation });
    line
}

fn does(scene: &Scene, id: ObjectId) -> Animation {
    scene.play.world.objects.get(id).expect("it is there").animation.now()
}

/// The tables that say which animations belong to conversations, and how close the camera comes.
fn add_tables(scene: &mut Scene) {
    let mut rows = String::from("name looping fireforget dialog overlay cu_pb_range\n");
    for row in 0..160 {
        let (looping, once, range) = match row {
            30 | 38 | 154 | 155 => (1, 0, "0"),
            40 => (1, 0, "1.2"),
            29 => (0, 1, "0.8"),
            _ => (0, 0, "0"),
        };
        let talks = looping + once;
        rows += &format!("{row} Clip{row} {looping} {once} {talks} 0 {range}\n");
    }
    scene.play.rows("dialoganimations", rows.trim_end());
}

fn scene(game: Game, file: Dlg) -> Scene {
    let mut scene = Scene::with(game, file);
    add_tables(&mut scene);
    scene
}

#[test]
fn whoever_talks_gestures_and_the_other_one_listens() {
    let file = monologue(vec![line("Halt!"), acts(line("Hey!"), "OWNER", 10040), acts(line("You!"), "guard", 10040)]);
    let mut scene = scene(Game::K1, file);
    let (guard, player) = (scene.guard, scene.player);
    scene.play.step();
    assert_eq!((does(&scene, guard), does(&scene, player)), (Animation::PAUSE, Animation::PAUSE));
    scene.start();
    assert_eq!((does(&scene, guard), does(&scene, player)), (TALKS, LISTENS));
    scene.wait();
    assert_eq!((does(&scene, guard), does(&scene, player)), (Animation(10040), LISTENS), "the line says what it does");
    scene.wait();
    scene.wait();
    assert_eq!((scene.shown(), does(&scene, guard)), (asks(&["Hm."]), Animation(10040)), "it goes on for the question");
    scene.choose(0);
    scene.play.step();
    scene.play.step();
    assert_eq!((scene.shown(), does(&scene, player)), (Shown::Nothing, Animation::PAUSE));
    assert_eq!(does(&scene, guard), Animation::PAUSE);
}

#[test]
fn somebody_who_is_badly_hurt_talks_in_pain() {
    let mut scene = scene(Game::K1, monologue(vec![line("Help...")]));
    for (id, hit_points) in [(scene.guard, 1), (scene.player, 9)] {
        let object = scene.play.object(id);
        (object.hit_points, object.max_hit_points) = (hit_points, 10);
    }
    scene.start();
    assert_eq!((does(&scene, scene.guard), does(&scene, scene.player)), (Animation(10154), LISTENS));
}

/// Two kinds of creatures: the first can turn its head by 50 degrees, the second can't.
fn add_necks(scene: &mut Scene) {
    scene.play.rows("creaturespeed", "2daname walkrate runrate\n0 PLAYER 2 4");
    let columns = "moverate perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk headtrack";
    let rows = "0 PLAYER 0.3 0.5 0.25 1.8 50 5 1.5 1 50 30\n1 PLAYER 0.3 0.5 0.25 1.8 50 5 1.5 0 **** ****";
    scene.play.rows("appearance", &format!("{columns} head_arc_h head_arc_v\n{rows}"));
}

fn facing(scene: &Scene, id: ObjectId) -> f32 {
    let Vec3 { x, y, .. } = scene.play.world.objects.get(id).expect("it is there").orientation;
    y.atan2(x).to_degrees()
}

#[test]
fn heads_turn_to_the_other_one_and_bodies_only_the_rest() {
    let mut scene = scene(Game::K1, monologue(vec![line("Halt!")]));
    scene.play.add_rules();
    add_necks(&mut scene);
    let (guard, player) = (scene.guard, scene.player);
    // The guard stands east of the player. One looks north, the other south.
    scene.play.object(player).orientation = Vec3::Y;
    scene.play.object(guard).orientation = Vec3::NEG_Y;
    scene.play.object(guard).creature_mut().expect("a creature").appearance = 1;
    scene.start();
    assert!((facing(&scene, player) - 51.0).abs() < 0.01, "a degree more than it has to: {}", facing(&scene, player));
    assert!((facing(&scene, guard).abs() - 180.0).abs() < 0.01, "all of it: {}", facing(&scene, guard));

    let lock = Code::new().int(1).call(Action::GetFirstPC).call(Action::SetLockOrientationInDialog);
    let mut scene = self::scene(Game::K1, monologue(vec![line("Halt!")]));
    scene.play.add_rules();
    add_necks(&mut scene);
    scene.play.object(scene.player).orientation = Vec3::Y;
    scene.play.printed(scene.guard, lock);
    scene.start();
    assert_eq!(facing(&scene, scene.player), 90.0, "a script forbids it");
}

/// The camera of the last step.
fn camera(scene: &Scene) -> Option<Camera> {
    snapshot(&scene.play.world, &scene.play.content).camera
}

fn is_near(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < 1e-4
}

/// A line that wants to be shown in a way of its own.
fn seen(text: &str, angle: u32) -> DlgNode {
    let mut line = line(text);
    line.camera.angle = angle;
    line
}

/// Both stand without a model, so their heads are 0.6 metres above their feet.
const HEAD: f32 = 0.6;

#[test]
fn a_face_is_shown_from_the_same_side_whoever_speaks() {
    let mut answer = seen("Me?", 1);
    answer.speaker = "player".into();
    let mut scene = scene(Game::K1, monologue(vec![seen("You!", 1), answer]));
    assert_eq!(camera(&scene), None, "the player's own camera");
    scene.start();
    let first = camera(&scene).expect("a face");
    // The guard is a metre east of the player. The camera looks past the player from the north.
    let target = Vec3::new(0.8, 0.0, HEAD - 0.04);
    let (sin, cos) = 30_f32.to_radians().sin_cos();
    assert!(is_near(first.eye, target - Vec3::new(cos, -sin, 0.0) * 0.5), "{first:?}");
    assert!(is_near(first.forward, Vec3::new(cos, -sin, 0.0)) && is_near(first.up, Vec3::Z), "{first:?}");
    assert_eq!(first.field_of_view, 55.0);

    scene.wait();
    let second = camera(&scene).expect("a face");
    assert!(is_near(second.eye, Vec3::new(0.2 + 0.5 * cos, 0.5 * sin, HEAD - 0.04)), "{second:?}");
}

#[test]
fn a_large_gesture_needs_room_and_the_next_ones_get_as_much() {
    let face = |gesture: u16| acts(seen(&gesture.to_string(), 1), "OWNER", gesture);
    let mut scene = scene(Game::K1, monologue([10038, 10040, 10029, 10038, 10029].map(face).to_vec()));
    scene.start();
    for expected in [0.5, 1.7, 1.7, 0.5, 1.3] {
        let camera = camera(&scene).expect("a picture");
        let away = camera.eye.truncate().distance(Vec3::new(0.8, 0.0, 0.0).truncate());
        assert!((away - expected).abs() < 1e-4, "{away} instead of {expected}");
        scene.wait();
    }
}

#[test]
fn two_people_are_shown_over_a_shoulder_or_from_the_side() {
    let mut scene = scene(Game::K1, monologue(vec![seen("One.", 2), seen("Two.", 3), seen("Three.", 5)]));
    scene.start();
    // Two metres would double all of these. The picture is 0.3 of the way from the listener to the speaker.
    let (sin, cos) = 30_f32.to_radians().sin_cos();
    let [speaker, listener] = [HEAD - 0.1, HEAD - 0.05];
    let way = Vec3::new(1.0, 0.0, speaker - listener);
    let target = Vec3::new(0.0, 0.0, listener) + way * 0.3;
    let back = Vec3::new(cos, -sin, speaker - listener);
    let shoulder = camera(&scene).expect("a picture");
    assert!(is_near(shoulder.eye, target - back * 0.8 - back.normalize() * 0.15), "{shoulder:?}");

    scene.wait();
    let both = camera(&scene).expect("a picture");
    assert!(is_near(both.eye, Vec3::new(0.5, 1.5, HEAD - 0.2 + 0.3)), "{both:?}");
    scene.wait();
    assert_eq!(scene.shown(), says("Three."));
    assert_eq!(camera(&scene), Some(both), "a line can keep the picture");
}

/// An area with a camera that has the number 7. It stands two metres above the ground and looks north and a little down.
fn add_area_camera(scene: &mut Scene) {
    let mut camera = Struct::new(14);
    for (label, value) in [
        ("CameraID", Value::I32(7)),
        ("Position", Value::Vec3(Vec3::new(3.0, 4.0, 1.0))),
        ("Orientation", Value::Quat([1.0, 0.0, 0.0, 0.0])),
        ("Pitch", Value::F32(80.0)),
        ("Height", Value::F32(1.0)),
        ("FieldOfView", Value::F32(45.0)),
    ] {
        camera.set(label, value);
    }
    let mut area = Struct::new(u32::MAX);
    area.set("CameraList", Value::List(vec![camera]));
    scene.play.world.area.name = resref("area");
    scene.play.content.add(ResId::new(resref("area"), ResType::GIT), Gff::new(*b"GIT ", area).write());
}

#[test]
fn a_shot_can_be_that_of_a_security_camera() {
    let by_camera = |text: &str, effect: Option<i32>| {
        let mut line = seen(text, 6);
        (line.camera.id, line.camera.video_effect) = (7, effect);
        line
    };
    let talk = monologue(vec![by_camera("One.", Some(0)), by_camera("Two.", None), seen("Three.", 1)]);
    let computer = Dlg { kind: 1, ..monologue(vec![by_camera("One.", None), line("Two."), line("Three.")]) };
    for (game, file, is_kept, expected) in [
        // K1 leaves the effect when the next camera doesn't say anything.
        (Game::K1, &talk, false, [true, true, false]),
        (Game::K2, &talk, false, [true, false, false]),
        (Game::K2, &talk, true, [true, true, true]),
        (Game::K1, &computer, false, [true, false, false]),
        (Game::K2, &computer, false, [true, false, false]),
    ] {
        let mut scene = scene(game, file.clone());
        add_area_camera(&mut scene);
        scene.play.rows("videoeffects", "enablescannoise\nCAMERA 1");
        if is_kept {
            scene.play.printed(scene.guard, Code::new().int(0).call(Action::EnableVideoEffect));
        }
        scene.start();
        let mut shown = Vec::new();
        for _ in expected {
            shown.push(snapshot(&scene.play.world, &scene.play.content).video.is_some());
            scene.wait();
        }
        assert_eq!(shown, expected, "{game:?}, {}", file.kind);
        scene.choose(0);
        scene.play.step();
        assert_eq!((scene.shown(), snapshot(&scene.play.world, &scene.play.content).video), (Shown::Nothing, None));
    }
}

#[test]
fn a_line_or_a_script_shows_what_a_camera_of_the_area_sees() {
    let mut placed = seen("Look!", 6);
    placed.camera.id = 7;
    let mut scene = scene(Game::K1, monologue(vec![placed, seen("Hm.", 1)]));
    add_area_camera(&mut scene);
    scene.start();
    let picture = camera(&scene).expect("a picture");
    let (sin, cos) = 80_f32.to_radians().sin_cos();
    assert!(is_near(picture.eye, Vec3::new(3.0, 4.0, 2.0)) && picture.field_of_view == 45.0, "{picture:?}");
    assert!(is_near(picture.forward, Vec3::new(0.0, sin, -cos)), "{picture:?}");
    assert!(is_near(picture.up, Vec3::new(0.0, cos, sin)), "{picture:?}");

    scene.wait();
    let face = camera(&scene);
    assert_ne!(face, Some(picture));
    let switch = |number: i32| Code::new().int(number).call(Action::SetDialogPlaceableCamera);
    scene.play.printed(scene.guard, switch(8));
    assert_eq!(camera(&scene), face, "there is no such camera");
    scene.play.printed(scene.guard, switch(7));
    assert_eq!(camera(&scene), Some(picture));
}

/// A model whose camera flies a metre to the east in one second and then stays there.
fn camera_model() -> Model {
    let node = |name: &str, part: i16, parent: Option<usize>, position: Vec3| Node {
        name: name.into(),
        part,
        parent,
        position,
        orientation: Quat::IDENTITY,
        kind: NodeKind::Dummy,
        tracks: TrackSpan::default(),
    };
    let mut tracks = Tracks::default();
    let track = Track {
        property: Property::POSITION,
        additive: true,
        times: &[0.0, 1.0],
        keys: Keys::Vectors(&[Vec3::ZERO, Vec3::X]),
    };
    let span = tracks.add(&[track]);
    let clip = Clip {
        name: "CUT002W".into(),
        length: 2.0,
        transition: 0.0,
        nodes: vec![
            AnimationNode { part: 0, parent: None, tracks: TrackSpan::default() },
            AnimationNode { part: 1, parent: Some(0), tracks: span },
        ],
        tracks,
        events: Vec::new(),
    };
    Model {
        game: Game::K1,
        name: "flight".into(),
        supermodel: None,
        animation_scale: 1.0,
        class: ModelClass::Other,
        subclass: 0,
        fog: true,
        nodes: vec![node("flight", 0, None, Vec3::ZERO), node("camerahook", 1, Some(0), Vec3::Z * 5.0)],
        animation_root: 0,
        animations: vec![clip],
        rest: Tracks::default(),
    }
}

#[test]
fn a_camera_flies_and_the_next_line_can_wait_for_it() {
    let mut flight = seen("Zoom.", 4);
    (flight.camera.animation, flight.camera.field_of_view, flight.wait_flags) = (1201, 40.0, 1);
    let file = Dlg { camera_model: resref("flight"), ..monologue(vec![flight, line("Hm.")]) };
    let mut scene = scene(Game::K1, file);
    scene.play.content.insert_camera(resref("flight"), camera_model());
    scene.start();
    let start = camera(&scene).expect("a picture");
    assert_eq!((start.eye, start.forward, start.up), (Vec3::Z * 5.0, Vec3::NEG_Z, Vec3::Y));
    assert_eq!(start.field_of_view, 40.0);
    (0..30).for_each(|_| drop(scene.play.step()));
    assert!(is_near(camera(&scene).expect("a picture").eye, Vec3::new(0.5, 0.0, 5.0)));
    assert_eq!(scene.wait(), 90, "two seconds in all");
}

#[test]
fn a_line_can_wait_for_a_colour_and_for_its_actors() {
    let mut dark = line("Night.");
    dark.fade = Some(Fade { kind: 4, color: Vec3::ZERO, delay: 1.0, length: 2.0 });
    dark.wait_flags = 8;
    let mut scene = scene(Game::K1, monologue(vec![dark, line("Day.")]));
    scene.start();
    let covers = |scene: &Scene| scene.view().and_then(|view| view.fade).map_or(0.0, |fade| fade.opacity);
    (0..114).for_each(|_| drop(scene.play.step()));
    assert!((covers(&scene) - 0.5).abs() < 0.01, "{}", covers(&scene));
    assert_eq!(scene.wait(), 61);
    assert_eq!(covers(&scene), 0.0, "the next line has none");

    // Whoever has a model without the clip goes on with the gesture, and a script has to end it.
    let mut pleads = acts(line("Please..."), "OWNER", 10038);
    pleads.wait_flags = 4;
    let mut scene = self::scene(Game::K1, monologue(vec![pleads, line("Bye.")]));
    scene.start();
    (0..600).for_each(|_| drop(scene.play.step()));
    assert_eq!(scene.shown(), says("Please..."));
    let guard = scene.guard;
    animation::stop_acting(&mut scene.play.world, &scene.play.content, guard);
    assert_eq!(scene.wait(), 1);
}

#[test]
fn weapons_and_helmets_are_put_away_and_actors_get_other_clips() {
    let stunt = |participant: &str| Stunt { participant: participant.into(), model: resref("acrobat") };
    let file = Dlg {
        unequips_items: true,
        unequips_head: true,
        stunts: vec![stunt("PLAYER"), stunt("nobody")],
        ..monologue(vec![acts(line("Peace."), "third", 10038)])
    };
    let mut scene = scene(Game::K1, file);
    let [third, fourth] = ["third", "fourth"].map(|tag| scene.play.creature(tag, 3.0));
    let (guard, player) = (scene.guard, scene.player);
    scene.start();
    let dialogue = &scene.play.world.dialogue;
    let everybody = [guard, player, third, fourth];
    assert_eq!(everybody.map(|id| dialogue.hides_weapons(id)), [true, true, true, false]);
    assert_eq!(everybody.map(|id| dialogue.hides_headgear(id)), [true, true, true, false]);
    let stunt = |scene: &Scene, id| scene.play.world.objects.get(id).expect("it is there").animation.stunt();
    assert_eq!(everybody.map(|id| stunt(&scene, id)), [None, Some(resref("acrobat")), None, None]);
    scene.wait();
    scene.choose(0);
    scene.play.step();
    assert!(
        !scene.play.world.dialogue.hides_weapons(guard) && stunt(&scene, player).is_none(),
        "only for the conversation"
    );
}

#[test]
fn a_mouth_moves_as_long_as_the_voice_is_heard() {
    let voiced = DlgNode { voice: resref("voice"), delay: Some(3), ..line("Listen.") };
    let mut scene = scene(Game::K1, monologue(vec![voiced]));
    scene.play.content.insert_voice(resref("voice"), 1000);
    scene.start();
    let speech = |scene: &Scene| scene.play.world.dialogue.speech(scene.play.world.clock.now());
    assert_eq!(speech(&scene), Some((scene.guard, resref("voice"), scene.play.world.clock.step())));
    assert!(scene.play.output.sounds.contains(&SoundEvent::Line(Some(resref("voice")))));
    (0..60).for_each(|_| drop(scene.play.step()));
    assert_eq!(speech(&scene), None);
}

#[test]
fn a_long_text_is_shared_by_several_lines() {
    let mut scene =
        scene(Game::K1, monologue(vec![line("One ## two ## three"), line("Nobody reads this."), line("Nor this.")]));
    scene.start();
    assert_eq!(scene.shown(), says("One"));
    scene.wait();
    assert_eq!(scene.shown(), says("two"));
    scene.wait();
    assert_eq!(scene.shown(), says("three"));
}

#[test]
fn the_menu_shows_what_was_said() {
    let mut scene = scene(Game::K1, monologue(vec![line("Halt!")]));
    for (id, name) in [(scene.guard, "Guard"), (scene.player, "Me")] {
        scene.play.object(id).name.texts = vec![(0, name.as_bytes().to_vec())];
    }
    scene.start();
    scene.wait();
    scene.choose(0);
    let menu = view(&scene.play.world, &scene.play.content, &scene.play.output).menu;
    let said: Vec<(&str, &str)> = menu.talk.iter().map(|it| (it.speaker.as_str(), it.line.as_str())).collect();
    assert_eq!(said, [("Guard", "Halt!"), ("Me", "Hm.")]);
}

#[test]
fn a_line_brings_a_quest_forward() {
    let mut news = DlgNode { quest: "k_quest".into(), quest_state: 20, ..line("Listen.") };
    (news.plot, news.plot_experience) = (1, 0.25);
    let mut scene = scene(Game::K1, monologue(vec![news]));
    scene.play.add_rules();
    scene.play.rows("plot", "XP\n0 0\n1 101");
    scene.start();
    assert_eq!(scene.play.world.journal.state(b"k_quest"), 20);
    let player = scene.play.world.objects.get(scene.player).and_then(|player| player.creature());
    assert_eq!(player.map(|player| player.sheet.experience), Some(26), "a quarter, rounded up");
}
