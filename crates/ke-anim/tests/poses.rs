//! Compares poses with what the original's way gives, on a small made-up figure.

mod made_up;

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Arc;

use ke_anim::{ClipId, Layer, Look, Moment, Play, Playlist, Pose, STEPS_PER_SECOND, Skeleton, Speech, attach, skin};
use ke_formats::model::{Animation, Keys, Property, Skin, SkinBone, Track};
use ke_formats::{Lip, LipKey};
use ke_math::{Affine3, Quat, Vec3};
use made_up::{CLOAK, Frames, HAND, HIP, JAW, NECK, clip, model};

/// A figure that walks, sits down, waves, flinches and talks, on top of one with longer legs and more clips.
fn figure() -> Skeleton {
    let walk = vec![
        (
            HIP,
            vec![
                Frames::Position(vec![(0.0, Vec3::ZERO), (0.4, Vec3::new(0.0, 0.0, 0.1)), (1.0, Vec3::ZERO)]),
                Frames::Turn(vec![(0.0, -0.3), (0.5, 0.3), (1.0, -0.3)]),
            ],
        ),
        (HAND, vec![Frames::Turn(vec![(0.0, 0.0), (0.25, 1.0), (0.75, -1.0), (1.0, 0.0)])]),
        (NECK, vec![Frames::Turn(vec![(0.0, 0.1)])]),
        (JAW, vec![Frames::Turn(vec![(0.0, 0.0)])]),
    ];
    let sit = vec![
        (
            HIP,
            vec![
                Frames::Position(vec![(0.0, Vec3::ZERO), (0.5, Vec3::new(0.0, -0.2, -0.6))]),
                Frames::Turn(vec![(0.0, 0.0), (0.5, 0.2)]),
            ],
        ),
        (HAND, vec![Frames::Turn(vec![(0.0, 0.0), (0.5, 1.4)]), Frames::Alpha(vec![(0.0, 1.0), (0.5, 0.2)])]),
        (NECK, vec![Frames::Scale(vec![(0.0, 1.0), (0.5, 1.5)])]),
    ];
    let wave = vec![(
        HAND,
        vec![
            Frames::Position(vec![(0.0, Vec3::ZERO), (0.3, Vec3::Z)]),
            Frames::Turn(vec![(0.0, -1.0), (0.3, 1.5), (0.7, 0.5)]),
        ],
    )];
    let flinch = vec![(NECK, vec![Frames::Turn(vec![(0.0, 0.0), (0.1, 0.8), (0.2, 0.0)])])];
    let hold = vec![(NECK, vec![Frames::Turn(vec![(0.0, -0.5)])])];
    let events = [(0.0, "start"), (0.5, "left"), (1.0, "right")];
    let own = vec![
        clip("Walk", 1.0, 0.25, &events, walk),
        clip("sit", 0.5, 0.1, &[(0.5, "down")], sit),
        clip("wave", 0.7, 0.2, &[], wave),
        clip("flinch", 0.2, 0.1, &[], flinch),
        clip("hold", 0.0, 0.25, &[], hold),
        clip("spin", 1.0, 0.0, &[], vec![(HAND, vec![Frames::Turn(vec![(0.0, PI - 0.1), (1.0, -PI + 0.1)])])]),
    ];
    let run = vec![
        (HIP, vec![Frames::Position(vec![(0.0, Vec3::Y), (0.3, Vec3::NEG_Y), (0.6, Vec3::Y)])]),
        (HAND, vec![Frames::Turn(vec![(0.0, 1.3), (0.3, -1.2), (0.6, 1.3)])]),
    ];
    let talk = vec![(
        JAW,
        vec![
            Frames::Turn((0..=16).map(|shape| (shape as f32 / 32.0, shape as f32 * 0.1)).collect()),
            Frames::Position(vec![(0.0, Vec3::ZERO), (0.5, Vec3::Y)]),
        ],
    )];
    let base = vec![
        clip("run", 0.6, 0.25, &[], run),
        clip("talk", 0.5, 0.25, &[], talk),
        clip("walk", 9.0, 0.0, &[], Vec::new()),
    ];
    let last = vec![clip("default", 0.0, 0.0, &[], Vec::new())];
    Skeleton::new(model("figure", 1.5, own), &[model("base", 2.0, base), model("last", 1.0, last)])
}

