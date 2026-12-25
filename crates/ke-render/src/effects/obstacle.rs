use std::sync::Arc;

use ke_anim::{Moment, Pose, Skeleton};
use ke_assets::Shape;
use ke_formats::model::ModelClass;
use ke_math::{Affine3, Vec3};

use super::surfaces::Face;

/// An object that can stand between the camera and a light: a door, a thing, or a creature with the simple meshes on its
/// bones (K1 0x0043eb80).
#[derive(Clone, Debug)]
pub(crate) struct Obstacle {
    shape: Arc<Shape>,
    /// No part of it is farther than this from where it stands, whatever it does.
    reach: f32,
}

/// Objects that are fainter than this hide nothing.
const FAINTEST: f32 = 0.25;

impl Obstacle {
    pub(crate) fn new(shape: Arc<Shape>, skeleton: &Skeleton) -> Self {
        let mut nodes = vec![Affine3::IDENTITY; skeleton.model().nodes.len()];
        Pose::new(skeleton, &[], None, Moment::default()).places(&mut nodes);
        let points = shape.parts.iter().flat_map(|part| {
            let place = nodes.get(part.node as usize).copied().unwrap_or(Affine3::IDENTITY);
            part.positions.iter().map(move |at| place.transform_point3(*at).length())
        });
        // Arms and doors reach farther in a clip than at rest.
        Self { reach: points.fold(0.0, f32::max) * 2.0, shape }
    }

    /// Whether objects of this kind hide a light at all. Effects and pieces of ground don't.
    pub(crate) fn hides(class: ModelClass, opacity: f32) -> bool {
        !matches!(class, ModelClass::Effect | ModelClass::Tile) && opacity >= FAINTEST
    }

    /// Whether one of its faces is on the way from one point to another. The object stands at `place`.
    pub(crate) fn blocks(&self, from: Vec3, to: Vec3, place: &Affine3, pose: impl FnOnce() -> Vec<Affine3>) -> bool {
        let way = to - from;
        let share = ((place.translation - from).dot(way) / way.length_squared()).clamp(0.0, 1.0);
        let reach = self.reach * place.matrix3.x_axis.length();
        if (from + way * share).distance_squared(place.translation) > reach * reach {
            return false;
        }
        let nodes = pose();
        self.shape.parts.iter().any(|part| {
            let Some(node) = nodes.get(part.node as usize) else { return false };
            let to_node = (*place * *node).inverse();
            let (from, to) = (to_node.transform_point3(from), to_node.transform_point3(to));
            part.triangles.iter().any(|triangle| {
                let corners = triangle.map(|vertex| part.positions[usize::from(vertex)]);
                Face::new(corners).is_some_and(|face| face.crossing(from, to).is_some())
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use ke_assets::ShapePart;
    use ke_formats::model::NodeKind;

    use super::*;
    use crate::effects::made_up::{MadeUp, skeleton};

    #[test]
    fn a_door_hides_what_is_behind_it_until_it_opens() {
        // A leaf of 2 by 3 m that faces -Y, 1 m to the right of the middle.
        let leaf = MadeUp::node("leaf", 0, Vec3::X, NodeKind::Dummy);
        let skeleton = skeleton(vec![leaf], &[]);
        let corners = [Vec3::NEG_X, Vec3::X, Vec3::new(1.0, 0.0, 3.0), Vec3::new(-1.0, 0.0, 3.0)];
        let part = ShapePart {
            node: 1,
            is_drawn: true,
            positions: corners.to_vec(),
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            ground: None,
        };
        let door = Obstacle::new(Arc::new(Shape { parts: vec![part] }), &skeleton);
        let place = Affine3::from_translation(Vec3::new(10.0, 20.0, 0.0));
        let blocks = |from: Vec3, to: Vec3, leaf: Vec3| {
            let nodes = vec![Affine3::IDENTITY, Affine3::from_translation(leaf)];
            door.blocks(from, to, &place, || nodes)
        };
        let (eye, light) = (Vec3::new(11.0, 15.0, 1.7), Vec3::new(11.0, 40.0, 1.7));
        assert!(blocks(eye, light, Vec3::X));
        assert!(!blocks(eye, light, Vec3::new(3.5, 0.0, 0.0)), "it is open");
        assert!(!blocks(light, eye, Vec3::X), "from behind");
        let beside = Vec3::new(0.0, 30.0, 0.0);
        assert!(!door.blocks(eye + beside, light + beside, &place, || unreachable!("it is too far away")));
    }

    #[test]
    fn effects_and_faint_things_hide_nothing() {
        assert!(Obstacle::hides(ModelClass::Character, 1.0) && Obstacle::hides(ModelClass::Other, 0.25));
        assert!(!Obstacle::hides(ModelClass::Effect, 1.0) && !Obstacle::hides(ModelClass::Door, 0.24));
    }
}
