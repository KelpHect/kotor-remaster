//! What somebody looks like: bodies, clothes, heads, and what is in the hands.

use std::collections::{BTreeMap, BTreeSet};

use crate::common::goods::{ARMOR, PISTOL, ROBE, SWORD, fighter};
use crate::common::talks::{Scene, dlg, line, to};
use crate::common::{Code, Play, begin, install, load, resref};
use ke_formats::dlg::{Dlg, DlgAnimation, DlgNode, Stunt};
use ke_formats::model::{Clip, ClipList};
use ke_formats::{Game, ResId, ResRef, ResType, Resources};
use ke_frame::{Attachment, Command, FigureView, Instance, Motion, ObjectId, Place, SoundEvent, Speech, StepInput};
use ke_game::animation;
use ke_game::appearance::{Clothes, Face, Guise, figure};
use ke_game::{Content, Output, item, snapshot, step, view};
use ke_rules::{Alignment, BaseItemId};
use ke_script::Action;

/// The row of the lightsaber in the made-up table.
const SABER: i32 = 8;
const BODY: i32 = 1;
const RIGHT: i32 = 4;

/// A person with a head and many clothes, and a creature in one piece.
fn world(game: Game) -> Play {
    let mut play = Play::with_rules(game);
    let columns = "moverate perspace creperspace height driveaccl drivemaxspeed driveanimwalk driveanimrun modeltype race \
                   racetex modela texa texaevil modelb texb texbevil modeld texd texdevil modeli texi normalhead \
                   backuphead envmap hitradius";
    let person = "PLAYER 0.35 0.4 1.6 50 5.4 1.7 5.4 B p_race **** p_a t_a t_adark p_b t_b t_bdark p_d t_d t_ddark p_i \
                  t_i 1 2 DEFAULT 0.25";
    let creature = "PLAYER 0.35 0.4 1.6 50 5.4 1.7 5.4 S n_droid t_droid **** **** **** **** **** **** **** **** **** \
                    **** **** **** **** cm_gold 0.25";
    play.table("appearance", &format!("2DA V2.0\n\n{columns}\n0 {person}\n1 {creature}\n"));
    let heads = "head alttexture headtexvvve headtexvve headtexve headtexe\n0 h_nobody **** **** **** **** ****\n\
                 1 h_usual **** t_dark3 t_dark2 t_dark1 t_dark0\n2 h_second t_other **** **** **** ****\n";
    play.table("heads", &format!("2DA V2.0\n\n{heads}"));
    let rows = (0..=567).map(|row| match row {
        6 => format!("{row} pause1 1 1 1 0\n"),
        47 => format!("{row} unlock 1 0 0 1 1\n"),
        296 => format!("{row} powerup 1 0 0 1\n"),
        297 => format!("{row} powered 1 0 1 0\n"),
        298 => format!("{row} powerdown 1 0 0 1\n"),
        132 => format!("{row} whirl 1 0 0 1\n"),
        133 => format!("{row} ready 1 0 1 0\n"),
        356 => format!("{row} off 1 0 1 0\n"),
        377 => format!("{row} whirl_on_top 1 0 0 0\n"),
        567 => format!("{row} roll 1 0 0 1\n"),
        _ => format!("{row} **** 0 0 0 0\n"),
    });
    let rows: String = rows.collect();
    play.table(
        "animations",
        &format!("2DA V2.0\n\nname stationary pause looping fireforget hideequippeditems\n{rows}"),
    );
    for texture in ["t_a01", "t_adark01", "t_b01", "t_bdark01", "t_d01", "t_d03", "t_ddark01", "t_i01"] {
        play.content.insert_texture(resref(texture));
    }
    for texture in ["t_dark3", "t_dark1", "t_other", "t_droid"] {
        play.content.insert_texture(resref(texture));
    }
    let clip = |(name, length): (&str, f32)| Clip { name: name.into(), length, transition: 0.0, events: Vec::new() };
    let clips = [("powerup", 0.8), ("powered", 0.0), ("powerdown", 0.4), ("off", 0.0)].map(clip);
    play.content.insert_clips(resref("w_saber_001"), ClipList { supermodel: None, clips: clips.to_vec() });
    play
}