fn find(skeleton: &Skeleton, name: &str) -> ClipId {
    skeleton.find_clip(name).unwrap_or_else(|| panic!("the figure has the clip {name}"))
}

fn at(step: u64) -> Moment {
    Moment { step, fraction: 0.0 }
}

fn places(skeleton: &Skeleton, plays: &[Play], speech: Option<Speech<'_>>, moment: Moment) -> Vec<Affine3> {
    let mut places = vec![Affine3::IDENTITY; skeleton.model().nodes.len()];
    Pose::new(skeleton, plays, speech, moment).places(&mut places);
    places
}

/// The largest distance between two poses, over a few points around every node.
fn distance(a: &[Affine3], b: &[Affine3]) -> f32 {
    let points = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::Z];
    let pairs =
        a.iter().zip(b).flat_map(|(a, b)| points.map(|point| (a.transform_point3(point), b.transform_point3(point))));
    pairs.map(|(a, b)| a.distance(b)).fold(0.0, f32::max)
}

/// The values of a node that clips change.
#[derive(Clone, Copy)]
struct Values {
    position: Vec3,
    turn: Quat,
    scale: f32,
    alpha: f32,
}

/// The way of the original: a list of runs, and values that every frame changes a little (K1 0x00485bd0, 0x00486670).
struct Original<'a> {
    skeleton: &'a Skeleton,
    /// The base, then the overlays, each from old to new.
    runs: Vec<Run>,
    values: Vec<Values>,
}

#[derive(Clone)]
struct Run {
    play: Play,
    time: f64,
    weight: f64,
    done: bool,
}

impl<'a> Original<'a> {
    fn new(skeleton: &'a Skeleton) -> Self {
        let model = skeleton.model();
        let at_rest = model.nodes.iter().map(|node| {
            let alpha = model.rest_tracks(node).find(|track| track.property == Property::ALPHA);
            let alpha = alpha.map_or(1.0, |track| {
                sample(&track, 0.0, |keys, i| if let Keys::Scalars(keys) = keys { keys[i] } else { 0.0 }, mix)
            });
            Values { position: node.position, turn: node.orientation, scale: 1.0, alpha }
        });
        Self { skeleton, runs: Vec::new(), values: at_rest.collect() }
    }

    fn start(&mut self, play: Play) {
        let mut run =
            Run { play, time: play.from.into(), weight: if play.blend > 0.0 { 0.0 } else { 1.0 }, done: false };
        // For one frame a run that has ended is still in the list, and the original would wake it up instead of starting
        // anew. That is left out.
        self.runs.retain(|old| !old.done);
        if let Some(place) = self.runs.iter().position(|old| old.play.clip == play.clip) {
            let old = self.runs.remove(place);
            run = Run { play: Play { blend: old.play.blend, ..play }, done: false, ..old };
        }
        if play.layer == Layer::Base {
            self.runs.retain(|old| old.play.layer != Layer::Base);
        }
        let place = self.runs.partition_point(|old| old.play.layer <= play.layer);
        self.runs.insert(place, run);
    }

    fn fade_out(&mut self, clip: ClipId, now: u64) {
        for run in self.runs.iter_mut().filter(|run| run.play.clip == clip) {
            run.play.fade = Some(now);
            run.play.looping = false;
        }
    }

    fn frame(&mut self) {
        let step = 1.0 / f64::from(STEPS_PER_SECOND);
        self.runs.retain(|run| !run.done);
        for run in &mut self.runs {
            let clip = self.skeleton.clip(run.play.clip);
            let (speed, length, blend) = (f64::from(run.play.speed), f64::from(clip.length), f64::from(run.play.blend));
            run.time += step * speed;
            // Rounding must not decide whether the end is reached.
            let (before, after) = (run.time < -1e-6, run.time > length + 1e-6);
            if run.play.looping {
                run.time = if before {
                    (run.time + length).max(0.0)
                } else if after {
                    (run.time - length).min(length)
                } else {
                    run.time
                };
            } else {
                run.time = run.time.clamp(0.0, length);
                if before || after || run.play.fade.is_some() {
                    run.weight -= if blend > 0.0 { 2.0 * step / blend } else { 2.0 };
                    if run.weight <= -1e-7 {
                        run.done = true;
                        run.weight = if blend > 0.0 { 0.0 } else { 1.0 };
                    }
                }
            }
            if !run.done && run.weight < 1.0 {
                run.weight = (run.weight + if blend > 0.0 { step / blend } else { 1.0 }).min(1.0);
            }
            let (time, weight) = (run.time as f32, run.weight as f32);
            for (node, partner) in clip.nodes.iter().enumerate().filter(|(_, partner)| partner.part != -1) {
                let (values, rest) = (&mut self.values[node], self.skeleton.model().nodes[node].position);
                for track in clip.node_tracks(partner) {
                    apply(values, &track, time, weight, rest, scale_of(self.skeleton, clip));
                }
            }
        }
    }

