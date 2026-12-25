use ke_formats::model::{EmitterFlags, EmitterUpdate, ParticleShape};

use super::*;
use crate::effects::emitter::tests::{input, node, values};
use crate::effects::{EmitterValues, Placement};

/// The numbers of the first bolt of `v_lightnx_dur`, without its branches.
fn lightning() -> EmitterValues {
    let lightning = Lightning {
        delay: 0.08,
        radius: 0.3,
        scale: 0.5,
        subdivision: 3.0,
        zigzag: 20.0,
        control_points: 0.2,
        control_radius: 2.0,
        control_delay: 0.08,
        tangent_spread: 20.0,
        tangent_length: 0.1,
    };
    EmitterValues { lightning, ..values() }
}

fn emitter(branch_count: u32, smoothing: u32) -> model::Emitter {
    let node = node(EmitterUpdate::Lightning, ParticleShape::Linked, EmitterFlags::default());
    model::Emitter { branch_count, control_point_smoothing: smoothing, ..node }
}

fn place(x: f32, y: f32, z: f32) -> Placement {
    Placement { position: Vec3::new(x, y, z), turn: Quat::IDENTITY }
}

/// A bolt with its random numbers.
struct Run(Bolt, Random);

impl Run {
    fn new() -> Self {
        Self(Bolt::default(), Random::new(5))
    }

    fn steps(&mut self, node: &model::Emitter, values: &EmitterValues, steps: usize, target: Option<Placement>) {
        (0..steps).for_each(|_| self.0.step(node, &EmitterInput { target, ..input(values) }, &mut self.1));
    }

    fn shape(&self) -> Vec<Vec3> {
        self.0.main.iter().flat_map(|main| main.points.iter().map(Point::position)).collect()
    }
}

#[test]
fn a_bolt_goes_from_the_emitter_to_its_target_and_strays_in_between() {
    let mut bolt = Run::new();
    let (node, values) = (emitter(0, 0), lightning());
    bolt.steps(&node, &values, 1, None);
    assert_eq!(bolt.shape(), [], "there is nothing to aim at");
    bolt.steps(&node, &values, 1, Some(place(10.0, 0.0, 0.0)));
    let points = bolt.shape();
    // Three points on a metre and two more.
    assert_eq!((points.len(), points[0], points[31]), (32, Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0)));
    let straightest = points.iter().map(|point| point.y.hypot(point.z)).fold(0.0, f32::max);
    assert!((0.2..6.0).contains(&straightest), "{straightest}");
}

#[test]
fn it_keeps_its_shape_for_its_delay() {
    let mut bolt = Run::new();
    let (node, values) = (emitter(0, 0), lightning());
    let target = Some(place(10.0, 0.0, 0.0));
    bolt.steps(&node, &values, 1, target);
    let mut shapes = Vec::new();
    for _ in 0..30 {
        bolt.steps(&node, &values, 1, target);
        shapes.push(bolt.shape());
    }
    let changes: Vec<bool> = shapes.windows(2).map(|pair| pair[0] != pair[1]).collect();
    // 0.08 s are 4.8 steps, so a shape lasts 5.
    assert_eq!(changes.iter().filter(|change| **change).count(), 6, "{changes:?}");
    // The points stay on their curve when only the curve bends: without straying they are the same in every step.
    let calm = Lightning { control_delay: 1e9, delay: 1e9, ..values.lightning };
    let calm = EmitterValues { lightning: calm, ..values };
    let mut bolt = Run::new();
    bolt.steps(&node, &calm, 1, target);
    let before = bolt.shape();
    bolt.steps(&node, &calm, 20, target);
    let farthest = before.iter().zip(bolt.shape()).map(|(a, b)| a.distance(b)).fold(0.0, f32::max);
    assert!(farthest < 1e-4, "{farthest}");
}

#[test]
fn it_turns_with_its_ends_between_two_shapes() {
    let mut bolt = Run::new();
    let (node, mut values) = (emitter(0, 0), lightning());
    (values.lightning.delay, values.lightning.control_delay) = (1e9, 1e9);
    bolt.steps(&node, &values, 2, Some(place(10.0, 0.0, 0.0)));
    let before = bolt.shape();
    bolt.steps(&node, &values, 1, Some(place(0.0, 10.0, 0.0)));
    let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    // The curve turns, what strays from it stays.
    let main = bolt.0.main.as_ref().expect("there is a target");
    for (point, before) in main.points.iter().zip(before) {
        assert!((turn * (before - point.offset) + point.offset).distance(point.position()) < 1e-4);
    }
}

#[test]
fn a_smooth_bolt_moves_in_every_step() {
    let mut bolt = Run::new();
    let node = emitter(0, 1);
    let mut values = lightning();
    (values.lightning.delay, values.lightning.control_delay) = (1e9, 0.5);
    let target = Some(place(20.0, 0.0, 0.0));
    bolt.steps(&node, &values, 40, target);
    let mut last = bolt.shape();
    for _ in 0..10 {
        bolt.steps(&node, &values, 1, target);
        let next = bolt.shape();
        let farthest = last.iter().zip(&next).map(|(a, b)| a.distance(*b)).fold(0.0, f32::max);
        assert!((1e-4..0.5).contains(&farthest), "{farthest}");
        last = next;
    }
}

#[test]
fn branches_leave_the_bolt_and_get_smaller() {
    let mut bolt = Run::new();
    let (node, values) = (emitter(4, 0), lightning());
    let mut most = 0;
    for _ in 0..60 {
        bolt.steps(&node, &values, 1, Some(place(10.0, 0.0, 0.0)));
        let points = bolt.shape();
        most = most.max(bolt.0.active);
        assert_eq!(bolt.0.strands().count(), bolt.0.active + 1);
        for branch in bolt.0.strands().filter(|strand| strand.is_branch) {
            assert!((0.1..0.9).contains(&branch.size));
            let start = branch.points[0].position();
            assert!(start.distance(points[branch.root]) < 1e-4, "{start:?} is not on the bolt");
            let end = branch.points[branch.points.len() - 1].on_curve;
            let missed = end.distance(Vec3::new(10.0, 0.0, 0.0));
            assert!(branch.size <= 0.5 || missed < 1e-3, "a long one misses the target by {missed} m");
        }
    }
    assert!(most >= 1, "60 steps have some branches");
}

#[test]
fn a_wide_target_is_hit_beside_its_middle() {
    let mut bolt = Run::new();
    let values = EmitterValues { target_size: 0.5, ..lightning() };
    bolt.steps(&emitter(0, 0), &values, 1, Some(place(10.0, 0.0, 0.0)));
    let end = *bolt.shape().last().expect("the bolt has points");
    let beside = (end - Vec3::new(10.0, 0.0, 0.0)).abs();
    assert!(beside != Vec3::ZERO && beside.max_element() < 0.25, "{beside:?}");
}
