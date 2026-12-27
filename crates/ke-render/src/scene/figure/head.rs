use ke_anim::{Look, Pose, Skeleton};
use ke_math::{Affine3, Vec3};

/// Whom a head follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Gaze {
    /// A point in the world.
    pub(crate) target: Vec3,
    /// How far the head turns to each side, and up and down, in radians.
    pub(crate) arcs: [f32; 2],
}

/// The turn of a head that follows somebody, or goes back to what the clips say.
#[derive(Clone, Copy, Debug)]
pub(super) struct Head {
    /// Before and after a step of the game.
    looks: [Look; 2],
    /// The number of that step.
    step: u64,
}

/// The node that turns.
pub(super) const NECK: &str = "hturn_g";

/// The most steps that a head makes up for after it wasn't shown.
const MOST_STEPS: u64 = 15;

impl Head {
    /// Lets the steps go by up to `step`. `pose` gives the pose of a step without the head's own turn, and `place` is where
    /// the model stands. Nothing is left of a head that has let go.
    pub(super) fn follow<'a>(
        head: Option<Self>,
        gaze: Option<&Gaze>,
        step: u64,
        place: Affine3,
        skeleton: &Skeleton,
        pose: impl Fn(u64) -> Pose<'a>,
    ) -> Option<Self> {
        if head.is_none() && gaze.is_none() {
            return None;
        }
        let neck = skeleton.find_node(NECK)?;
        let mut head = match (head, gaze) {
            (Some(head), _) => head,
            (None, Some(gaze)) => {
                let before = step.saturating_sub(1);
                let look = Look::new(&pose(before), neck, gaze.arcs[0], gaze.arcs[1]);
                Self { looks: [look; 2], step: before }
            }
            (None, None) => return None,
        };
        head.step = head.step.max(step.saturating_sub(MOST_STEPS));
        while head.step < step {
            head.looks[0] = head.looks[1];
            match gaze {
                Some(gaze) => {
                    let mut nodes = vec![Affine3::IDENTITY; skeleton.model().nodes.len()];
                    pose(head.step).with_look(head.looks[0]).places(&mut nodes);
                    head.looks[1].follow(&nodes[neck], place.inverse().transform_point3(gaze.target));
                }
                None if !head.looks[1].let_go() => return None,
                None => {}
            }
            head.step += 1;
        }
        Some(head)
    }

    /// The turn at a moment after a step.
    pub(super) fn look_at(&self, step: u64, fraction: f32) -> Look {
        if self.step > step { self.looks[0].between(&self.looks[1], fraction) } else { self.looks[1] }
    }
}