    fn places(&self) -> Vec<Affine3> {
        let mut places: Vec<Affine3> = Vec::new();
        for (node, values) in self.skeleton.model().nodes.iter().zip(&self.values) {
            let local =
                Affine3::from_scale_rotation_translation(Vec3::splat(values.scale), values.turn, values.position);
            places.push(node.parent.map_or(local, |parent| places[parent] * local));
        }
        places
    }
}

/// The clips of the base are made for shorter bones.
fn scale_of(skeleton: &Skeleton, clip: &Animation) -> f32 {
    if skeleton.model().animations.iter().any(|own| std::ptr::eq(own, clip)) { 1.0 } else { 1.5 }
}

fn mix(a: f32, b: f32, share: f32) -> f32 {
    a + (b - a) * share
}

fn sample<V>(track: &Track<'_>, time: f32, key: impl Fn(&Keys<'_>, usize) -> V, mix: impl Fn(V, V, f32) -> V) -> V {
    let next = track.times.iter().take_while(|key| **key < time).count();
    if next == 0 || next == track.times.len() {
        return key(&track.keys, next.saturating_sub(1));
    }
    let share = (time - track.times[next - 1]) / (track.times[next] - track.times[next - 1]);
    mix(key(&track.keys, next - 1), key(&track.keys, next), share)
}

fn apply(values: &mut Values, track: &Track<'_>, time: f32, weight: f32, rest: Vec3, scale: f32) {
    let vector =
        |keys: &Keys<'_>, i| if let Keys::Vectors(keys) = keys { keys[i] } else { panic!("places are vectors") };
    let turn =
        |keys: &Keys<'_>, i| if let Keys::Rotations(keys) = keys { keys[i] } else { panic!("turns are rotations") };
    let number =
        |keys: &Keys<'_>, i| if let Keys::Scalars(keys) = keys { keys[i] } else { panic!("the rest are numbers") };
    match track.property {
        Property::POSITION => {
            let place = rest + sample(track, time, vector, |a, b, share| a + (b - a) * share) * scale;
            values.position = values.position + (place - values.position) * weight;
        }
        Property::ORIENTATION => {
            values.turn = slerp(values.turn, sample(track, time, turn, slerp), weight);
        }
        Property::SCALE => values.scale = mix(values.scale, sample(track, time, number, mix), weight),
        Property::ALPHA => values.alpha = mix(values.alpha, sample(track, time, number, mix), weight),
        other => panic!("the figure has no {other:?}"),
    }
}

fn slerp(a: Quat, b: Quat, share: f32) -> Quat {
    let b = if a.dot(b) < 0.0 { -b } else { b };
    let angle = f64::from(a.dot(b)).min(1.0).acos();
    let part = |share: f64| if angle > 0.0 { ((share * angle).sin() / angle.sin()) as f32 } else { share as f32 };
    let (x, y) = (part(1.0 - f64::from(share)), part(share.into()));
    Quat::from_xyzw(a.x * x + b.x * y, a.y * x + b.y * y, a.z * x + b.z * y, a.w * x + b.w * y)
}

/// SplitMix64: the same numbers in every run.
struct Random(u64);

impl Random {
    fn below(&mut self, end: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (mixed ^ (mixed >> 31)) % end
    }

    fn one<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len() as u64) as usize]
    }
}

