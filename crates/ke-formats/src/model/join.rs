use ke_math::{Affine3, Vec3};

use super::{Animation, Model, Node, Property, Value};

/// Which nodes of a clip move the nodes of a model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Joints(Box<[u16]>);

/// The clip has no node for this one.
const NONE: u16 = u16::MAX;

impl Joints {
    /// The place among the clip's nodes of the one that moves a node of the model.
    pub fn get(&self, node: usize) -> Option<usize> {
        Some(self.0[node]).filter(|partner| *partner != NONE).map(usize::from)
    }
}

impl Model {
    /// Finds the node of a clip for every node of the model: root to root, then every child to the child with the same
    /// number. Siblings with one number go by their order (K1 0x00483d80, K2 0x004dfed0). The clip can be that of another
    /// model of the same kind.
    pub fn joints(&self, clip: &Animation) -> Joints {
        let mut children = vec![Vec::new(); clip.nodes.len()];
        for (index, node) in clip.nodes.iter().enumerate() {
            if let Some(parent) = node.parent {
                children[parent].push(index);
            }
        }
        let mut partners: Vec<Option<usize>> = Vec::with_capacity(self.nodes.len());
        let mut siblings = vec![0; self.nodes.len()];
        for node in &self.nodes {
            let partner = match node.parent {
                None => (!clip.nodes.is_empty()).then_some(0),
                Some(parent) => {
                    let place = siblings[parent];
                    siblings[parent] += 1;
                    let candidates =
                        partners[parent].filter(|_| node.part != -1).map_or(&[][..], |parent| &children[parent]);
                    let mut from_its_place = (0..candidates.len()).map(|i| candidates[(place + i) % candidates.len()]);
                    from_its_place.find(|candidate| clip.nodes[*candidate].part == node.part)
                }
            };
            partners.push(partner);
        }
        let root = self.animation_root;
        let below = |node: &usize| self.nodes[*node].parent.is_some_and(|parent| parent >= root);
        let end = (root + 1..self.nodes.len()).find(|node| !below(node)).unwrap_or(self.nodes.len());
        let number = |(node, partner): (usize, Option<usize>)| {
            let partner = partner.filter(|_| (root..end).contains(&node));
            partner.and_then(|partner| u16::try_from(partner).ok()).unwrap_or(NONE)
        };
        Joints(partners.into_iter().enumerate().map(number).collect())
    }

    /// The value of a property that a node has at rest.
    ///
    /// The original sets every node by the tracks of the model. [`Node::position`] and [`Node::orientation`] say the same,
    /// but without what rounding left of a turn, and that decides which way round a node goes that a clip turns by half a
    /// circle.
    pub fn at_rest<V: Value>(&self, node: &Node, property: Property) -> Option<V> {
        let track = self.rest_tracks(node).find(|track| track.property == property);
        track.and_then(|track| V::sample(&track, 0.0)).or_else(|| V::of_node(node, property))
    }

    /// Joins a clip of the model itself to it.
    pub fn join<'a>(&'a self, clip: &'a Animation) -> Joined<'a> {
        Joined { model: self, clip, joints: self.joints(clip) }
    }
}

/// A clip that is joined to its model, for rules that need to know where a hook is.
///
/// The same input gives the same bits on every machine. Whoever draws bodies takes the crate `ke-anim`, which knows the
/// clips of other models and lets many play at once.
#[derive(Clone, Debug)]
pub struct Joined<'a> {
    model: &'a Model,
    clip: &'a Animation,
    joints: Joints,
}

impl Joined<'_> {
    /// What the clip gives a property of a node at a time, such as its place or its turn in the space of its parent.
    /// `None` when the clip leaves it alone.
    pub fn value<V: Value>(&self, node: usize, property: Property, time: f32) -> Option<V> {
        let partner = &self.clip.nodes[self.joints.get(node)?];
        let track = self.clip.node_tracks(partner).find(|track| track.property == property)?;
        let value = V::sample(&track, time)?;
        if track.additive {
            return Some(self.model.at_rest::<V>(&self.model.nodes[node], property)?.plus(value, 1.0));
        }
        Some(value)
    }

    /// The place of a node in the space of the model at a time, with nothing else playing.
    pub fn place(&self, node: usize, time: f32) -> Affine3 {
        let mut place = self.local(node, time);
        let mut above = self.model.nodes[node].parent;
        while let Some(parent) = above {
            place = self.local(parent, time) * place;
            above = self.model.nodes[parent].parent;
        }
        place
    }

    /// The place of a node in the space of its parent.
    fn local(&self, node: usize, time: f32) -> Affine3 {
        Affine3::from_scale_rotation_translation(
            Vec3::splat(self.value_or_rest(node, Property::SCALE, time)),
            self.value_or_rest(node, Property::ORIENTATION, time),
            self.value_or_rest(node, Property::POSITION, time),
        )
    }

    fn value_or_rest<V: Value + Default>(&self, node: usize, property: Property, time: f32) -> V {
        let rest = || self.model.at_rest(&self.model.nodes[node], property);
        self.value(node, property, time).or_else(rest).unwrap_or_default()
    }
}
