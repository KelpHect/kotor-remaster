use ke_formats::ResRef;
use ke_formats::model::Blend;

use super::*;
use crate::effects::{QuadList, Surfaces, View, Wind};

/// White particles of 20 cm that live a second and leave at 1 m/s.
pub(in crate::effects) fn values() -> EmitterValues {
    EmitterValues {
        birth_rate: 60.0,
        life: 1.0,
        velocity: 1.0,
        size: Phases { start: [0.2, 0.0], middle: [0.2, 0.0], end: [0.2, 0.0] },
        color: Phases { start: Vec3::ONE, middle: Vec3::ONE, end: Vec3::ONE },
        alpha: Phases { start: 1.0, middle: 1.0, end: 1.0 },
        ..EmitterValues::read(|_, default| default, |_, default| default)
    }
}

pub(in crate::effects) fn node(update: EmitterUpdate, shape: ParticleShape, flags: EmitterFlags) -> model::Emitter {
    model::Emitter {
        update,
        shape,
        blend: Blend::Normal,
        texture: ResRef::new("fx_smoke"),
        chunk: None,
        depth_texture: None,
        grid: [1, 1],
        flags,
        spawn_along_path: false,
        two_sided: false,
        looping: false,
        frame_blending: false,
        render_order: 0,
        dead_space: 0.0,
        blast_radius: 0.0,
        blast_length: 0.0,
        branch_count: 0,
        control_point_smoothing: 0,
    }
}

fn fountain(flags: EmitterFlags) -> Emitter {
    Emitter::new(&node(EmitterUpdate::Fountain, ParticleShape::Normal, flags), 1)
}

pub(in crate::effects) fn input(values: &EmitterValues) -> EmitterInput<'_> {
    EmitterInput {
        values,
        place: Placement::ORIGIN,
        owner: Placement::ORIGIN,
        local_turn: Quat::IDENTITY,
        scale: 1.0,
        target: None,
        detonates: false,
    }
}

fn at(x: f32, y: f32, z: f32) -> Placement {
    Placement { position: Vec3::new(x, y, z), turn: Quat::IDENTITY }
}

/// Runs some steps in still air above a floor that is 100 m wide.
fn run(emitter: &mut Emitter, steps: usize, mut input: impl FnMut(usize) -> (EmitterValues, EmitterInput<'static>)) {
    let (wind, surfaces) = (Wind::new(0, 1), floor());
    let around = Surroundings { eye: Vec3::new(0.0, -5.0, 1.0), sight: &[], wind: &wind, surfaces: &surfaces };
    for step in 0..steps {
        let (values, given) = input(step);
        emitter.step(&EmitterInput { values: &values, ..given }, &around);
    }
}

fn floor() -> Surfaces {
    let corner = |x: f32, y: f32| Vec3::new(x * 50.0, y * 50.0, 0.0);
    let [a, b, c, d] = [corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)];
    let mut floor = Surfaces::default();
    floor.add_room([vec![[a, b, c], [a, c, d]]]);
    floor
}

/// The same input for every step.
fn steady(values: EmitterValues) -> impl FnMut(usize) -> (EmitterValues, EmitterInput<'static>) {
    static NONE: std::sync::LazyLock<EmitterValues> = std::sync::LazyLock::new(self::values);
    move |_| (values, input(&NONE))
}