fn name(name: Option<ResRef>) -> String {
    name.map(|name| name.to_string()).unwrap_or_default()
}

/// The model and texture of the body and of the head.
fn looks(content: &Content, guise: Guise) -> [String; 4] {
    let FigureView { model, texture, attachments } = figure(content, &guise).expect("it has a body");
    let head = attachments.first().map(|head| [head.model.to_string(), name(head.texture)]).unwrap_or_default();
    let [head, face] = head;
    [model.to_string(), name(texture), head, face]
}

#[test]
fn clothes_are_bodies_with_textures_of_their_own() {
    let play = world(Game::K1);
    let wearing =
        |body, texture| looks(&play.content, Guise { clothes: Some(Clothes { body, texture }), ..Guise::default() });
    assert_eq!(looks(&play.content, Guise::default()), ["p_a", "t_a01", "h_usual", ""]);
    assert_eq!(wearing(4, 3), ["p_d", "t_d03", "h_usual", ""]);
    assert_eq!(wearing(4, 7), ["p_d", "t_d01", "h_usual", ""], "without the texture it has the first one");
    assert_eq!(wearing(0, 0), ["p_a", "t_a01", "h_usual", ""]);
    let droid = looks(&play.content, Guise { appearance: 1, ..Guise::default() });
    assert_eq!(droid, ["n_droid", "t_droid", "", ""]);
    assert_eq!(figure(&play.content, &Guise { appearance: 7, ..Guise::default() }), None);
}

#[test]
fn some_have_another_head_and_something_before_it() {
    let play = world(Game::K2);
    let with = |head, is_second| Guise { face: Face { head, is_second }, ..Guise::default() };
    assert_eq!(looks(&play.content, with(None, true))[2..], ["h_second", "t_other"]);
    assert_eq!(looks(&play.content, with(Some(0), true))[2..], ["h_nobody", ""], "the template goes first");
    let figure = figure(&play.content, &Guise { mask: Some(resref("i_mask_001")), ..Guise::default() });
    let head = &figure.expect("a body").attachments[0];
    let mask = Attachment { model: resref("i_mask_001"), node: "gogglehook", ..Attachment::default() };
    assert_eq!((head.node, head.follows, &head.attachments[..]), ("headhook", true, &[mask][..]));
}

/// K1 0x006afda0.
#[test]
fn the_character_sheet_shows_faces_without_masks() {
    let mut play = world(Game::K1);
    let hero = play.hero();
    let mask = item::Look { base: BaseItemId(6), model: 1, texture: 0 };
    play.object(hero).creature_mut().expect("a creature").goods.mask = Some(mask);
    let head = |attachments: Vec<Attachment>| attachments.into_iter().next().expect("a head");
    assert_eq!(head(play.picture(hero).attachments).attachments.len(), 1);
    let person = view(&play.world, &play.content, &play.output).menu.people[0].clone();
    assert_eq!(head(person.figure.expect("a figure").attachments).attachments, []);
}

/// K1 0x00698150, K2 0x0085d430.
#[test]
fn the_dark_side_shows_in_face_and_clothes() {
    let play = world(Game::K1);
    let fallen = |play: &Play, alignment, clothes: Option<u8>| {
        let clothes = clothes.map(|body| Clothes { body, texture: 1 });
        let [_, body, _, face] =
            looks(&play.content, Guise { alignment: Alignment::new(alignment), clothes, ..Guise::default() });
        format!("{body} {face}")
    };
    let course = [50, 40, 31, 30, 21, 20, 11, 10, 0].map(|alignment| fallen(&play, alignment, None));
    // The game has no textures for the first step and the third.
    let expected = ["t_a01 ", "t_a01 ", "t_a01 ", "t_adark01 t_dark1", "t_adark01 t_dark1"];
    assert_eq!(course[..5], expected);
    assert_eq!(course[5..], ["t_adark01 ", "t_adark01 ", "t_adark01 t_dark3", "t_adark01 t_dark3"]);
    assert_eq!(fallen(&play, 0, Some(2)), "t_b01 t_dark3", "clothes stay as they are");
    let play = world(Game::K2);
    let bodies = [None, Some(1), Some(2), Some(4)].map(|clothes| fallen(&play, 40, clothes));
    assert_eq!(bodies, ["t_adark01 ", "t_a01 ", "t_bdark01 ", "t_ddark01 "]);
    assert_eq!(fallen(&play, 41, None), "t_a01 ");
}

