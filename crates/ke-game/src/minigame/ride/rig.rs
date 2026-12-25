use std::collections::BTreeSet;
use std::sync::{Arc, OnceLock};

use ke_formats::model::{Animation, Joints, Model, NodeKind, Property, Value};
use ke_math::{Affine3, Vec3};

/// A model and those that it builds on, with the clips of all of them.
#[derive(Debug)]
pub(crate) struct Rig {
    /// The model itself, then the nearest one that it builds on, and so on.
    models: Vec<Arc<Model>>,
    clips: Vec<Clip>,
    /// Whether anything of it can be seen. Most tracks and boxes to run into have nothing.
    pub is_seen: bool,
}

#[derive(Debug)]
struct Clip {
    /// Which of the models has it, and its place there.
    model: usize,
    animation: usize,
    /// The numbers of the nodes that it moves, each with the property that changes.
    moves: BTreeSet<(i16, u16)>,
    /// Which of its nodes moves which of the model. Most clips never play.
    joints: OnceLock<Joints>,
}

impl Rig {
    /// Joins a model, which is the first one, and those that it builds on.
    ///
    /// # Panics
    ///
    /// Panics when there isn't even one.
    pub fn new(models: Vec<Arc<Model>>) -> Self {
        let clips = models.iter().enumerate().flat_map(|(model, own)| {
            own.animations.iter().enumerate().map(move |(animation, clip)| {
                let moved = |node| clip.node_tracks(node).map(|track| track.property.0);
                let moves = clip.nodes.iter().flat_map(|node| moved(node).map(|property| (node.part, property)));
                Clip { model, animation, moves: moves.collect(), joints: OnceLock::new() }
            })
        });
        let clips = clips.collect();
        let is_seen = models[0].nodes.iter().any(|node| match &node.kind {
            NodeKind::Dummy | NodeKind::Camera => false,
            NodeKind::Mesh(mesh) => mesh.render,
            NodeKind::Light(_) | NodeKind::Emitter(_) | NodeKind::Reference(_) => true,
        });
        Self { models, clips, is_seen }
    }

    /// The model itself.
    pub fn model(&self) -> &Model {
        &self.models[0]
    }

    /// The number of the clip with this name, without regard to case: of the model itself, or else of the nearest one that it
    /// builds on. When none has it, it is the clip `default` of the last one (K1 0x004822a0).
    pub fn find(&self, name: &str) -> Option<u32> {
        let has_name = |clip: &Clip, name: &str| self.animation(clip).name.eq_ignore_ascii_case(name);
        let is_default = |clip: &Clip| clip.model == self.models.len() - 1 && has_name(clip, "default");
        let found = self.clips.iter().position(|clip| has_name(clip, name));
        found.or_else(|| self.clips.iter().position(is_default)).map(|number| number as u32)
    }

    /// The clip with this number.
    pub fn clip(&self, number: u32) -> Option<&Animation> {
        self.clips.get(number as usize).map(|clip| self.animation(clip))
    }

    /// Whether a clip moves everything that another one moves.
    pub fn covers(&self, clip: u32, other: u32) -> bool {
        let moves = |number: u32| self.clips.get(number as usize).map(|clip| &clip.moves);
        clip == other || moves(clip).zip(moves(other)).is_some_and(|(clip, other)| other.is_subset(clip))
    }

    /// What a clip gives a property of a node at a time in it, such as its place in the space of the node above. Nothing when
    /// the clip leaves it alone.
    pub fn value<V: Value>(&self, clip: u32, node: usize, property: Property, time: f32) -> Option<V> {
        let clip = self.clips.get(clip as usize)?;
        let (model, own) = (self.model(), &self.model().nodes[node]);
        if !clip.moves.contains(&(own.part, property.0)) {
            return None;
        }
        let animation = self.animation(clip);
        let partner = clip.joints.get_or_init(|| model.joints(animation)).get(node)?;
        let track = animation.node_tracks(&animation.nodes[partner]).find(|track| track.property == property)?;
        let value = V::sample(&track, time)?;
        if track.additive { Some(model.at_rest::<V>(own, property)?.plus(value, 1.0)) } else { Some(value) }
    }

    /// Where a node is in the space of the model at a moment of a clip, with nothing else playing, or else at rest.
    pub fn place(&self, node: usize, moment: Option<(u32, f32)>) -> Affine3 {
        let own = &self.model().nodes[node];
        let local = Affine3::from_scale_rotation_translation(
            Vec3::splat(self.value_or_rest(node, Property::SCALE, moment).unwrap_or(1.0)),
            self.value_or_rest(node, Property::ORIENTATION, moment).unwrap_or_default(),
            self.value_or_rest(node, Property::POSITION, moment).unwrap_or_default(),
        );
        own.parent.map_or(local, |parent| self.place(parent, moment) * local)
    }

    fn value_or_rest<V: Value>(&self, node: usize, property: Property, moment: Option<(u32, f32)>) -> Option<V> {
        let moved = moment.and_then(|(clip, time)| self.value(clip, node, property, time));
        moved.or_else(|| self.model().at_rest(&self.model().nodes[node], property))
    }

    fn animation(&self, clip: &Clip) -> &Animation {
        &self.models[clip.model].animations[clip.animation]
    }
}
