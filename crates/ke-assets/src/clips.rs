use ke_formats::ResRef;
use ke_formats::model::{Event, Track, TrackSpan, Tracks};
use ke_reflect::Reflect;

/// The clips of a model file, which models that build on it play too.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Clips {
    /// The model whose clips are searched after these.
    pub supermodel: Option<ResRef>,
    /// The clips, in the order of the file.
    pub clips: Vec<Clip>,
}

/// Key frames for the nodes of a model.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Clip {
    /// The name, as the file spells it. Look it up without regard to case.
    pub name: Box<str>,
    /// The length in seconds. Clips that hold one pose have a length of 0.
    pub length: f32,
    /// How many seconds the game takes to blend into the clip.
    pub transition: f32,
    /// The clip's own tree, each node after its parent. It joins a model's nodes from the root down, by number.
    pub nodes: Vec<ClipNode>,
    /// The key frames of all nodes, by [`ClipNode::tracks`].
    pub tracks: Tracks,
    /// What happens at which moment, in the order of the file.
    pub events: Vec<Event>,
}

/// A node of a clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct ClipNode {
    /// The number of the model's node it moves, as in [`Node::part`](crate::Node::part).
    pub part: i16,
    /// The parent's place in [`Clip::nodes`].
    pub parent: Option<u32>,
    /// Its key frames in [`Clip::tracks`].
    pub tracks: TrackSpan,
}

impl Clips {
    /// The clip with this name, without regard to case. The clips of the supermodel aren't searched.
    pub fn find(&self, name: &str) -> Option<&Clip> {
        self.clips.iter().find(|clip| clip.name.eq_ignore_ascii_case(name))
    }
}

impl Clip {
    /// The key frames of one node.
    pub fn node_tracks(&self, node: &ClipNode) -> impl Iterator<Item = Track<'_>> {
        self.tracks.span(node.tracks)
    }
}