fn with(
    values: EmitterValues,
    mut change: impl FnMut(usize, &mut EmitterInput<'static>),
) -> impl FnMut(usize) -> (EmitterValues, EmitterInput<'static>) {
    let mut steady = steady(values);
    move |step| {
        let (values, mut input) = steady(step);
        change(step, &mut input);
        (values, input)
    }
}

#[test]
fn what_leaves_the_square_around_a_place_comes_back_on_the_other_side() {
    let mut emitter = fountain(EmitterFlags::default());
    run(&mut emitter, 3, with(values(), |_, input| input.place = at(4.9, 3.0, 0.0)));
    let mut around = |x: f32| {
        emitter.keep_around(Vec3::new(x, 0.0, 99.0), 5.0);
        // The first one was there in both of the last two steps.
        let first = emitter.particles().next().expect("there are some");
        [first.before.position, first.now.position].map(|at| at.to_array().map(|part| (part * 10.0).round() as i32))
    };
    let [before, now] = around(0.0);
    assert_eq!([before[..2].to_vec(), now[..2].to_vec()], [[49, 30]; 2]);
    assert_eq!(around(-0.2), [[-51, 30, before[2]], [-51, 30, now[2]]], "both, so that it isn't drawn on its way");
    assert_eq!(around(20.0)[1], [249, 30, now[2]], "after a jump of the camera");
}

#[test]
fn a_fountain_makes_as_many_as_the_original_at_60_pictures_a_second() {
    // The clock forgets what it was over: 50 a second gives one in every second step.
    for (rate, births) in
        [(60.0, 60), (30.0, 30), (20.0, 20), (50.0, 30), (40.0, 30), (100.0, 60), (400.0, 360), (0.9, 0)]
    {
        let mut emitter = fountain(EmitterFlags::default());
        let forever = EmitterValues { birth_rate: rate, life: -1.0, ..values() };
        run(&mut emitter, 60, steady(forever));
        assert_eq!(emitter.particles().count(), births, "at a rate of {rate}");
    }
}

#[test]
fn a_random_birth_rate_makes_fewer() {
    // Most rolls below the rate give nothing: 10 a second, more or less up to 9, for 100 seconds.
    let mut emitter = fountain(EmitterFlags::default());
    let values = EmitterValues { birth_rate: 10.0, random_birth_rate: 9.0, life: -1.0, ..values() };
    run(&mut emitter, 6000, steady(values));
    let births = emitter.particles().count();
    assert!((400..800).contains(&births), "{births}");
}

#[test]
fn particles_fly_on_and_die_in_the_step_after_their_life() {
    let mut emitter = fountain(EmitterFlags::default());
    let short = EmitterValues { birth_rate: 60.0, life: 0.1, velocity: 6.0, ..values() };
    run(&mut emitter, 1, steady(short));
    let first = *emitter.particles().next().expect("the first step has a birth");
    assert_eq!((first.now.position, first.now.age), (Vec3::ZERO, 0.0), "it hasn't moved yet");
    run(&mut emitter, 5, steady(short));
    let first = emitter.particles().next().expect("it lives for six steps");
    assert!(first.now.position.distance(Vec3::new(0.0, 0.0, 0.5)) < 1e-6 && (first.now.age - 5.0 / 60.0).abs() < 1e-6);
    // An age that is just below its life is not over yet.
    run(&mut emitter, 30, steady(short));
    let ages: Vec<f32> = emitter.particles().map(|particle| particle.now.age).collect();
    assert!((6..=7).contains(&ages.len()) && ages.is_sorted_by(|a, b| a > b), "{ages:?}");
}

#[test]
fn particles_leave_within_half_the_spread_and_fall_by_their_mass() {
    let mut emitter = fountain(EmitterFlags::default());
    let values = EmitterValues { birth_rate: 600.0, spread: 1.0, life: -1.0, ..values() };
    run(&mut emitter, 60, steady(values));
    let angles: Vec<f32> = emitter.particles().map(|particle| particle.velocity.angle_between(Vec3::Z)).collect();
    let widest = angles.iter().copied().fold(0.0, f32::max);
    assert!((0.48..0.501).contains(&widest), "{widest}");
    assert!(emitter.particles().any(|p| p.velocity.x > 0.2) && emitter.particles().any(|p| p.velocity.y < -0.2));

    let heavy = EmitterValues { birth_rate: 60.0, mass: 1.0, life: -1.0, velocity: 0.0, ..values };
    let mut emitter = fountain(EmitterFlags::default());
    run(&mut emitter, 31, with(heavy, |_, input| input.place = at(0.0, 0.0, 10.0)));
    let fallen = emitter.particles().next().expect("one was born in the first step");
    assert!((fallen.velocity.z + 9.81 * 0.5).abs() < 1e-3, "{:?}", fallen.velocity);
}

#[test]
fn births_spread_over_an_area_in_centimetres() {
    let mut emitter = fountain(EmitterFlags::default());
    let values = EmitterValues { birth_rate: 600.0, area: [30.0, 58.0], life: -1.0, velocity: 0.0, ..values() };
    run(&mut emitter, 60, steady(values));
    let far = |axis: usize| emitter.particles().map(|p| p.now.position[axis].abs()).fold(0.0, f32::max);
    assert!((0.13..0.15).contains(&far(0)) && (0.25..0.29).contains(&far(1)) && far(2) == 0.0);
}

#[test]
fn a_single_particle_stays_when_its_life_is_over() {
    let single = |looping| {
        let node = node(EmitterUpdate::Single, ParticleShape::Normal, EmitterFlags::default());
        Emitter::new(&model::Emitter { looping, ..node }, 1)
    };
    let still = EmitterValues { velocity: 0.0, life: 0.5, ..values() };
    let mut emitter = single(false);
    run(&mut emitter, 90, steady(still));
    let ages: Vec<f32> = emitter.particles().map(|particle| particle.now.age).collect();
    assert!(ages.len() == 1 && (ages[0] - 89.0 / 60.0).abs() < 1e-4, "{ages:?}");
    // One that begins again does so when it is older than its life.
    let mut emitter = single(true);
    run(&mut emitter, 90, steady(still));
    assert!(emitter.particles().all(|particle| particle.now.age < 0.51));
    // And without a birth rate it goes.
    run(&mut emitter, 1, steady(EmitterValues { birth_rate: 0.5, ..still }));
    assert_eq!(emitter.particles().count(), 0);
}

#[test]
fn a_burst_comes_once_for_every_event_and_pushes_the_air() {
    let node = node(EmitterUpdate::Explosion, ParticleShape::Normal, EmitterFlags::default());
    let node = model::Emitter { blast_radius: 5.0, blast_length: 1.0, ..node };
    let mut emitter = Emitter::new(&node, 1);
    let (wind, surfaces) = (Wind::new(0, 1), Surfaces::default());
    let around = Surroundings { eye: Vec3::ZERO, sight: &[], wind: &wind, surfaces: &surfaces };
    let values = EmitterValues { birth_rate: 12.7, life: -1.0, ..values() };
    let mut counts = Vec::new();
    for detonates in [false, true, true, false, true, false] {
        let gust = emitter.step(&EmitterInput { detonates, place: at(1.0, 2.0, 3.0), ..input(&values) }, &around);
        counts.push((emitter.particles().count(), gust.is_some()));
    }
    assert_eq!(counts, [(0, false), (12, true), (12, false), (12, false), (24, true), (24, false)]);
}

#[test]
fn particles_lie_along_the_way_of_a_moving_emitter() {
    let node = node(EmitterUpdate::Fountain, ParticleShape::Normal, EmitterFlags::default());
    let mut emitter = Emitter::new(&model::Emitter { spawn_along_path: true, ..node }, 1);
    // Four on a metre, and 0.35 m in every step.
    let values = EmitterValues { birth_rate: 4.0, life: -1.0, velocity: 0.0, ..values() };
    run(&mut emitter, 9, with(values, |step, input| input.place = at(step as f32 * 0.35, 0.0, 0.0)));
    let places: Vec<f32> = emitter.particles().map(|particle| particle.now.position.x).collect();
    assert_eq!(places.len(), 11, "2.8 m");
    // The first one lies where the way began, and the gap after it is as long as those between the others.
    assert!(
        places[0] == 0.0 && places[1..].iter().enumerate().all(|(i, x)| (x - (i + 2) as f32 * 0.25).abs() < 1e-5),
        "{places:?}"
    );
}

#[test]
fn particles_move_along_with_what_their_flags_say() {
    // The emitter is an arm of 1 m that turns a quarter about its model, which moves 2 m.
    let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let values = EmitterValues { birth_rate: 60.0, life: -1.0, velocity: 0.0, ..values() };
    let end = |flags| {
        let mut emitter = fountain(flags);
        let still = EmitterValues { birth_rate: 0.0, ..values };
        let mut steady = with(values, |step, input| {
            if step == 0 {
                input.place = at(1.0, 0.0, 1.0);
            } else {
                input.owner = Placement { position: Vec3::new(0.0, 0.0, 2.0), turn: quarter };
                input.place = Placement { position: Vec3::new(0.0, 1.0, 3.0), turn: quarter };
            }
        });
        run(&mut emitter, 3, |step| if step == 0 { steady(0) } else { (still, steady(step).1) });
        emitter.particles().next().expect("born in the first step").now.position
    };
    let near = |a: Vec3, b: [f32; 3]| assert!(a.distance(b.into()) < 1e-5, "{a:?} is not {b:?}");
    near(end(EmitterFlags::default()), [1.0, 0.0, 1.0]);
    near(end(EmitterFlags::INHERIT), [0.0, 1.0, 3.0]);
    near(end(EmitterFlags::INHERIT_LOCAL), [1.0, 0.0, 3.0]);
    near(end(EmitterFlags::INHERIT_PART), [0.0, 1.0, 3.0]);
}

#[test]
fn particles_take_over_the_speed_of_their_emitter_and_lose_it() {
    let mut emitter = fountain(EmitterFlags::INHERIT_VELOCITY);
    let values = EmitterValues { velocity: 0.0, life: -1.0, ..values() };
    // 3 m/s along X.
    run(&mut emitter, 2, with(values, |step, input| input.place = at(step as f32 * 0.05, 0.0, 1.0)));
    let last = |emitter: &Emitter| *emitter.particles().nth(1).expect("the second one");
    let start = last(&emitter).now.position.x;
    let still = EmitterValues { birth_rate: 0.0, ..values };
    run(&mut emitter, 600, with(still, |_, input| input.place = at(0.05, 0.0, 1.0)));
    let way = last(&emitter).now.position.x - start;
    assert!((2.9..3.01).contains(&way), "3 m/s that fade in a second go 3 m, not {way}");
}

#[test]
fn a_bounce_keeps_three_quarters_and_the_bounce_of_the_vertical() {
    // The numbers of the C++ test `bounce_reflects_at_075`: (1, 0, -2) with a bounce of 0.7.
    let mut emitter = fountain(EmitterFlags::BOUNCE);
    let values = EmitterValues { velocity: 5.0_f32.sqrt(), bounce: 0.7, life: -1.0, ..values() };
    let down = Quat::from_rotation_arc(Vec3::Z, Vec3::new(1.0, 0.0, -2.0).normalize());
    let place = Placement { position: Vec3::new(0.0, 0.0, 0.01), turn: down };
    run(&mut emitter, 2, with(values, |_, input| input.place = place));
    let bounced = emitter.particles().next().expect("one from the first step");
    assert!(bounced.velocity.distance(Vec3::new(0.75, 0.0, 1.05)) < 1e-4, "{:?}", bounced.velocity);
    assert!(!bounced.rests && bounced.now.position.z.abs() < 1e-6);
    // Without a bounce it stays where it falls, 2 cm above the ground.
    let mut emitter = fountain(EmitterFlags::BOUNCE);
    let dead = EmitterValues { bounce: 0.0, ..values };
    run(&mut emitter, 40, with(dead, |_, input| input.place = place));
    let lies = emitter.particles().next().expect("one from the first step");
    assert!(lies.rests && lies.velocity == Vec3::ZERO && (lies.now.position.z - 0.02).abs() < 1e-6);
}

#[test]
fn pulled_particles_reach_their_target_and_die_there() {
    let mut emitter = fountain(EmitterFlags::POINT_TO_POINT);
    let values = EmitterValues { life: 20.0, pull: 20.0, drag: 0.01, threshold: 0.3, velocity: 2.0, ..values() };
    let target = at(4.0, 0.0, 1.0);
    run(&mut emitter, 30, with(values, |_, input| input.target = Some(target)));
    let start = emitter.particles().map(|p| p.now.position.distance(target.position)).fold(f32::MAX, f32::min);
    run(&mut emitter, 300, with(values, |_, input| input.target = Some(target)));
    // One that has arrived gets the age at which it dies.
    let ages = emitter.particles().map(|particle| particle.now.age).filter(|age| *age != 20.0).fold(0.0, f32::max);
    assert!(
        start > 2.0 && ages < 3.0,
        "none comes nearer than {start} m at first, and none flies longer than {ages} s"
    );
    assert!(emitter.particles().count() < 180, "{} of 330 are left", emitter.particles().count());
    // Without a target they wait, and nothing is drawn.
    let alive = emitter.particles().filter(|particle| particle.now.age < 20.0);
    let before: Vec<Vec3> = alive.map(|particle| particle.now.position).collect();
    run(&mut emitter, 1, steady(EmitterValues { birth_rate: 0.0, ..values }));
    assert!(before.iter().copied().eq(emitter.particles().map(|particle| particle.now.position)));
    let mut list = QuadList::default();
    let show = EmitterShow { values: &values, share: 1.0, scale: 1.0, opacity: 1.0 };
    emitter.draw(&show, &View::new(Vec3::ZERO, Vec3::Y, Vec3::Z), &mut list);
    assert!(list.quads().is_empty());
}

#[test]
fn particles_on_a_curve_arrive_at_the_end_of_their_life() {
    let mut emitter = fountain(EmitterFlags::POINT_TO_POINT | EmitterFlags::POINT_TO_POINT_CURVE);
    let values = EmitterValues { birth_rate: 60.0, curve: [2.0, 1.0], combine_time: 0.5, ..values() };
    let target = at(3.0, 1.0, 2.0);
    run(&mut emitter, 61, with(values, |_, input| input.target = Some(target)));
    let oldest = emitter.particles().next().expect("the first one lives a second");
    assert!((oldest.now.age - 1.0).abs() < 1e-3);
    assert!(oldest.now.position.distance(target.position) < 1e-2, "{:?}", oldest.now.position);
    // Half way it comes from above, because the curve arrives against the Z axis of the target.
    assert!(emitter.particles().any(|particle| particle.now.position.z > 2.2));
}

#[test]
fn wind_carries_leaves_and_no_others() {
    let (wind, surfaces) = (Wind::new(2, 3), Surfaces::default());
    let around = Surroundings { eye: Vec3::ZERO, sight: &[], wind: &wind, surfaces: &surfaces };
    let values = EmitterValues { velocity: 0.0, life: -1.0, ..values() };
    let way = |flags| {
        let mut emitter = fountain(flags);
        (0..60).for_each(|_| assert!(emitter.step(&input(&values), &around).is_none()));
        emitter.particles().next().expect("the first one").now.position
    };
    assert_eq!(way(EmitterFlags::default()), Vec3::ZERO);
    let blown = way(EmitterFlags::AFFECTED_BY_WIND);
    assert!((0.05..2.0).contains(&blown.length()), "{blown:?}");
}

#[test]
fn pictures_go_on_stop_or_begin_again() {
    // The values of the C++ tests `no_fps_keeps_first_frame`, `fps_stops_on_last_frame` and `random_frame_wraps`.
    let shown = |pictures_per_second, seconds: f32, flags, start: i32| {
        let values = EmitterValues { pictures_per_second, last_picture: 15.0, life: 9.0, ..values() };
        let (mut picture, mut random) = (Picture::at(start), Random::new(1));
        for step in 1..=(seconds * 60.0).round() as i32 {
            picture.turn(&mut (step as f32 * STEP), &values, flags, &mut random);
        }
        picture.number
    };
    assert_eq!(shown(0.0, 0.9, EmitterFlags::default(), 0), 0);
    assert_eq!(shown(10.0, 0.95, EmitterFlags::default(), 0), 9);
    assert_eq!(shown(10.0, 5.0, EmitterFlags::default(), 0), 15);
    assert_eq!(shown(11.0, 1.0, EmitterFlags::RANDOM, 7), 1, "6 steps for a picture, and 16 pictures");
    let values = EmitterValues { first_picture: 3.0, last_picture: 7.0, ..values() };
    let mut random = Random::new(9);
    let mut firsts: Vec<i32> =
        (0..200).map(|_| Picture::first(&values, EmitterFlags::RANDOM, &mut random).number).collect();
    firsts.sort_unstable();
    firsts.dedup();
    assert_eq!(firsts, [3, 4, 5, 6, 7]);
}

#[test]
fn the_same_seed_and_steps_give_the_same_particles() {
    let run_with = |seed| {
        let node = node(EmitterUpdate::Fountain, ParticleShape::Normal, EmitterFlags::RANDOM | EmitterFlags::BOUNCE);
        let mut emitter = Emitter::new(&node, seed);
        let values = EmitterValues { spread: 2.0, random_velocity: 1.0, mass: 1.0, area: [50.0; 2], ..values() };
        run(&mut emitter, 200, with(values, |step, input| input.place = at(0.0, step as f32 * 0.01, 1.0)));
        emitter.particles().copied().collect::<Vec<_>>()
    };
    assert_eq!(run_with(4), run_with(4));
    assert_ne!(run_with(4), run_with(5));
}

#[test]
fn broken_numbers_neither_panic_nor_fill_the_memory() {
    let mut random = Random::new(77);
    let odd = [0.0, -1.0, 1e30, -1e30, f32::NAN, f32::INFINITY, 1e-30, 255.0, 0.01];
    for update in [EmitterUpdate::Fountain, EmitterUpdate::Single, EmitterUpdate::Explosion, EmitterUpdate::Lightning] {
        for shape in [ParticleShape::Normal, ParticleShape::Linked, ParticleShape::MotionBlur] {
            for flags in [0, 0x1fff, 0x1, 0x3, 0x120] {
                let mut pick = || odd[random.below(odd.len() as i32) as usize];
                let values = EmitterValues::read(|_, _| pick(), |_, _| Vec3::splat(1.0));
                let node = model::Emitter {
                    branch_count: u32::MAX,
                    spawn_along_path: flags == 0x120,
                    ..node(update, shape, EmitterFlags(flags))
                };
                let mut emitter = Emitter::new(&node, 5);
                run(
                    &mut emitter,
                    5,
                    with(values, |step, input| {
                        input.place = at(step as f32 * 1e6, 0.0, 1.0);
                        input.target = Some(at(1.0, step as f32, 0.0));
                        input.detonates = step == 2;
                    }),
                );
                assert!(emitter.particles().count() <= MOST_PARTICLES);
                let mut list = QuadList::default();
                let show = EmitterShow { values: &values, share: 0.5, scale: 1.0, opacity: 1.0 };
                emitter.draw(&show, &View::new(Vec3::ZERO, Vec3::Y, Vec3::Z), &mut list);
            }
        }
    }
}