impl Play {
    fn picture(&self, id: ObjectId) -> Instance {
        let picture = snapshot(&self.world, &self.content);
        picture.instances.into_iter().find(|instance| instance.object == id).expect("it is in the picture")
    }

    /// The clips of what is in the right hand.
    fn blade(&self, id: ObjectId) -> Vec<String> {
        let held = self.picture(id).attachments.into_iter().find(|held| held.node == "rhand");
        let motions = held.expect("something in the hand").motions;
        motions.iter().filter(|motion| motion.cut.is_none()).map(|motion| motion.clip.to_string()).collect()
    }

    fn sounds(&mut self) -> Vec<String> {
        let sounds = self.output.sounds.iter().map(|event| match event {
            SoundEvent::Play(sound) => sound.name.to_string(),
            SoundEvent::Start(_, sound) => format!("start {}", sound.name),
            SoundEvent::Stop(_) => "stop".to_owned(),
            other => format!("{other:?}"),
        });
        sounds.collect()
    }
}

#[test]
fn everybody_shows_what_it_wears_and_holds() {
    let mut play = world(Game::K1);
    play.uti("armor", ARMOR, &[]);
    play.uti("robe", ROBE, &[]);
    play.uti("sword", SWORD, &[]);
    let soldier = play.fighter("soldier", 0.0);
    play.step();
    let look = |play: &Play| {
        let Instance { model, attachments, .. } = play.picture(soldier);
        let hangs: Vec<_> = attachments.iter().map(|part| format!("{} {}", part.node, part.model)).collect();
        (model.to_string(), hangs)
    };
    assert_eq!(look(&play), ("p_a".into(), vec!["headhook h_usual".into()]));
    for (template, slot) in [("armor", BODY), ("sword", RIGHT)] {
        let item = play.give(soldier, template, 1);
        play.put_on(soldier, item, slot);
    }
    play.step();
    let armed = vec!["headhook h_usual".to_owned(), "rhand w_sword_001".to_owned()];
    assert_eq!(look(&play), ("p_d".into(), armed));
    let robe = play.give(soldier, "robe", 1);
    play.put_on(soldier, robe, BODY);
    play.step();
    assert_eq!(look(&play).0, "p_i");

    // Whoever opens a lock needs both hands.
    animation::set(&mut play.world, &play.content, soldier, animation::Animation(47), 1.0);
    play.step();
    assert_eq!(look(&play).1, ["headhook h_usual"]);
    (0..120).for_each(|_| drop(play.step()));
    assert_eq!(look(&play).1.len(), 2);
}

#[test]
fn a_blade_is_lit_for_a_fight_and_when_a_script_says_so() {
    let mut play = world(Game::K1);
    play.uti("saber", SABER, &[("ModelVariation", ke_formats::gff::Value::U8(1))]);
    let jedi = play.fighter("jedi", 0.0);
    let saber = play.give(jedi, "saber", 1);
    play.step();
    play.put_on(jedi, saber, RIGHT);
    assert_eq!(play.blade(jedi), ["powerup"], "whoever takes it into the hand lights it");
    (0..60).for_each(|_| drop(play.step()));
    assert_eq!(play.blade(jedi), ["powered"]);

    let ready = |play: &mut Play, is_ready| {
        animation::set_ready(&mut play.world, &play.content, jedi, is_ready);
        play.step();
    };
    ready(&mut play, true);
    assert_eq!((play.blade(jedi), play.sounds()), (vec!["powered".to_owned()], vec![]), "it is lit already");
    ready(&mut play, false);
    assert_eq!((play.blade(jedi), play.sounds()), (vec!["powerdown".into()], vec!["stop".into(), "saber_down".into()]));
    (0..60).for_each(|_| drop(play.step()));
    assert_eq!(play.blade(jedi), ["off"]);
    ready(&mut play, true);
    assert_eq!(
        (play.blade(jedi), play.sounds()),
        (vec!["powerup".into()], vec!["start saber_hum".into(), "saber_up".into()])
    );

    // A script decides: off, at once, whatever the fight says.
    let power = |override_, on, slowly| {
        Code::new().int(slowly).int(on).int(override_).object(0).call(Action::SetLightsaberPowered)
    };
    play.printed(jedi, power(1, 0, 0));
    assert_eq!((play.blade(jedi), play.sounds()), (vec!["off".to_owned()], vec!["stop".to_owned()]));
    ready(&mut play, false);
    ready(&mut play, true);
    assert_eq!(play.blade(jedi), ["off"]);
    play.printed(jedi, power(0, 0, 0));
    ready(&mut play, false);
    ready(&mut play, true);
    assert_eq!(play.blade(jedi), ["powerup"]);
}

