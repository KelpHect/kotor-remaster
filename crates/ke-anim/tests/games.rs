//! Poses the models of whole games.
//!
//! The places in the scenes come from the animation code of both executables. It ran in an emulator, on the same files.

use std::collections::HashMap;
use std::sync::Arc;
use std::{env, thread};

use ke_anim::{Layer, Moment, Play, Playlist, Pose, Skeleton, Speech};
use ke_formats::model::Model;
use ke_formats::{Install, Lip, LipKey, ResId, ResRef, ResType};
use ke_math::{Affine3, Vec3};

fn install(variable: &str) -> Install {
    Install::open(env::var_os(variable).expect("the variable names an install")).expect("a whole install")
}

fn read(install: &Install, name: ResRef) -> Option<Model> {
    let mdl = install.find(ResId::new(name, ResType::MDL))?.read().expect("a readable file");
    let mdx = install.find(ResId::new(name, ResType::MDX)).map(|file| file.read().expect("a readable file"));
    Some(Model::read(&mdl, &mdx.unwrap_or_default()).unwrap_or_else(|error| panic!("{name}: {error}")))
}

/// A model with those it builds on.
fn skeleton(model: ResRef, find: impl Fn(ResRef) -> Option<Arc<Model>>) -> Skeleton {
    let model = find(model).expect("the model is there");
    let next = |model: &Arc<Model>| model.supermodel.and_then(&find);
    let supermodels: Vec<_> = std::iter::successors(next(&model), next).collect();
    Skeleton::new(model, &supermodels)
}

/// Where a node is in a step, after some clips have started.
struct Scene {
    model: &'static str,
    /// The step, the clip, whether it repeats, its layer and its speed.
    starts: &'static [(u64, &'static str, bool, Layer, f32)],
    /// The step in which a line starts, and its mouth shapes.
    speech: Option<(u64, &'static [(f32, u8)])>,
    step: u64,
    node: &'static str,
    place: [f32; 3],
}

const LOOP: bool = true;
const ONCE: bool = false;
const JAW: &[(f32, u8)] = &[(0.0, 2), (0.4, 9), (0.8, 5)];

