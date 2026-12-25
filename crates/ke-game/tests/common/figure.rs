//! Models made in code, for tests of what hangs on their nodes and happens in their clips.

#![allow(dead_code, reason = "each test program uses a part of it")]

use std::sync::Arc;

use ke_formats::Game;
use ke_formats::model::{
    Animation, AnimationNode, Event, Face, Keys, Mesh, MeshKind, Model, ModelClass, Node, NodeKind, Property, Track,
    TrackSpan, Tracks,
};
use ke_math::{Quat, Vec2, Vec3};

/// A model that grows node by node. All nodes hang on the first one, which has the name of the model.
pub struct Figure {
    nodes: Vec<(String, Vec3, Option<f32>)>,
    clips: Vec<Clip>,
}

struct Clip {
    name: String,
    length: f32,
    transition: f32,
    marks: Vec<(f32, String)>,
    /// The node that it moves, and how far from its place that is at the start and at the end.
    way: Option<(String, [Vec3; 2])>,
}

impl Figure {
    pub fn new(name: &str) -> Self {
        Self { nodes: vec![(name.to_owned(), Vec3::ZERO, None)], clips: Vec::new() }
    }

    /// Adds a place without anything to see.
    pub fn node(mut self, name: &str, position: Vec3) -> Self {
        self.nodes.push((name.to_owned(), position, None));
        self
    }

    /// Adds a cube with its middle here, whose sides are `half` metres away from there.
    pub fn cube(mut self, name: &str, position: Vec3, half: f32) -> Self {
        self.nodes.push((name.to_owned(), position, Some(half)));
        self
    }

    /// Adds a clip that moves nothing, with something that happens at these times.
    pub fn clip(mut self, name: &str, length: f32, marks: &[(f32, &str)]) -> Self {
        let marks = marks.iter().map(|(time, mark)| (*time, (*mark).to_owned())).collect();
        self.clips.push(Clip { name: name.to_owned(), length, transition: 0.0, marks, way: None });
        self
    }

    /// Lets the last clip move a node away from its place at an even speed.
    pub fn moving(self, node: &str, way: Vec3) -> Self {
        self.with_way(node, [Vec3::ZERO, way])
    }

    /// Lets the last clip hold a node so far away from its place.
    pub fn holding(self, node: &str, away: Vec3) -> Self {
        self.with_way(node, [away; 2])
    }

    fn with_way(mut self, node: &str, way: [Vec3; 2]) -> Self {
        self.clips.last_mut().expect("there is a clip").way = Some((node.to_owned(), way));
        self
    }

    /// Lets the last clip take so many seconds to win the model over.
    pub fn blending(mut self, seconds: f32) -> Self {
        self.clips.last_mut().expect("there is a clip").transition = seconds;
        self
    }

    pub fn model(self) -> Arc<Model> {
        let nodes = self.nodes.iter().enumerate().map(|(part, (name, position, half))| Node {
            name: name.as_str().into(),
            part: part as i16,
            parent: (part > 0).then_some(0),
            position: *position,
            orientation: Quat::IDENTITY,
            kind: half.map_or(NodeKind::Dummy, |half| NodeKind::Mesh(Box::new(cube(half)))),
            tracks: TrackSpan::default(),
        });
        let animations = self.clips.iter().map(|clip| {
            let mut tracks = Tracks::default();
            let nodes = self.nodes.iter().enumerate().map(|(part, (name, ..))| {
                let way = clip.way.as_ref().filter(|(moved, _)| moved == name).map(|(_, way)| *way);
                AnimationNode {
                    part: part as i16,
                    parent: (part > 0).then_some(0),
                    tracks: way.map_or_else(TrackSpan::default, |keys| moves(&mut tracks, clip.length, keys)),
                }
            });
            let nodes = nodes.collect();
            let events = clip.marks.iter().map(|(time, name)| Event { time: *time, name: name.as_str().into() });
            Animation {
                name: clip.name.as_str().into(),
                length: clip.length,
                transition: clip.transition,
                nodes,
                tracks,
                events: events.collect(),
            }
        });
        Arc::new(Model {
            game: Game::K1,
            name: self.nodes[0].0.as_str().into(),
            supermodel: None,
            animation_scale: 1.0,
            class: ModelClass::Other,
            subclass: 0,
            fog: true,
            nodes: nodes.collect(),
            animation_root: 0,
            animations: animations.collect(),
            rest: Tracks::default(),
        })
    }
}

/// A straight way through the time of a clip.
fn moves(tracks: &mut Tracks, length: f32, keys: [Vec3; 2]) -> TrackSpan {
    let keys = Keys::Vectors(&keys);
    tracks.add(&[Track { property: Property::POSITION, additive: true, times: &[0.0, length], keys }])
}

/// A closed cube around the origin.
fn cube(half: f32) -> Mesh {
    let corner = |number: u16| {
        let side = |bit: u16| if number >> bit & 1 == 1 { half } else { -half };
        Vec3::new(side(0), side(1), side(2))
    };
    let positions: Vec<Vec3> = (0..8).map(corner).collect();
    // Two triangles on each side.
    let triangles: Vec<[u16; 3]> = [
        [0, 2, 3],
        [0, 3, 1],
        [4, 5, 7],
        [4, 7, 6],
        [0, 1, 5],
        [0, 5, 4],
        [2, 6, 7],
        [2, 7, 3],
        [0, 4, 6],
        [0, 6, 2],
        [1, 3, 7],
        [1, 7, 5],
    ]
    .to_vec();
    let faces = triangles.iter().map(|corners| {
        let [a, b, c] = corners.map(|corner| positions[usize::from(corner)]);
        let normal = (b - a).cross(c - a).normalize();
        Face { normal, distance: -normal.dot(a), surface: 0, neighbours: [None; 3] }
    });
    let faces = faces.collect();
    Mesh {
        kind: MeshKind::Rigid,
        normals: vec![Vec3::Z; positions.len()],
        texture_coordinates: Vec::<Vec2>::new(),
        lightmap_coordinates: Vec::new(),
        tangents: Vec::new(),
        triangles,
        faces,
        min: Vec3::splat(-half),
        max: Vec3::splat(half),
        texture: None,
        lightmap: None,
        diffuse: Vec3::ONE,
        ambient: Vec3::ONE,
        transparency_hint: 0,
        scroll: None,
        render: true,
        shadow: false,
        beaming: false,
        rotate_texture: false,
        background: false,
        dirt: None,
        hidden_in_holograms: false,
        positions,
    }
}
