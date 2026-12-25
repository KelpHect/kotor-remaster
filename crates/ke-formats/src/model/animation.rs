use ke_reflect::Reflect;

use super::{Track, TrackSpan, Tracks};

/// A clip: key frames for the nodes it moves.
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    /// The name, as the file spells it. Look it up without regard to case.
    pub name: Box<str>,
    /// The length in seconds. Clips that hold one pose have a length of 0.
    pub length: f32,
    /// How many seconds the game takes to blend into the clip.
    pub transition: f32,
    /// The clip's own tree, each node after its parent. It joins a model's nodes from the root down, by number.
    pub nodes: Vec<AnimationNode>,
    /// The key frames of all nodes, by [`AnimationNode::tracks`].
    pub tracks: Tracks,
    /// What happens at which moment, in the order of the file.
    pub events: Vec<Event>,
}

/// A node of a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AnimationNode {
    /// The number of the model's node it moves, as in [`Node::part`](super::Node::part).
    pub part: i16,
    /// The parent's place in [`Animation::nodes`].
    pub parent: Option<usize>,
    /// Its key frames in [`Animation::tracks`].
    pub tracks: TrackSpan,
}

/// A moment of a clip with a name, such as a foot touching the ground.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Event {
    /// Seconds from the start of the clip.
    pub time: f32,
    /// What happens.
    pub name: Box<str>,
}

impl Animation {
    /// The key frames of one node.
    pub fn node_tracks(&self, node: &AnimationNode) -> impl Iterator<Item = Track<'_>> {
        self.tracks.span(node.tracks)
    }
}
