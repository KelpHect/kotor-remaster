use ke_formats::ResRef;
use ke_formats::model::{Model, Property, Value};
use ke_frame::ObjectId;
use ke_math::{Affine3, Mat3, Quat, Vec3};
use ke_reflect::Reflect;

use super::clips::{Clips, Cue, How};
use super::course::Course;

/// A model of a race or a turret.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MinigameBody")]
pub struct Body {
    /// Its number in the picture. The first model of the player and of each enemy has the one that scripts know.
    pub id: ObjectId,
    /// The model.
    pub model: ResRef,
    /// What plays on it.
    pub clips: Clips,
    /// Where it is.
    pub position: Vec3,
    /// How it is turned.
    pub turn: Quat,
    /// Where it was in the step before. What lies between, it has passed.
    pub before: Vec3,
    /// Whether it goes along with the player's steering, and not only with the track.
    pub is_steered: bool,
    /// The nodes that other things hang on.
    hooks: Vec<Hook>,
    /// It plays its last clip and is gone afterwards.
    is_dying: bool,
}

/// A node that other things hang on, with all those above it, as the clips have moved them. The first one is the root.
///
/// Where a hook is depends on everything that has moved it: a clip pulls the nodes towards its own places bit by bit, and
/// they stay where the last one has left them.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MinigameHook")]
struct Hook {
    joints: Vec<Joint>,
}

/// A node and where it is in the space of the one above it.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "MinigameJoint")]
struct Joint {
    node: u32,
    position: Vec3,
    turn: Quat,
}

/// How the names of nodes begin that other things hang on: riders on a track, the camera, guns, and bullets that leave.
const HOOKS: [&str; 4] = ["modelhook", "camerahook", "gunbank", "bullethook"];

impl Hook {
    /// A node of a model at rest.
    fn new(model: &Model, node: usize) -> Self {
        let above = std::iter::successors(Some(node), |node| model.nodes[*node].parent);
        let joint = |node: usize| {
            let own = &model.nodes[node];
            let position = model.at_rest(own, Property::POSITION).unwrap_or(own.position);
            let turn = model.at_rest(own, Property::ORIENTATION).unwrap_or(own.orientation);
            Joint { node: node as u32, position, turn }
        };
        let mut joints: Vec<Joint> = above.map(joint).collect();
        joints.reverse();
        Self { joints }
    }

    /// Where the node is in the space of the model, and how it is turned.
    fn place(&self) -> (Vec3, Quat) {
        self.joints.iter().fold((Vec3::ZERO, Quat::IDENTITY), |(position, turn), joint| {
            (position + turn * joint.position, turn * joint.turn)
        })
    }
}

/// The last clip of a model.
const DIE: &str = "die";

impl Body {
    /// A model that has never been anywhere else.
    pub(super) fn new(course: &Course, id: ObjectId, model: ResRef, step: u64, (position, turn): (Vec3, Quat)) -> Self {
        let hooks = course.rig(model).map(|rig| {
            let nodes = rig.model().nodes.iter().enumerate();
            let is_hook = |name: &str| HOOKS.iter().any(|hook| starts_with(name, hook));
            nodes.filter(|(_, node)| is_hook(&node.name)).map(|(node, _)| Hook::new(rig.model(), node)).collect()
        });
        Self {
            id,
            model,
            clips: Clips::new(step),
            position,
            turn,
            before: position,
            is_steered: false,
            hooks: hooks.unwrap_or_default(),
            is_dying: false,
        }
    }

    /// The same model, but one that goes along with the player's steering, if `is_steered`.
    pub(super) fn steered(self, is_steered: bool) -> Self {
        Self { is_steered, ..self }
    }

    /// Plays a clip. Whether the model has it.
    pub(super) fn play(&mut self, course: &Course, clip: &str, how: How) -> bool {
        self.play_at(course, clip, 1.0, how)
    }