fn compare(variable: &str, scenes: &[Scene]) {
    let install = install(variable);
    for Scene { model, starts, speech, step, node, place } in scenes {
        let name = ResRef::new(model).expect("a name of a file");
        let skeleton = skeleton(name, |name| read(&install, name).map(Arc::new));
        let mut playlist = Playlist::default();
        for (since, clip, looping, layer, speed) in *starts {
            let clip = skeleton.find_clip(clip).expect("the model has the clip");
            let play = Play { looping: *looping, layer: *layer, speed: *speed, ..skeleton.play(clip, *since) };
            playlist.start(&skeleton, play);
        }
        let lip = speech.map(|(since, keys)| {
            let keys: Vec<LipKey> = keys.iter().map(|(time, shape)| LipKey { time: *time, shape: *shape }).collect();
            (since, Lip { length: keys.last().map_or(0.0, |key| key.time), keys })
        });
        let speech = lip.as_ref().map(|(since, lip)| Speech { lip, since: *since });
        let mut places = vec![Affine3::IDENTITY; skeleton.model().nodes.len()];
        let moment = Moment { step: *step, fraction: 0.0 };
        Pose::new(&skeleton, playlist.plays(), speech, moment).places(&mut places);
        let ours = places[skeleton.find_node(node).expect("the model has the node")].translation;
        let theirs = Vec3::from_array(*place);
        let far = ours.distance(theirs);
        // The original leaves out turns of less than 0.0003 radians. At the end of a long arm that is some millimetres.
        assert!(
            far < 1e-3 * (1.0 + theirs.length()),
            "{model}, {node} in step {step}: {ours:?}, which is {far} m away from {place:?}"
        );
    }
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn k1_scenes_are_those_of_the_executable() {
    use Layer::{Base, Overlay};
    let fight: &[_] = &[(0, "run", LOOP, Base, 1.0), (30, "c2a1", ONCE, Base, 1.0)];
    #[rustfmt::skip]
    let scenes = [
        Scene { model: "n_commm", starts: &[(0, "pause1", LOOP, Base, 1.0), (60, "walk", LOOP, Base, 1.0)], speech: None, step: 66, node: "rhand", place: [0.2341, -0.0975, 0.8290] },
        Scene { model: "pmbbs", starts: fight, speech: None, step: 45, node: "rhand", place: [0.4238, 0.0642, 1.5337] },
        Scene { model: "pmbbs", starts: fight, speech: None, step: 38, node: "lfoot_g", place: [-0.1046, 0.2222, 0.1567] },
        Scene { model: "n_twilekf", starts: &[(0, "pause1", LOOP, Base, 1.0), (20, "tlknorm", LOOP, Overlay, 1.0)], speech: None, step: 75, node: "headhook", place: [0.0976, -0.0624, 1.4372] },
        Scene { model: "pfha01", starts: &[(0, "pause1", LOOP, Base, 1.0)], speech: Some((10, JAW)), step: 40, node: "f_jaw_g", place: [-0.0203, 0.0252, 0.1019] },
        Scene { model: "c_rancor", starts: &[(0, "cpause1", LOOP, Base, 1.0), (90, "cwalk", LOOP, Base, 0.8)], speech: None, step: 120, node: "ran_handr", place: [2.9944, 1.8818, 2.9708] },
        Scene { model: "dor_lma05", starts: &[(0, "opening1", ONCE, Base, 1.0)], speech: None, step: 25, node: "object02", place: [0.2235, -0.4200, 2.6089] },
        Scene { model: "w_dblsbr_001", starts: &[(0, "powerup", ONCE, Base, 1.0)], speech: None, step: 12, node: "plane276", place: [0.0002, 0.0, -0.0498] },
    ];
    compare("KOTOR_INSTALL", &scenes);
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn k2_scenes_are_those_of_the_executable() {
    use Layer::{Base, Overlay};
    #[rustfmt::skip]
    let scenes = [
        Scene { model: "n_commm", starts: &[(0, "pause1", LOOP, Base, 1.0), (60, "walk", LOOP, Base, 1.0)], speech: None, step: 66, node: "rhand", place: [0.2341, -0.0975, 0.8290] },
        Scene { model: "pmbem", starts: &[(0, "run", LOOP, Base, 1.0), (30, "c2a1", ONCE, Base, 1.0)], speech: None, step: 45, node: "lhand", place: [0.4282, 0.1426, 1.5401] },
        Scene { model: "n_twilekf", starts: &[(0, "pause1", LOOP, Base, 1.0), (20, "tlknorm", LOOP, Overlay, 1.0)], speech: None, step: 75, node: "headhook", place: [0.0980, -0.0624, 1.4372] },
        Scene { model: "pmha01", starts: &[(0, "pause1", LOOP, Base, 1.0)], speech: Some((10, JAW)), step: 40, node: "f_jaw_g", place: [-0.0018, -0.0065, 0.0971] },
        Scene { model: "c_bomabeast", starts: &[(0, "cpause1", LOOP, Base, 1.0), (90, "cwalk", LOOP, Base, 0.8)], speech: None, step: 130, node: "head_g", place: [0.0987, 0.5141, 0.7720] },
        Scene { model: "c_khoundb", starts: &[(0, "cpause1", LOOP, Base, 1.0), (30, "ctaunt", ONCE, Base, 1.0)], speech: None, step: 40, node: "tongue_05", place: [0.1412, 0.6086, 0.6550] },
        Scene { model: "dor_lda03", starts: &[(0, "opening1", ONCE, Base, 1.0)], speech: None, step: 25, node: "object01", place: [-0.0402, 0.0, 0.8029] },
        Scene { model: "w_dblsbr_003", starts: &[(0, "powerup", ONCE, Base, 1.0)], speech: None, step: 12, node: "plane291", place: [0.0002, 0.0, -0.0498] },
    ];
    compare("KOTOR2_INSTALL", &scenes);
}

/// Runs `work` for every item on all processors, and collects what it gives.
fn on_all<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let share = items.len().div_ceil(thread::available_parallelism().map_or(1, usize::from)).max(1);
    thread::scope(|scope| {
        let threads: Vec<_> =
            items.chunks(share).map(|items| scope.spawn(|| items.iter().map(&work).collect::<Vec<R>>())).collect();
        threads.into_iter().flat_map(|thread| thread.join().expect("no model fails")).collect()
    })
}

/// Poses every model of the base game in every clip it can play. Gives the numbers of models with clips and of clips.
fn pose_all(variable: &str) -> (usize, usize) {
    let install = install(variable);
    let names = install.resources().names(ResType::MDL);
    let models: HashMap<ResRef, Arc<Model>> =
        on_all(&names, |name| read(&install, *name).map(|model| (*name, Arc::new(model))))
            .into_iter()
            .flatten()
            .collect();
    let clips = on_all(&names, |name| {
        let skeleton = skeleton(*name, |name| models.get(&name).cloned());
        let mut places = vec![Affine3::IDENTITY; skeleton.model().nodes.len()];
        let mut clips = 0;
        for clip in skeleton.clips() {
            clips += 1;
            let play = Play { blend: 0.0, ..skeleton.play(clip, 0) };
            let end = skeleton.end(&play).expect("it doesn't repeat");
            for step in [1, end / 2, end] {
                let moment = Moment { step, fraction: 0.5 };
                Pose::new(&skeleton, &[play], None, moment).places(&mut places);
                let whole = places.iter().all(|place| {
                    place.translation.is_finite()
                        && place.to_rows().as_flattened().iter().all(|number| number.is_finite())
                });
                assert!(whole, "{name}, clip {}, step {step}: a node is nowhere", skeleton.clip(clip).name);
            }
        }
        clips
    });
    (clips.iter().filter(|clips| **clips > 0).count(), clips.iter().sum())
}

#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn every_clip_of_k1_gives_a_pose() {
    assert_eq!(pose_all("KOTOR_INSTALL"), (1255, 106_542));
}

