//! Models for tests, built in code.

use std::sync::Arc;

use ke_anim::Skeleton;
use ke_formats::Game;
use ke_formats::model::{
    Animation, AnimationNode, Event, Keys, Model, ModelClass, Node, NodeKind, Property, Track, TrackSpan, Tracks,
};
use ke_math::{Quat, Vec3};

/// A node at a place in its parent, with values that never change.
pub(crate) struct MadeUp {
    pub(crate) name: &'static str,
    pub(crate) parent: Option<usize>,
    pub(crate) position: Vec3,
    pub(crate) kind: NodeKind,
    pub(crate) numbers: Vec<(Property, f32)>,
    pub(crate) colors: Vec<(Property, Vec3)>,
}

impl MadeUp {
    pub(crate) fn node(name: &'static str, parent: usize, position: Vec3, kind: NodeKind) -> Self {
        Self { name, parent: Some(parent), position, kind, numbers: Vec::new(), colors: Vec::new() }
    }
}

/// A clip: its name, its length, its events, and what it does with one number of a node.
pub(crate) type MadeUpClip<'a> = (&'a str, f32, &'a [(f32, &'a str)], Option<(usize, Property, &'a [(f32, f32)])>);

/// A skeleton with a root and these nodes below it. The first of them has number 1.
pub(crate) fn skeleton(nodes: Vec<MadeUp>, clips: &[MadeUpClip<'_>]) -> Skeleton {
    let root = MadeUp { parent: None, ..MadeUp::node("root", 0, Vec3::ZERO, NodeKind::Dummy) };
    let nodes: Vec<MadeUp> = std::iter::once(root).chain(nodes).collect();
    let clips = clips.iter().map(|clip| animation(&nodes, clip)).collect();
    let mut rest = Tracks::default();
    let nodes = nodes.into_iter().zip(0..).map(|(node, part)| {
        let numbers =
            node.numbers.iter().map(|(property, value)| (*property, Keys::Scalars(std::slice::from_ref(value))));
        let colors =
            node.colors.iter().map(|(property, value)| (*property, Keys::Vectors(std::slice::from_ref(value))));
        let track = |(property, keys)| Track { property, additive: false, times: &[0.0], keys };
        let tracks: Vec<Track<'_>> = numbers.chain(colors).map(track).collect();
        Node {
            name: node.name.into(),
            part,
            parent: node.parent,
            position: node.position,
            orientation: Quat::IDENTITY,
            tracks: rest.add(&tracks),
            kind: node.kind,
        }
    });
    let nodes = nodes.collect();
    let model = Model {
        game: Game::K1,
        name: "made_up".into(),
        supermodel: None,
        animation_scale: 1.0,
        class: ModelClass::Effect,
        subclass: 0,
        fog: true,
        nodes,
        animation_root: 0,
        animations: clips,
        rest,
    };
    Skeleton::new(Arc::new(model), &[])
}

fn animation(nodes: &[MadeUp], (name, length, events, change): &MadeUpClip<'_>) -> Animation {
    let mut tracks = Tracks::default();
    let nodes = nodes.iter().enumerate().zip(0..).map(|((place, node), part)| {
        let tracks = match change {
            Some((changed, property, keys)) if *changed == place => {
                let (times, values): (Vec<f32>, Vec<f32>) = keys.iter().copied().unzip();
                let keys = Keys::Scalars(&values);
                tracks.add(&[Track { property: *property, additive: false, times: &times, keys }])
            }
            _ => TrackSpan::default(),
        };
        AnimationNode { part, parent: node.parent, tracks }
    });
    let nodes = nodes.collect();
    let events = events.iter().map(|(time, name)| Event { time: *time, name: (*name).into() }).collect();
    Animation { name: (*name).into(), length: *length, transition: 0.0, nodes, tracks, events }
}