#[test]
fn any_moment_shows_what_the_original_reaches_frame_by_frame() {
    let skeleton = figure();
    let clips = ["walk", "sit", "wave", "flinch", "hold", "run"].map(|name| find(&skeleton, name));
    let mut longest = 0;
    for seed in 0..100 {
        let mut random = Random(seed);
        let (mut original, mut playlist) = (Original::new(&skeleton), Playlist::default());
        for step in 0..600 {
            if random.below(40) == 0 {
                let clip = random.one(&clips);
                let overlay = ["wave", "flinch", "hold"].contains(&&*skeleton.clip(clip).name);
                let speed = random.one(&[1.0, 1.0, 0.5, 2.0, -1.0]);
                let play = Play {
                    from: if speed < 0.0 { skeleton.clip(clip).length } else { 0.0 },
                    speed,
                    looping: random.below(2) == 0,
                    blend: random.one(&[skeleton.clip(clip).transition, 0.0, 0.5]),
                    layer: if overlay { Layer::Overlay } else { Layer::Base },
                    ..skeleton.play(clip, step)
                };
                original.start(play);
                playlist.start(&skeleton, play);
            }
            if random.below(60) == 0 {
                let clip = random.one(&clips);
                original.fade_out(clip, step);
                playlist.fade_out(&skeleton, clip, step);
            }
            original.frame();
            let pose = places(&skeleton, playlist.plays(), None, at(step + 1));
            let far = distance(&pose, &original.places());
            assert!(far < 1e-4, "seed {seed}, step {step}: {far} m apart, {:?}", playlist.plays());
            let alpha = Pose::new(&skeleton, playlist.plays(), None, at(step + 1)).scalar(HAND, Property::ALPHA, 1.0);
            assert!((alpha - original.values[HAND].alpha).abs() < 1e-5, "seed {seed}, step {step}: alpha {alpha}");
            longest = longest.max(playlist.plays().len());
        }
    }
    assert!((6..15).contains(&longest), "{longest} plays: the list keeps what is needed and forgets the rest");
}

/// Two clips that pull a node to both sides, a little more than half a circle apart. The node stays on the side on which
/// it began, however long ago that was.
#[test]
fn a_node_between_two_clips_stays_on_its_side() {
    let turned = |name, angle| clip(name, 1.0, 1.0, &[], vec![(HIP, vec![Frames::Turn(vec![(0.0, angle)])])]);
    let skeleton = Skeleton::new(model("figure", 1.0, vec![turned("left", 1.6), turned("right", -1.6)]), &[]);
    let (mut original, mut playlist) = (Original::new(&skeleton), Playlist::default());
    for (name, layer) in [("left", Layer::Base), ("right", Layer::Overlay)] {
        let play = Play { looping: true, layer, ..skeleton.play(find(&skeleton, name), 0) };
        original.start(play);
        playlist.start(&skeleton, play);
    }
    for step in 1..=50 {
        original.frame();
        let far = distance(&places(&skeleton, playlist.plays(), None, at(step)), &original.places());
        assert!(far < 1e-4, "step {step}: {far} m apart");
    }
}

#[test]
fn clips_come_from_the_nearest_model_that_has_them() {
    let skeleton = figure();
    let length = |name| skeleton.clip(find(&skeleton, name)).length;
    assert_eq!((length("walk"), length("RUN"), length("no such clip")), (1.0, 0.6, 0.0));
    assert_eq!(&*skeleton.clip(find(&skeleton, "no such clip")).name, "default", "of the last model");
    let actor = skeleton.with_clips_of(&model("stunt", 1.0, vec![clip("run", 4.0, 0.0, &[], Vec::new())]), &[]);
    assert_eq!(actor.clip(find(&actor, "run")).length, 4.0, "a cutscene's clips come first");
    assert_eq!(find(&actor, "walk"), find(&skeleton, "walk"), "the others keep their ids");
    let alone = Skeleton::new(model("alone", 1.0, vec![clip("walk", 1.0, 0.0, &[], Vec::new())]), &[]);
    assert_eq!(alone.find_clip("run"), None);
}

/// Where a node is at a moment of a clip that plays alone.
fn place(skeleton: &Skeleton, name: &str, time: f32, node: usize) -> Affine3 {
    let clip = find(skeleton, name);
    let place = skeleton.place(node, clip, time);
    let play = Play { from: time, speed: 0.0, blend: 0.0, ..skeleton.play(clip, 7) };
    let pose = places(skeleton, &[play], None, at(8));
    assert!(distance(&[place], &pose[node..=node]) < 1e-6, "{name} at {time}: a bone alone is where it is in a pose");
    place
}