    /// Plays a clip at a speed.
    pub(super) fn play_at(&mut self, course: &Course, clip: &str, speed: f32, how: How) -> bool {
        course.rig(self.model).is_some_and(|rig| self.clips.start(rig, clip, speed, how))
    }

    /// Lets it play its last clip. Whether it has one.
    pub(super) fn die(&mut self, course: &Course) -> bool {
        if let Some(rig) = course.rig(self.model) {
            self.clips.clear(rig);
        }
        self.is_dying = self.play(course, DIE, How { once: true, ..How::default() });
        self.is_dying
    }

    /// Whether its last clip is over.
    pub(super) fn is_gone(&self) -> bool {
        self.is_dying && !self.clips.has(DIE)
    }

    /// Lets its clips go on for a step and move its hooks.
    pub(super) fn advance(&mut self, course: &Course, now: u64, cues: &mut Vec<Cue>) {
        let Some(rig) = course.rig(self.model) else { return };
        let Self { clips, hooks, .. } = self;
        clips.advance(rig, now, cues, |clip, time, weight| {
            for joint in hooks.iter_mut().flat_map(|hook| &mut hook.joints) {
                let node = joint.node as usize;
                let (position, turn) = (Property::POSITION, Property::ORIENTATION);
                let position = rig.value(clip, node, position, time).map(|goal| joint.position.blend(goal, weight));
                let turn = rig.value(clip, node, turn, time).map(|goal| joint.turn.blend(goal, weight));
                (joint.position, joint.turn) = (position.unwrap_or(joint.position), turn.unwrap_or(joint.turn));
            }
        });
    }

    /// Goes to another place.
    pub(super) fn go(&mut self, (position, turn): (Vec3, Quat)) {
        (self.before, self.position, self.turn) = (self.position, position, turn);
    }

    /// What takes the model from its own space to that of the area.
    pub(super) fn space(&self) -> Affine3 {
        Affine3::from_rotation_translation(self.turn, self.position)
    }

    /// Where a hook is in the area, and how it is turned. Nothing when the model has no node with this name.
    pub(super) fn hook(&self, course: &Course, name: &str) -> Option<(Vec3, Quat)> {
        self.hook_at(course.rig(self.model)?.model().find_node(name)?)
    }

    /// The same for a node by its place in the model.
    pub(super) fn hook_at(&self, node: usize) -> Option<(Vec3, Quat)> {
        let is_it = |hook: &&Hook| hook.joints.last().is_some_and(|joint| joint.node as usize == node);
        let (position, turn) = self.hooks.iter().find(is_it)?.place();
        Some((self.position + self.turn * position, self.turn * turn))
    }
}

/// Whether a name begins like this, without regard to case.
pub(super) fn starts_with(name: &str, start: &str) -> bool {
    name.get(..start.len()).is_some_and(|own| own.eq_ignore_ascii_case(start))
}

/// The turn that lets a model look along a line with its Y axis, level with the ground as far as that goes.
pub(super) fn along(line: Vec3) -> Quat {
    let ahead = line.normalize_or_zero();
    if ahead == Vec3::ZERO {
        return Quat::IDENTITY;
    }
    let right = ahead.cross(Vec3::Z).try_normalize().unwrap_or(Vec3::X);
    Quat::from_mat3(&Mat3::from_cols(right, ahead, right.cross(ahead)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_looks_along_a_line() {
        for line in [Vec3::Y, -Vec3::Y, Vec3::new(3.0, -2.0, 1.0), Vec3::Z, -Vec3::Z] {
            let turn = along(line * 7.0);
            assert!((turn * Vec3::Y).distance(line.normalize()) < 1e-5, "{line:?}");
        }
        assert!((along(Vec3::X) * Vec3::Z).distance(Vec3::Z) < 1e-5, "its top stays up");
        assert_eq!(along(Vec3::ZERO), Quat::IDENTITY);
    }
}
