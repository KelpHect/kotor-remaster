use std::ops::Range;
use std::sync::{Arc, OnceLock};

use ke_formats::model::{Animation, Model, Node, Property, Track};
use ke_math::{Affine3, Quat, Vec3};

use crate::play::Play;
use crate::sample::Value;

/// The nodes of a model and every clip that can move them: its own and those of the models it builds on.
///
/// Models of one kind share a supermodel with most of the clips, so the models are shared and not copied.
#[derive(Clone, Debug)]
pub struct Skeleton {
    pub(crate) bones: Box<[Bone]>,
    /// Clips move these nodes and leave the others alone.
    moved: Range<usize>,
    model: Arc<Model>,
    clips: Vec<Clip>,
    /// Where the clips of a model and its supermodels are, those that are searched first at the end.
    chains: Vec<Chain>,
    /// The clip with the mouth shapes.
    pub(crate) talk: Option<ClipId>,
}

/// A node at rest.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Bone {
    pub(crate) parent: Option<u16>,
    pub(crate) position: Vec3,
    pub(crate) orientation: Quat,
    pub(crate) scale: f32,
}

/// A clip of a [`Skeleton`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ClipId(u16);

#[derive(Clone, Debug)]
struct Clip {
    owner: Arc<Model>,
    index: usize,
    /// How much larger the skeleton is than the model the clip was made for.
    scale: f32,
    /// The clip's node for every node of the skeleton, or [`NONE`]. Most clips of a creature never play.
    bound: OnceLock<Box<[u16]>>,
}

#[derive(Clone, Debug)]
struct Chain {
    clips: Range<usize>,
    /// The clips of the last model.
    last: Range<usize>,
}

const NONE: u16 = u16::MAX;

impl Skeleton {
    /// The skeleton of a model. `supermodels` are the models it builds on, its [`supermodel`](Model::supermodel) first,
    /// then that one's, and so on.
    pub fn new(model: Arc<Model>, supermodels: &[Arc<Model>]) -> Self {
        // The original sets every node by its tracks. The headers say the same, but leave out what rounding left of a turn,
        // and that decides which way round a node goes that a clip turns by half a circle.
        let bones = model.nodes.iter().map(|node| Bone {
            parent: node.parent.and_then(|parent| u16::try_from(parent).ok()),
            position: at_rest(&model, node, Property::POSITION).unwrap_or(node.position),
            orientation: at_rest(&model, node, Property::ORIENTATION).unwrap_or(node.orientation),
            scale: at_rest(&model, node, Property::SCALE).unwrap_or(1.0),
        });
        let root = model.animation_root;
        let below = |node: &usize| model.nodes[*node].parent.is_some_and(|parent| parent >= root);
        let end = (root + 1..model.nodes.len()).find(|node| !below(node)).unwrap_or(model.nodes.len());
        let mut skeleton = Self {
            bones: bones.collect(),
            moved: root..end,
            model: Arc::clone(&model),
            clips: Vec::new(),
            chains: Vec::new(),
            talk: None,
        };
        skeleton.add_chain(&model, supermodels);
        skeleton.talk = skeleton.find_clip("talk");
        skeleton
    }

    /// The same skeleton with the clips of another model, which are searched before its own. Cutscenes bring the clips of
    /// their actors this way (K1 0x00440890). The other clips keep their ids.
    pub fn with_clips_of(&self, model: &Arc<Model>, supermodels: &[Arc<Model>]) -> Self {
        let mut skeleton = self.clone();
        skeleton.add_chain(model, supermodels);
        skeleton
    }

    fn add_chain(&mut self, model: &Arc<Model>, supermodels: &[Arc<Model>]) {
        let first = self.clips.len();
        let mut chain = Chain { clips: first..first, last: first..first };
        let mut scale = 1.0;
        for owner in std::iter::once(model).chain(supermodels) {
            chain.last = self.clips.len()..self.clips.len() + owner.animations.len();
            self.clips.extend((0..owner.animations.len()).map(|index| Clip {
                owner: Arc::clone(owner),
                index,
                scale,
                bound: OnceLock::new(),
            }));
            scale *= owner.animation_scale;
        }
        chain.clips.end = self.clips.len();
        self.chains.push(chain);
    }

    /// The model whose nodes these are.
    pub fn model(&self) -> &Model {
        &self.model
    }

    /// The place of the first node with this name in [`Model::nodes`], without regard to case. Heads hang on `headhook`,
    /// weapons on `rhand` and `lhand`.
    pub fn find_node(&self, name: &str) -> Option<usize> {
        self.model.find_node(name)
    }

    /// The clip with this name, without regard to case: from the model itself, or else from the nearest one it builds on.
    /// If none has it, the clip `default` of the last model plays, if there is one (K1 0x004822a0, K2 0x004dcf50).
    pub fn find_clip(&self, name: &str) -> Option<ClipId> {
        let find = |range: &Range<usize>, name: &str| {
            let has_name = |index: &usize| self.animation(*index).name.eq_ignore_ascii_case(name);
            range.clone().find(has_name).and_then(|index| u16::try_from(index).ok()).map(ClipId)
        };
        let chains = self.chains.iter().rev();
        chains.flat_map(|chain| find(&chain.clips, name).or_else(|| find(&chain.last, "default"))).next()
    }