#[test]
fn values_between_keys() {
    let skeleton = figure();
    let hip = |name, time| place(&skeleton, name, time, HIP).translation;
    assert!(hip("walk", 0.2).distance(Vec3::new(0.0, 0.0, 1.05)) < 1e-6, "half the way up");
    assert!(hip("walk", 5.0).distance(Vec3::Z) < 1e-6, "past the last key");
    // The clip is from a model with bones that are two thirds as long.
    assert!(hip("run", 0.0).distance(Vec3::new(0.0, 1.5, 1.0)) < 1e-6);
    assert!(hip("run", 0.15).distance(Vec3::Z) < 1e-6);
    // From π - 0.1 to -π + 0.1 it is a fifth of a radian through π, and not all the way round through 0.
    let hand = place(&skeleton, "spin", 0.5, HAND).transform_vector3(Vec3::X);
    assert!(hand.distance(Vec3::NEG_X) < 1e-6, "{hand:?}");
}

#[test]
fn follows_bezier_curves_and_packed_rotations() {
    let mut animation = clip("fly", 1.0, 0.0, &[], Vec::new());
    let quarter = 1023 | 1023 << 11 | 872 << 22;
    let curve = [[Vec3::ZERO, Vec3::NEG_X, Vec3::Z], [Vec3::X, Vec3::Y, Vec3::ZERO]];
    let track = |property, keys| Track { property, additive: property == Property::POSITION, times: &[0.0, 1.0], keys };
    animation.nodes[HIP].tracks = animation.tracks.add(&[
        track(Property::POSITION, Keys::Curves(&curve)),
        track(Property::ORIENTATION, Keys::PackedRotations(&[1023 | 1023 << 11 | 511 << 22, quarter])),
    ]);
    let skeleton = Skeleton::new(model("bird", 1.0, vec![animation]), &[]);
    let middle = place(&skeleton, "fly", 0.5, HIP);
    // An eighth of the ends and three eighths of the control points, which are at (0, 0, 1) and (1, 1, 0).
    let expected = Vec3::Z + Vec3::X * 0.125 + (Vec3::Z + Vec3::new(1.0, 1.0, 0.0)) * 0.375;
    assert!(middle.translation.distance(expected) < 1e-6, "{:?}", middle.translation);
    let turned = middle.transform_vector3(Vec3::X);
    assert!(turned.distance(Quat::from_rotation_z(PI / 4.0) * Vec3::X) < 1e-2, "{turned:?}");
}

/// With half a turn to go, the little that rounding left in the turn at rest decides the direction.
#[test]
fn half_a_turn_goes_the_way_of_the_original() {
    for side in [1e-6, -1e-6] {
        let turn = clip("turn", 1.0, 0.25, &[], vec![(HIP, vec![Frames::Turn(vec![(0.0, PI)])])]);
        let mut model = (*model("figure", 1.0, vec![turn])).clone();
        let rest = Quat::from_xyzw(0.0, 0.0, side, 1.0);
        let track =
            Track { property: Property::ORIENTATION, additive: false, times: &[0.0], keys: Keys::Rotations(&[rest]) };
        model.nodes[HIP].tracks = model.rest.add(&[track]);
        let skeleton = Skeleton::new(Arc::new(model), &[]);
        let play = skeleton.play(find(&skeleton, "turn"), 0);
        let forward = places(&skeleton, &[play], None, at(3))[HIP].transform_vector3(Vec3::X);
        assert!(forward.y * side > 0.0 && forward.y.abs() > 0.5, "{side}: {forward:?}");
    }
}

#[test]
fn moments_between_two_steps_lie_between_their_poses() {
    let skeleton = figure();
    let mut playlist = Playlist::default();
    playlist.start(&skeleton, skeleton.play(find(&skeleton, "walk"), 0));
    playlist.start(&skeleton, Play { blend: 0.0, ..skeleton.play(find(&skeleton, "sit"), 30) });
    playlist.start(&skeleton, skeleton.play(find(&skeleton, "run"), 60));
    let pose = |step, fraction| places(&skeleton, playlist.plays(), None, Moment { step, fraction });
    for step in [5, 14, 15, 28, 45, 62, 74, 80] {
        let [from, middle, to] = [pose(step, 0.0), pose(step, 0.5), pose(step + 1, 0.0)];
        let (whole, half) = (distance(&from, &to), distance(&from, &middle).max(distance(&middle, &to)));
        assert!(whole > 0.0 && half < whole * 0.52 + 1e-5, "step {step}: {half} of {whole}");
        assert!(distance(&pose(step, 0.999_999), &to) < 1e-3, "step {step} runs into the next");
    }
    // A clip without a blend is there at once, and never half of it.
    let cut = distance(&pose(30, 0.01), &pose(31, 0.0));
    assert!(cut < 0.1 && distance(&pose(30, 0.0), &pose(31, 0.0)) > 0.3, "{cut}");
}