#[test]
fn whoever_was_there_before_holds_a_blade_that_is_out() {
    let mut play = world(Game::K1);
    play.uti("saber", SABER, &[("ModelVariation", ke_formats::gff::Value::U8(1))]);
    let jedi = play.fighter("jedi", 0.0);
    let saber = play.give(jedi, "saber", 1);
    play.put_on(jedi, saber, RIGHT);
    ke_game::area::leave(&mut play.world, jedi);
    ke_game::area::enter(&mut play.world, jedi, ke_game::area::Arrival::Quiet);
    play.step();
    assert_eq!((play.blade(jedi), play.sounds()), (vec!["off".to_owned()], vec![]));
}

/// The clips of the body, each with whether it plays on top.
fn clips(play: &Play, id: ObjectId) -> Vec<(String, bool)> {
    let motions = play.picture(id).motions;
    motions
        .iter()
        .filter(|motion| motion.cut.is_none())
        .map(|motion| (motion.clip.to_string(), motion.overlay))
        .collect()
}

/// K2 0x0066b8a0.
#[test]
fn a_script_of_k2_lets_somebody_whirl_the_weapon() {
    let mut play = world(Game::K2);
    play.uti("saber", SABER, &[("ModelVariation", ke_formats::gff::Value::U8(1))]);
    let jedi = play.fighter("jedi", 0.0);
    play.step();
    let whirl = || Code::new().object(0).call(Action::CreatureFlourishWeapon);
    play.printed(jedi, whirl());
    assert_eq!(clips(&play, jedi), [("pause1".to_owned(), false)], "there is nothing to whirl");

    let saber = play.give(jedi, "saber", 1);
    play.put_on(jedi, saber, RIGHT);
    let dark = Code::new().int(0).int(0).int(1).object(0).call(Action::SetLightsaberPowered);
    play.printed(jedi, dark);
    play.printed(jedi, Code::new().int(0).int(0).int(0).object(0).call(Action::SetLightsaberPowered));
    assert_eq!(play.blade(jedi), ["off"]);
    play.printed(jedi, whirl());
    assert_eq!((clips(&play, jedi), play.blade(jedi)), (vec![("whirl".to_owned(), false)], vec!["powerup".to_owned()]));
    let is_ready = |play: &Play| {
        play.world
            .objects
            .get(jedi)
            .and_then(|object| object.creature())
            .is_some_and(|creature| creature.manner.is_ready())
    };
    assert!(is_ready(&play));
    (0..92).for_each(|_| drop(play.step()));
    assert_eq!(clips(&play, jedi), [("ready".to_owned(), false)], "it takes a second and a half");

    // A roll goes on top of whatever the body does.
    play.printed(jedi, Code::new().int(123).object(0).call(Action::PlayOverlayAnimation));
    assert!(clips(&play, jedi).contains(&("roll".to_owned(), true)), "{:?}", clips(&play, jedi));
    let before = clips(&play, jedi);
    play.printed(jedi, Code::new().int(124).object(0).call(Action::PlayOverlayAnimation));
    assert_eq!(clips(&play, jedi), before, "the scripts have only one of them");
}