    /// All clips: the model's own, then those of the models it builds on. Of several with one name [`find_clip`](Self::find_clip)
    /// takes the first.
    pub fn clips(&self) -> impl Iterator<Item = ClipId> {
        (0..=u16::MAX).take(self.clips.len()).map(ClipId)
    }

    /// The clip itself: its length, its events and its key frames.
    ///
    /// # Panics
    ///
    /// Panics when the id is that of another skeleton with more clips. This is so for every function that takes one.
    pub fn clip(&self, clip: ClipId) -> &Animation {
        self.animation(usize::from(clip.0))
    }

    fn animation(&self, index: usize) -> &Animation {
        let clip = &self.clips[index];
        &clip.owner.animations[clip.index]
    }

    /// Plays a clip once, as it was made, in place of what plays now. Change the fields for anything else.
    pub fn play(&self, clip: ClipId, since: u64) -> Play {
        Play::new(clip, self.clip(clip), since)
    }

    /// The place of a node in the space of the model at a time in a clip, with nothing else playing.
    ///
    /// For rules that need to know where a hand or a hook is. The same input gives the same bits on every machine.
    pub fn place(&self, node: usize, clip: ClipId, time: f32) -> Affine3 {
        let clip = self.bound(clip);
        let local = |node: usize| {
            let bone = &self.bones[node];
            Affine3::from_scale_rotation_translation(
                Vec3::splat(clip.sample(node, Property::SCALE, time, bone.scale)),
                clip.sample(node, Property::ORIENTATION, time, bone.orientation),
                clip.sample(node, Property::POSITION, time, bone.position),
            )
        };
        let mut place = local(node);
        let mut above = self.bones[node].parent;
        while let Some(parent) = above.map(usize::from) {
            place = local(parent) * place;
            above = self.bones[parent].parent;
        }
        place
    }

    /// Joins a clip to the skeleton, when it hasn't been yet.
    pub(crate) fn bound(&self, clip: ClipId) -> BoundClip<'_> {
        let clip = &self.clips[usize::from(clip.0)];
        let animation = &clip.owner.animations[clip.index];
        let nodes = clip.bound.get_or_init(|| self.bind(animation));
        BoundClip { animation, nodes, scale: clip.scale }
    }

    /// Finds the clip's node for every node: root to root, then every child to the child with the same number. Siblings
    /// with one number go by their order (K1 0x00483d80, K2 0x004dfed0).
    fn bind(&self, clip: &Animation) -> Box<[u16]> {
        let mut children = vec![Vec::new(); clip.nodes.len()];
        for (index, node) in clip.nodes.iter().enumerate() {
            if let Some(parent) = node.parent {
                children[parent].push(index);
            }
        }
        let nodes = &self.model.nodes;
        let mut partners: Vec<Option<usize>> = Vec::with_capacity(nodes.len());
        let mut siblings = vec![0; nodes.len()];
        for node in nodes {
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
        let number = |(node, partner): (usize, Option<usize>)| {
            partner
                .filter(|_| self.moved.contains(&node))
                .and_then(|partner| u16::try_from(partner).ok())
                .unwrap_or(NONE)
        };
        partners.into_iter().enumerate().map(number).collect()
    }

    /// Whether `clip` moves everything that `other` moves.
    pub(crate) fn covers(&self, clip: ClipId, other: ClipId) -> bool {
        let (clip, other) = (self.bound(clip), self.bound(other));
        (0..self.bones.len()).all(|node| other.tracks(node).all(|track| clip.track(node, track.property).is_some()))
    }
}

/// The value the model itself gives a node: that of its track at the start.
pub(crate) fn at_rest<V: Value>(model: &Model, node: &Node, property: Property) -> Option<V> {
    let track = model.rest_tracks(node).find(|track| track.property == property)?;
    V::sample(&track, 0.0)
}

/// A clip, joined to the nodes of a skeleton.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BoundClip<'a> {
    pub(crate) animation: &'a Animation,
    pub(crate) nodes: &'a [u16],
    /// What the steps in its positions are multiplied by.
    pub(crate) scale: f32,
}

impl<'a> BoundClip<'a> {
    pub(crate) fn tracks(&self, node: usize) -> impl Iterator<Item = Track<'a>> {
        let (animation, partner) = (self.animation, self.nodes[node]);
        let partner = (partner != NONE).then(|| &animation.nodes[usize::from(partner)]);
        partner.into_iter().flat_map(|partner| animation.node_tracks(partner))
    }

    pub(crate) fn track(&self, node: usize, property: Property) -> Option<Track<'a>> {
        self.tracks(node).find(|track| track.property == property)
    }

    /// The value of a track of this clip. Positions are steps away from the one at rest, made for the clip's own model.
    pub(crate) fn value<V: Value>(&self, track: &Track<'_>, time: f32, rest: V) -> Option<V> {
        let value = V::sample(track, time)?;
        Some(if track.additive { rest.plus(value, self.scale) } else { value })
    }

    fn sample<V: Value>(&self, node: usize, property: Property, time: f32, rest: V) -> V {
        self.track(node, property).and_then(|track| self.value(&track, time, rest)).unwrap_or(rest)
    }
}