#[test]
fn a_node_alone_is_where_it_is_among_all() {
    let skeleton = figure();
    let plays = ["walk", "sit"].map(|name| Play { since: 10, ..skeleton.play(find(&skeleton, name), 0) });
    for fraction in [0.0, 0.4] {
        let moment = Moment { step: 17, fraction };
        let pose = Pose::new(&skeleton, &plays, None, moment).with_look(Look::new(
            &Pose::new(&skeleton, &[], None, moment),
            NECK,
            1.0,
            1.0,
        ));
        let mut all = vec![Affine3::IDENTITY; skeleton.model().nodes.len()];
        pose.places(&mut all);
        let alone: Vec<Affine3> = (0..all.len()).map(|node| pose.place(node)).collect();
        assert_eq!(alone, all, "to the last bit, {fraction} after the step");
    }
}

#[test]
fn a_clip_that_ends_leaves_the_model_as_it_is() {
    let skeleton = figure();
    let sit = Play { blend: 0.1, ..skeleton.play(find(&skeleton, "sit"), 0) };
    let end = skeleton.place(HIP, sit.clip, 0.5);
    for step in [31, 32, 40, 1_000_000] {
        assert!(distance(&places(&skeleton, &[sit], None, at(step))[HIP..=HIP], &[end]) < 1e-5, "step {step}");
    }
    assert_eq!((skeleton.end(&sit), skeleton.end(&Play { speed: 0.0, ..sit })), (Some(31), None));
    assert_eq!(skeleton.end(&Play { looping: true, ..sit }), None);
    let absurd = Play { speed: 1e-30, fade: Some(u64::MAX), cut: Some(u64::MAX), since: 5, ..sit };
    let (end, time) = (skeleton.end(&absurd), skeleton.time(&absurd, 1 << 60));
    assert!(end.is_none_or(|end| end > 1 << 60) && time < 1e-6, "no sum overflows: {end:?}, {time}");
    assert_eq!([15, 100].map(|step| skeleton.time(&sit, step)), [0.25, 0.5]);
    // A pose of no length is still blended in when it repeats, and does nothing at all when it plays once.
    let hold = Play { looping: true, ..skeleton.play(find(&skeleton, "hold"), 0) };
    let neck = |play, step| places(&skeleton, &[play], None, at(step))[NECK].transform_vector3(Vec3::X);
    assert!(neck(hold, 20).distance(Quat::from_rotation_z(-0.5) * Vec3::X) < 1e-6);
    assert_eq!(neck(Play { looping: false, ..hold }, 20), Vec3::X);
}

/// The angle of a node's forward direction to the side of its body, and upwards.
fn facing(place: &Affine3) -> [f32; 2] {
    let ahead = place.transform_vector3(Vec3::Y);
    [(-ahead.x).atan2(ahead.y), ahead.z.asin()]
}

