//! A small figure with clips of every kind.

use std::sync::Arc;

use ke_formats::model::{
    Animation, AnimationNode, Event, Keys, Model, ModelClass, Node, NodeKind, Property, Track, TrackSpan, Tracks,
};
use ke_formats::{Game, ResRef};
use ke_math::{Quat, Vec3};

/// The key frames of one property.
pub enum Frames {
    /// Steps away from the place at rest.
    Position(Vec<(f32, Vec3)>),
    /// Turns about Z in radians.
    Turn(Vec<(f32, f32)>),
    /// Sizes.
    Scale(Vec<(f32, f32)>),
    /// Opacities.
    Alpha(Vec<(f32, f32)>),
}

/// The nodes: name, number, parent and place at rest.
const NODES: [(&str, i16, Option<usize>, Vec3); 6] = [
    ("figure", 0, None, Vec3::ZERO),
    ("hip", 1, Some(0), Vec3::new(0.0, 0.0, 1.0)),
    ("rhand", 2, Some(1), Vec3::new(1.0, 0.0, 0.5)),
    ("cloak", -1, Some(1), Vec3::new(0.0, -1.0, 0.0)),
    ("neck", 3, Some(1), Vec3::new(0.0, 0.0, 1.0)),
    ("jaw", 4, Some(4), Vec3::new(0.0, 0.25, 0.25)),
];

/// The places of the nodes.
pub const HIP: usize = 1;
pub const HAND: usize = 2;
pub const CLOAK: usize = 3;
pub const NECK: usize = 4;
pub const JAW: usize = 5;

fn add(tracks: &mut Tracks, frames: &[Frames]) -> TrackSpan {
    /// The keys of a track, which a [`Track`] only borrows.
    struct Owned {
        property: Property,
        times: Vec<f32>,
        places: Vec<Vec3>,
        turns: Vec<Quat>,
        numbers: Vec<f32>,
    }
    let owned = frames.iter().map(|frames| {
        let (mut places, mut turns, mut numbers) = (Vec::new(), Vec::new(), Vec::new());
        let mut split = |keys: &[(f32, f32)]| {
            let (times, values): (Vec<f32>, _) = keys.iter().copied().unzip();
            numbers = values;
            times
        };
        let (property, times) = match frames {
            Frames::Position(keys) => {
                places = keys.iter().map(|(_, place)| *place).collect();
                (Property::POSITION, keys.iter().map(|(time, _)| *time).collect())
            }
            Frames::Turn(keys) => {
                turns = keys.iter().map(|(_, angle)| Quat::from_rotation_z(*angle)).collect();
                (Property::ORIENTATION, keys.iter().map(|(time, _)| *time).collect())
            }
            Frames::Scale(keys) => (Property::SCALE, split(keys)),
            Frames::Alpha(keys) => (Property::ALPHA, split(keys)),
        };
        Owned { property, times, places, turns, numbers }
    });
    let owned: Vec<Owned> = owned.collect();
    let views = owned.iter().map(|track| Track {
        property: track.property,
        additive: track.property == Property::POSITION,
        times: &track.times,
        keys: match track.property {
            Property::POSITION => Keys::Vectors(&track.places),
            Property::ORIENTATION => Keys::Rotations(&track.turns),
            _ => Keys::Scalars(&track.numbers),
        },
    });
    tracks.add(&views.collect::<Vec<_>>())
}

/// A clip that moves some of the nodes, with an event at every given time.
pub fn clip(
    name: &str,
    length: f32,
    transition: f32,
    events: &[(f32, &str)],
    moves: Vec<(usize, Vec<Frames>)>,
) -> Animation {
    let mut tracks = Tracks::default();
    let nodes = NODES.iter().enumerate().map(|(place, (_, part, parent, _))| {
        let frames = moves.iter().find(|(node, _)| *node == place);
        AnimationNode {
            part: *part,
            parent: *parent,
            tracks: frames.map_or_else(Default::default, |(_, frames)| add(&mut tracks, frames)),
        }
    });
    let nodes = nodes.collect();
    let events = events.iter().map(|(time, name)| Event { time: *time, name: (*name).into() }).collect();
    Animation { name: name.into(), length, transition, nodes, tracks, events }
}

/// A figure with these clips.
pub fn model(name: &str, animation_scale: f32, animations: Vec<Animation>) -> Arc<Model> {
    let mut rest = Tracks::default();
    let nodes = NODES.iter().enumerate().map(|(place, (name, part, parent, position))| Node {
        name: (*name).into(),
        part: *part,
        parent: *parent,
        position: *position,
        orientation: Quat::IDENTITY,
        kind: NodeKind::Dummy,
        tracks: if place == CLOAK { add(&mut rest, &[Frames::Alpha(vec![(0.0, 0.75)])]) } else { Default::default() },
    });
    Arc::new(Model {
        game: Game::K1,
        name: name.into(),
        supermodel: ResRef::new("base"),
        animation_scale,
        class: ModelClass::Character,
        subclass: 0,
        fog: true,
        nodes: nodes.collect(),
        animation_root: 0,
        animations,
        rest,
    })
}
