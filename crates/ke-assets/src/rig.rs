use std::sync::Arc;

use ke_formats::model::{self, Emitter, Event, Light, ModelClass, NodeKind, Reference, TrackSpan, Tracks};
use ke_formats::{Game, ResRef};
use ke_math::{Quat, Vec3};
use ke_reflect::{DecodeError, Decoder, Encoder, Reflect, Type};

/// What moves and shines in a model: everything but its triangles.
///
/// It has the nodes with lights, emitters and hooks, their values at rest and the clips. Poses are made from it: hand the
/// models of [`Assets::rigs`](crate::Assets::rigs) to `ke_anim::Skeleton`.
#[derive(Clone, Debug, PartialEq)]
pub struct Rig {
    model: Arc<model::Model>,
}

/// The form in which it is stored.
#[derive(Reflect)]
#[reflect(name = "Rig")]
struct Stored {
    game: Game,
    name: Box<str>,
    supermodel: Option<ResRef>,
    animation_scale: f32,
    class: ModelClass,
    subclass: u8,
    fog: bool,
    nodes: Vec<Node>,
    animation_root: u32,
    clips: Vec<Clip>,
    rest: Tracks,
}

#[derive(Reflect)]
#[reflect(name = "RigNode")]
struct Node {
    name: Box<str>,
    part: i16,
    parent: Option<u32>,
    position: Vec3,
    orientation: Quat,
    kind: Kind,
    rest: TrackSpan,
}

#[derive(Reflect)]
#[reflect(name = "RigNodeKind")]
enum Kind {
    Dummy,
    Light(Box<Light>),
    Emitter(Box<Emitter>),
    Reference(Reference),
    Camera,
}

#[derive(Reflect)]
struct Clip {
    name: Box<str>,
    length: f32,
    transition: f32,
    nodes: Vec<ClipNode>,
    tracks: Tracks,
    events: Vec<Event>,
}

#[derive(Reflect)]
struct ClipNode {
    part: i16,
    parent: Option<u32>,
    tracks: TrackSpan,
}

impl Rig {
    /// Takes the triangles out of a model. Their nodes stay and are empty.
    pub(crate) fn new(mut model: model::Model) -> Self {
        for node in &mut model.nodes {
            if node.mesh().is_some() {
                node.kind = NodeKind::Dummy;
            }
        }
        Self { model: Arc::new(model) }
    }

    /// The model as its file has it, but with empty nodes where the triangles were.
    pub fn model(&self) -> &Arc<model::Model> {
        &self.model
    }
}

impl Reflect for Rig {
    fn describe() -> &'static Type {
        Stored::describe()
    }

    fn encode(&self, out: &mut Encoder) {
        let model = &*self.model;
        let node = |node: &model::Node| Node {
            name: node.name.clone(),
            part: node.part,
            parent: node.parent.map(|parent| parent as u32),
            position: node.position,
            orientation: node.orientation,
            kind: match &node.kind {
                NodeKind::Dummy | NodeKind::Mesh(_) => Kind::Dummy,
                NodeKind::Light(light) => Kind::Light(light.clone()),
                NodeKind::Emitter(emitter) => Kind::Emitter(emitter.clone()),
                NodeKind::Reference(reference) => Kind::Reference(reference.clone()),
                NodeKind::Camera => Kind::Camera,
            },
            rest: node.tracks,
        };
        let clip_node = |node: &model::AnimationNode| ClipNode {
            part: node.part,
            parent: node.parent.map(|parent| parent as u32),
            tracks: node.tracks,
        };
        let clip = |clip: &model::Animation| Clip {
            name: clip.name.clone(),
            length: clip.length,
            transition: clip.transition,
            nodes: clip.nodes.iter().map(clip_node).collect(),
            tracks: clip.tracks.clone(),
            events: clip.events.clone(),
        };
        let stored = Stored {
            game: model.game,
            name: model.name.clone(),
            supermodel: model.supermodel,
            animation_scale: model.animation_scale,
            class: model.class,
            subclass: model.subclass,
            fog: model.fog,
            nodes: model.nodes.iter().map(node).collect(),
            animation_root: model.animation_root as u32,
            clips: model.animations.iter().map(clip).collect(),
            rest: model.rest.clone(),
        };
        stored.encode(out);
    }

    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let stored = Stored::decode(input)?;
        let node = |node: Node| model::Node {
            name: node.name,
            part: node.part,
            parent: node.parent.map(|parent| parent as usize),
            position: node.position,
            orientation: node.orientation,
            kind: match node.kind {
                Kind::Dummy => NodeKind::Dummy,
                Kind::Light(light) => NodeKind::Light(light),
                Kind::Emitter(emitter) => NodeKind::Emitter(emitter),
                Kind::Reference(reference) => NodeKind::Reference(reference),
                Kind::Camera => NodeKind::Camera,
            },
            tracks: node.rest,
        };
        let clip_node = |node: ClipNode| model::AnimationNode {
            part: node.part,
            parent: node.parent.map(|parent| parent as usize),
            tracks: node.tracks,
        };
        let clip = |clip: Clip| model::Animation {
            name: clip.name,
            length: clip.length,
            transition: clip.transition,
            nodes: clip.nodes.into_iter().map(clip_node).collect(),
            tracks: clip.tracks,
            events: clip.events,
        };
        let model = model::Model {
            game: stored.game,
            name: stored.name,
            supermodel: stored.supermodel,
            animation_scale: stored.animation_scale,
            class: stored.class,
            subclass: stored.subclass,
            fog: stored.fog,
            nodes: stored.nodes.into_iter().map(node).collect(),
            animation_root: stored.animation_root as usize,
            animations: stored.clips.into_iter().map(clip).collect(),
            rest: stored.rest,
        };
        Ok(Self { model: Arc::new(model) })
    }
}

#[cfg(test)]
mod tests {
    use ke_formats::model::made_up;
    use ke_reflect::binary;

    use super::*;

    #[test]
    fn everything_but_the_triangles_comes_back() {
        for game in [Game::K1, Game::K2] {
            let files = made_up::model(game);
            let whole = model::Model::read(&files.mdl, &files.mdx).expect("a whole model");
            let rig = Rig::new(whole.clone());
            assert!(rig.model.nodes.iter().all(|node| node.mesh().is_none()));
            let kinds = |model: &model::Model| -> Vec<bool> {
                model.nodes.iter().map(|node| matches!(node.kind, NodeKind::Dummy | NodeKind::Mesh(_))).collect()
            };
            assert_eq!(kinds(&rig.model), kinds(&whole));
            assert_eq!((&rig.model.animations, &rig.model.rest), (&whole.animations, &whole.rest));
            assert_eq!(binary::from_bytes(&binary::to_bytes(&rig)), Ok(rig));
        }
    }
}
