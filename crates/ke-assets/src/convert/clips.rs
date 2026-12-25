use ke_formats::model;

use crate::{Clip, ClipNode, Clips};

/// Takes the clips from a model.
pub(crate) fn convert(model: model::Model) -> Clips {
    let clips = model.animations.into_iter().map(|clip| {
        let nodes = clip.nodes.iter().map(|node| ClipNode {
            part: node.part,
            parent: node.parent.map(|parent| parent as u32),
            tracks: node.tracks,
        });
        Clip {
            nodes: nodes.collect(),
            name: clip.name,
            length: clip.length,
            transition: clip.transition,
            tracks: clip.tracks,
            events: clip.events,
        }
    });
    Clips { supermodel: model.supermodel, clips: clips.collect() }
}