/// K1 0x005f4460.
#[test]
fn the_player_whirls_blades_and_nothing_else() {
    let mut play = world(Game::K1);
    play.uti("sword", SWORD, &[]);
    play.uti("pistol", PISTOL, &[]);
    let hero = play.hero();
    play.step();
    let mut whirl_with = |template: &str| {
        let weapon = play.give(hero, template, 1);
        play.put_on(hero, weapon, RIGHT);
        play.step_with(vec![Command::Flourish]);
        clips(&play, hero).remove(0).0
    };
    assert_eq!(whirl_with("pistol"), "pause1");
    assert_eq!(whirl_with("sword"), "whirl");
}

/// K1 0x005a0ba0, 0x005a0d10, 0x0062c620, 0x0062c6f0.
#[test]
fn an_actor_has_empty_hands_a_bare_head_a_moving_mouth_and_the_clips_of_another_model() {
    let mut scene = Scene::on(world(Game::K1));
    let guard = scene.guard;
    let clip = |name: &str| Clip { name: name.into(), length: 2.0, transition: 0.25, events: Vec::new() };
    for (model, name) in [("p_a", "pause1"), ("acrobat", "cut012wl")] {
        let list = ClipList { supermodel: None, clips: vec![clip(name)] };
        scene.play.content.insert_clips(resref(model), list);
    }
    scene.play.content.insert_voice(resref("voice"), 1000);
    let mut jump = DlgNode { voice: resref("voice"), delay: Some(3), links: vec![to(0)], ..line("Hop!") };
    jump.animations.push(DlgAnimation { participant: "OWNER".into(), animation: 1611 });
    let file = Dlg {
        unequips_items: true,
        unequips_head: true,
        stunts: vec![Stunt { participant: "OWNER".into(), model: resref("acrobat") }],
        ..dlg(vec![to(0)], vec![jump], vec![line("Hm.")])
    };
    scene.play.content.insert(ResId::new(resref("talk"), ResType::DLG), file);
    scene.play.uti("sword", SWORD, &[]);
    let object = scene.play.object(guard);
    (object.hit_points, object.max_hit_points) = (10, 10);
    object.creature_mut().expect("a creature").sheet = fighter();
    let sword = scene.play.give(guard, "sword", 1);
    scene.play.put_on(guard, sword, RIGHT);
    let goods = &mut scene.play.object(guard).creature_mut().expect("a creature").goods;
    goods.mask = Some(item::Look { base: BaseItemId(SWORD as u16), model: 1, texture: 1 });
    scene.play.step();
    let hangs = |scene: &Scene| {
        let parts = scene.play.picture(guard).attachments;
        parts.iter().map(|part| (part.node.to_string(), part.attachments.len())).collect::<Vec<_>>()
    };
    let armed = [("headhook".to_owned(), 1), ("rhand".to_owned(), 0)];
    assert_eq!(hangs(&scene), armed);

    scene.start();
    let step = scene.play.world.clock.step();
    let Instance { clips_of, speech, motions, place, .. } = scene.play.picture(guard);
    assert_eq!(hangs(&scene), [("headhook".to_owned(), 0)]);
    assert_eq!((clips_of, speech), (Some(resref("acrobat")), Some(Speech { lip: resref("voice"), since: step })));
    assert_eq!(motions.last().map(|motion| (motion.clip, motion.since)), Some((resref("cut012wl"), step)));
    assert_eq!(place, Place::default(), "the clip moves it through the area");

    scene.wait();
    scene.choose(0);
    scene.play.step();
    let step = scene.play.world.clock.step();
    let Instance { clips_of, speech, motions, .. } = scene.play.picture(guard);
    assert_eq!((hangs(&scene), clips_of, speech), (armed.to_vec(), None, None));
    let [Motion { clip, since, blend, .. }] = motions[..] else { panic!("{motions:?}") };
    assert_eq!((clip, since, blend), (resref("pause1"), step, 0.0));
}

/// Looks up in the files of a game what its pictures name.
struct Files<'a> {
    resources: &'a Resources,
    models: BTreeMap<ResRef, Option<ClipList>>,
}