#[test]
fn a_head_follows_its_target_within_limits() {
    let skeleton = figure();
    // The clip holds the neck half a radian to the right.
    let hold = Play { blend: 0.0, looping: true, ..skeleton.play(find(&skeleton, "hold"), 0) };
    let pose = |step| Pose::new(&skeleton, std::slice::from_ref(&hold), None, at(step));
    let neck = |look: &Look| {
        let mut places = vec![Affine3::IDENTITY; skeleton.model().nodes.len()];
        pose(20).with_look(*look).places(&mut places);
        places[NECK]
    };
    let mut look = Look::new(&pose(20), NECK, 1.0, 0.4);
    let start = neck(&look);
    assert!((facing(&start)[0] + 0.5).abs() < 1e-5, "it begins where the clip left it");
    // To the left and a little up. The first step goes a fifteenth of the way, the next a fifteenth of the rest.
    let target = start.translation + Vec3::new(-3.0, 4.0, 1.0);
    let goal = [(3.0_f32 / 4.0).atan(), (1.0 / 26_f32.sqrt()).asin()];
    look.follow(&start, target);
    assert!((facing(&neck(&look))[0] - (goal[0] + 0.5) / 15.0 + 0.5).abs() < 2e-3, "{:?}", facing(&neck(&look)));
    for _ in 0..200 {
        look.follow(&neck(&look), target);
    }
    let reached = facing(&neck(&look));
    assert!((reached[0] - goal[0]).abs() < 1e-3 && (reached[1] - goal[1]).abs() < 1e-3, "{reached:?}, not {goal:?}");
    // What is behind and above it is out of reach.
    for _ in 0..200 {
        look.follow(&neck(&look), start.translation + Vec3::new(-1.0, -5.0, 9.0));
    }
    let limit = facing(&neck(&look));
    assert!((limit[0] - 1.0).abs() < 1e-3 && (limit[1] - 0.4).abs() < 1e-3, "{limit:?}");
    // It lets go in 15 steps, and halfway to a step it is halfway.
    let before = look;
    assert!(look.let_go());
    let half = facing(&neck(&before.between(&look, 0.5)))[0];
    assert!((half * 2.0 - facing(&neck(&before))[0] - facing(&neck(&look))[0]).abs() < 1e-2, "{half}");
    let steps = std::iter::from_fn(|| look.let_go().then_some(())).count();
    assert_eq!(steps, 13, "with the first and the last it is 15");
    assert!((facing(&neck(&look))[0] + 0.5).abs() < 1e-5, "back to the clip");
}

#[test]
fn heads_move_only_from_the_neck_up() {
    let base = figure();
    let mut head = base.model().clone();
    head.animation_root = NECK;
    let head = Skeleton::new(Arc::new(head), &[]);
    let play = Play { blend: 0.0, ..head.play(find(&head, "walk"), 0) };
    let pose = places(&head, &[play], None, at(1));
    assert_eq!(pose[HIP].translation, Vec3::Z);
    assert!(pose[NECK].transform_vector3(Vec3::X).distance(Quat::from_rotation_z(0.1) * Vec3::X) < 1e-6);
}

#[test]
fn events_happen_once() {
    let skeleton = figure();
    let walk = Play { looping: true, ..skeleton.play(find(&skeleton, "walk"), 100) };
    let names = |play: Play| -> Vec<(u64, String)> {
        (100..=260)
            .flat_map(|step| skeleton.events(&play, step).map(move |event| (step, event.name.to_string())))
            .collect()
    };
    let expect =
        |list: &[(u64, &str)]| -> Vec<(u64, String)> { list.iter().map(|(at, name)| (*at, (*name).into())).collect() };
    let loops = [
        (101, "start"),
        (130, "left"),
        (160, "right"),
        (161, "start"),
        (190, "left"),
        (220, "right"),
        (221, "start"),
        (250, "left"),
    ];
    assert_eq!(names(walk), expect(&loops));
    assert_eq!(names(Play { looping: false, ..walk }), expect(&loops[..3]));
    let backwards = Play { speed: -1.0, from: 1.0, ..walk };
    assert_eq!(
        names(backwards)[..5],
        expect(&[(101, "right"), (130, "left"), (160, "start"), (161, "right"), (190, "left")])
    );
    assert_eq!(names(Play { from: 0.75, looping: false, ..walk }), expect(&[(115, "right")]));
    assert_eq!(names(Play { cut: Some(120), ..walk }), expect(&loops[..1]));
}