#[test]
#[ignore = "needs KOTOR2_INSTALL"]
fn every_clip_of_k2_gives_a_pose() {
    assert_eq!(pose_all("KOTOR2_INSTALL"), (1487, 191_499));
}

/// Changes bytes in the models of creatures. What the reader still accepts must not stop a pose, whatever it looks like.
#[test]
#[ignore = "needs KOTOR_INSTALL"]
fn damaged_models_give_poses_too() {
    let install = install("KOTOR_INSTALL");
    let files: Vec<(Vec<u8>, Vec<u8>)> = ["s_female02", "n_commm", "c_rancor", "dor_lma05", "w_dblsbr_001", "pfha01"]
        .map(|name| {
            let name = ResRef::new(name).expect("a name of a file");
            let read = |kind| install.read(ResId::new(name, kind)).expect("a readable file");
            (read(ResType::MDL), read(ResType::MDX))
        })
        .into();
    let mut seed = 1_u64;
    let mut random = |end: usize| {
        // The generator of Knuth's MMIX. Its upper bits are the better ones.
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % end
    };
    let mut posed = 0;
    for round in 0..1500 {
        let (mdl, mdx) = &files[round % files.len()];
        let mut mdl = mdl.clone();
        for _ in 0..=random(12) {
            let place = random(mdl.len());
            let value = [0, 0x7f, 0x80, 0xff, random(256) as u8][random(5)];
            mdl[place..].iter_mut().take(1 + 3 * random(2)).for_each(|byte| *byte = value);
        }
        let Ok(model) = Model::read(&mdl, mdx) else { continue };
        posed += 1;
        let skeleton = Skeleton::new(Arc::new(model), &[]);
        let mut playlist = Playlist::default();
        let lip =
            Lip { length: 1.0, keys: JAW.iter().map(|(time, shape)| LipKey { time: *time, shape: *shape }).collect() };
        let mut places = vec![Affine3::IDENTITY; skeleton.model().nodes.len()];
        for (number, clip) in (0..).zip(skeleton.clips().take(20)) {
            let layer = if number % 3 == 2 { Layer::Overlay } else { Layer::Base };
            playlist.start(&skeleton, Play { looping: number % 2 == 0, layer, ..skeleton.play(clip, number * 9) });
            let moment = Moment { step: number * 9 + 5, fraction: 0.5 };
            Pose::new(&skeleton, playlist.plays(), Some(Speech { lip: &lip, since: 30 }), moment).places(&mut places);
            assert!(playlist.plays().iter().flat_map(|play| skeleton.events(play, moment.step)).count() < 10_000);
        }
    }
    assert!(posed > 500, "{posed} damaged models were still read");
}