impl Files<'_> {
    /// Whether a model has a clip or can do without: when neither it nor a model that it builds on has the clip, the last of
    /// them shows its `default`.
    fn has_clip(&mut self, model: ResRef, clip: ResRef) -> bool {
        let mut next = Some(model);
        // Some models build on themselves.
        for _ in 0..8 {
            let Some(name) = next else { break };
            let list = self.models.entry(name).or_insert_with(|| {
                let id = ResId::new(name, ResType::MDL);
                let resource = self.resources.find(id)?;
                Some(ClipList::read(&resource.read().expect("a file")).expect("a model"))
            });
            let Some(list) = list else { break };
            let has = |name: &str| list.clips.iter().any(|one| one.name.eq_ignore_ascii_case(name));
            if has(clip.as_str()) || list.supermodel.is_none() && has("default") {
                return true;
            }
            next = list.supermodel;
        }
        false
    }

    /// What a part of the picture names although it isn't there.
    fn missing(&mut self, model: ResRef, textures: &[Option<ResRef>], motions: &[Motion]) -> Vec<String> {
        if self.resources.find(ResId::new(model, ResType::MDL)).is_none() {
            return vec![format!("model {model}")];
        }
        let textures = textures.iter().flatten().filter(|texture| self.resources.find_texture(**texture).is_none());
        let mut missing: Vec<String> = textures.map(|texture| format!("texture {texture} of {model}")).collect();
        let clips = motions.iter().map(|motion| motion.clip).filter(|clip| !self.has_clip(model, *clip));
        missing.extend(clips.map(|clip| format!("clip {clip} of {model}")));
        missing
    }

    fn missing_in(&mut self, attachments: &[Attachment]) -> Vec<String> {
        let mut missing = Vec::new();
        for part in attachments {
            missing.extend(self.missing(part.model, &[part.texture, part.environment], &part.motions));
            missing.extend(self.missing_in(&part.attachments));
        }
        missing
    }
}

/// Lets every module live for some seconds. The game has everything that the pictures name, and everybody moves except for
/// these models, which have no clip for what they do.
fn look_everywhere(variable: &str, still: &[&str]) {
    let install = install(variable);
    let mut without_motion = BTreeSet::new();
    for name in install.modules().expect("the modules") {
        let content = load(&install, name.as_str());
        let mut world = begin(&content, name.as_str());
        let mut resources = install.resources().clone();
        resources.mount_module(name, None).expect("the module");
        let mut files = Files { resources: &resources, models: BTreeMap::new() };
        let mut missing = BTreeSet::new();
        let mut output = Output::default();
        for number in 0..600 {
            step(&mut world, &content, &StepInput::default(), &mut output);
            if number % 20 != 5 {
                continue;
            }
            for instance in snapshot(&world, &content).instances {
                let textures = [instance.texture, instance.environment];
                let own = |motion: &Motion| !instance.clips_of.is_some_and(|model| files.has_clip(model, motion.clip));
                let motions: Vec<Motion> = instance.motions.iter().copied().filter(own).collect();
                missing.extend(files.missing(instance.model, &textures, &motions));
                missing.extend(files.missing_in(&instance.attachments));
                let is_creature = world.objects.get(instance.object).is_some_and(|object| object.creature().is_some());
                // Mines show nothing before their first turn.
                if number > 60
                    && instance.motions.is_empty()
                    && (is_creature || files.has_clip(instance.model, resref("default")))
                {
                    without_motion.insert(instance.model.to_string());
                }
            }
        }
        assert!(missing.is_empty(), "{name}: {missing:?}");
    }
    assert_eq!(without_motion.iter().map(String::as_str).collect::<Vec<_>>(), still);
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn the_first_game_has_everything_that_its_pictures_name() {
    look_everywhere("KOTOR_INSTALL", &["c_turret01", "c_turret02"]);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn the_second_game_has_everything_that_its_pictures_name() {
    let turrets = ["c_turret01", "c_turret01b", "c_turret02", "c_turret03"];
    // Two of the last beasts stand in a second way that their model doesn't have.
    let others = ["c_verkaal", "stuntsaberr"];
    look_everywhere("KOTOR2_INSTALL", &[&["c_tankdroid"], &turrets[..], &others].concat());
}