#[test]
fn the_mouth_follows_the_shapes_of_a_line() {
    let skeleton = figure();
    let lip =
        Lip { length: 1.0, keys: [(0.0, 3), (0.5, 7), (1.0, 11)].map(|(time, shape)| LipKey { time, shape }).to_vec() };
    // Another clip moves the whole body, the jaw with it.
    let walk = Play { blend: 0.0, looping: true, ..skeleton.play(find(&skeleton, "walk"), 0) };
    let jaw = |step| {
        let speech = Speech { lip: &lip, since: 100 };
        let pose = places(&skeleton, &[walk], Some(speech), at(step));
        let forward = pose[NECK].inverse().transform_vector3(pose[JAW].transform_vector3(Vec3::X));
        forward.y.atan2(forward.x)
    };
    // Shape 3 is the fourth of 16 moments of the clip, where the jaw is turned by 0.4.
    for (step, angle) in [(100, 0.0), (101, 0.4 + 0.4 / 30.0), (115, 0.6), (130, 0.8), (145, 1.0), (160, 1.2)] {
        assert!((jaw(step) - angle).abs() < 1e-4, "step {step}: {} instead of {angle}", jaw(step));
    }
    // The clip is made for shorter bones. Only here the original doesn't stretch its steps.
    let mouth = places(&skeleton, &[], Some(Speech { lip: &lip, since: 100 }), at(130));
    let step = |place: Vec3| (place - Vec3::new(0.0, 0.25, 2.25)).y;
    assert!((step(mouth[JAW].translation) - 0.5).abs() < 1e-6);
    let as_a_clip = skeleton.place(JAW, find(&skeleton, "talk"), 0.25);
    assert!((step(as_a_clip.translation) - 0.75).abs() < 1e-6);
    let after = [161, 170, 185, 189, 190].map(jaw);
    assert!(after.windows(2).all(|pair| pair[1] < pair[0]) && after[4].abs() < 1e-5, "it closes: {after:?}");
    assert!((after[1] - 1.2 * 20.0 / 30.0).abs() < 1e-3, "in half a second");
    let silence = Lip { length: 1.0, keys: Vec::new() };
    places(&skeleton, &[], Some(Speech { lip: &silence, since: 0 }), at(10));
}

#[test]
fn a_clip_that_already_plays_goes_on() {
    let skeleton = figure();
    let walk = Play { looping: true, ..skeleton.play(find(&skeleton, "walk"), 0) };
    let mut playlist = Playlist::default();
    playlist.start(&skeleton, walk);
    playlist.start(&skeleton, Play { since: 20, ..walk });
    assert_eq!(playlist.plays(), [walk]);
    playlist.start(&skeleton, Play { since: 45, speed: 2.0, ..walk });
    let faster = *playlist.plays().last().expect("it plays");
    assert_eq!((faster.from, faster.weight, faster.since), (0.75, 1.0, 45));
    playlist.fade_out(&skeleton, walk.clip, 50);
    playlist.cut(&skeleton, walk.clip, 55);
    let stopped = playlist.plays().last().expect("it still shows");
    assert_eq!((stopped.fade, stopped.cut), (Some(50), Some(55)));
}

#[test]
fn other_values_come_from_the_clip_the_model_or_the_caller() {
    let skeleton = figure();
    let sit = Play { blend: 0.0, ..skeleton.play(find(&skeleton, "sit"), 0) };
    let pose = Pose::new(&skeleton, std::slice::from_ref(&sit), None, at(15));
    let alpha = |node| pose.scalar(node, Property::ALPHA, 1.0);
    assert!((alpha(HAND) - 0.6).abs() < 1e-6);
    assert_eq!((alpha(CLOAK), alpha(JAW)), (0.75, 1.0));
    assert_eq!(pose.vector(JAW, Property::SELF_ILLUMINATION, Vec3::ONE), Vec3::ONE);
}

#[test]
fn what_hangs_on_a_node_leaves_its_scale_behind() {
    let turn = Quat::from_rotation_z(FRAC_PI_2);
    let hook = Affine3::from_scale_rotation_translation(Vec3::splat(3.0), turn, Vec3::ONE);
    assert!(distance(&[attach(&hook)], &[Affine3::from_rotation_translation(turn, Vec3::ONE)]) < 1e-6);
}

#[test]
fn a_skin_at_rest_stays_where_it_was_made() {
    let skeleton = figure();
    let rest = places(&skeleton, &[], None, at(0));
    let bones = [HIP, HAND].map(|node| {
        let to_bone = rest[node].inverse();
        SkinBone { node, rotation: Quat::from_mat3(&to_bone.matrix3), translation: to_bone.translation }
    });
    let cloth = Skin { joints: Vec::new(), weights: Vec::new(), bones: bones.to_vec() };
    let mut matrices = [Affine3::IDENTITY; 2];
    skin(&cloth, &rest, &mut matrices);
    assert!(distance(&matrices, &[Affine3::IDENTITY; 2]) < 1e-6);
    let sit = Play { blend: 0.0, ..skeleton.play(find(&skeleton, "sit"), 0) };
    let pose = places(&skeleton, &[sit], None, at(30));
    skin(&cloth, &pose, &mut matrices);
    let palm = rest[HAND].translation;
    assert!(matrices[1].transform_point3(palm).distance(pose[HAND].translation) < 1e-5);
}
