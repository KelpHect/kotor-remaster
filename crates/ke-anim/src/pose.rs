use ke_formats::Lip;
use ke_formats::model::{Property, Skin, Track, Value};
use ke_math::{Affine3, Mat3, Vec3};

use crate::look::Look;
use crate::play::{Course, MOST_PLAYS, Play, Speech};
use crate::skeleton::{BoundClip, Skeleton};

/// A moment to draw.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moment {
    /// A step of the game.
    pub step: u64,
    /// How far it is on the way to the next step, from 0 to 1.
    pub fraction: f32,
}

/// A skeleton at a moment.
///
/// Making one is cheap and takes no memory from the heap. The work is done by the functions that ask for values.
#[derive(Clone, Debug)]
pub struct Pose<'a> {
    pub(crate) skeleton: &'a Skeleton,
    moment: Moment,
    /// What moves it, in the order in which it is applied.
    running: [Option<Running<'a>>; MOST],
    /// A head that follows something, on top of all that.
    pub(crate) look: Option<Look>,
}

/// The most that moves a model: plays and a spoken line.
const MOST: usize = MOST_PLAYS + 1;

/// The share of an older pose that is lost in the rounding of 32-bit floats.
const FORGOTTEN: f32 = 1e-9;

/// A play, or a line that is spoken.
#[derive(Clone, Copy, Debug)]
struct Running<'a> {
    clip: BoundClip<'a>,
    course: Course,
    lip: Option<&'a Lip>,
    /// Its part in the moment to draw.
    part: Part,
    /// The time in the clip at that moment.
    time: f32,
}

/// What a play has to say in a moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// Nothing of what was before it is left.
    All,
    /// It is mixed with others.
    Some,
    /// It does nothing in the steps before and after the moment.
    None,
}

impl<'a> Pose<'a> {
    /// The pose of a model. `plays` are in the order of a [`Playlist`](crate::Playlist): the base, then the overlays, each
    /// from old to new.
    pub fn new(skeleton: &'a Skeleton, plays: &[Play], speech: Option<Speech<'a>>, moment: Moment) -> Self {
        let mut running = [None; MOST];
        let speech = speech.zip(skeleton.talk).map(|(speech, talk)| {
            // The one clip whose steps the original doesn't stretch to the size of the model (K1 0x004818c0).
            let clip = BoundClip { scale: 1.0, ..skeleton.bound(talk) };
            Running::new(clip, Course::of_speech(&speech, clip.animation), Some(speech.lip), moment)
        });
        let plays = &plays[plays.len().saturating_sub(MOST_PLAYS)..];
        let clips = plays.iter().map(|play| {
            let clip = skeleton.bound(play.clip);
            Running::new(clip, Course::new(play, clip.animation), None, moment)
        });
        running.iter_mut().zip(clips.chain(speech)).for_each(|(slot, one)| *slot = Some(one));
        Self { skeleton, moment, running, look: None }
    }

    /// Fills in the place of every node in the space of the model.
    ///
    /// # Panics
    ///
    /// Panics when there isn't one place for every node of the model.
    pub fn places(&self, places: &mut [Affine3]) {
        assert_eq!(places.len(), self.skeleton.bones.len(), "one place for every node");
        for (node, bone) in self.skeleton.bones.iter().enumerate() {
            let local = self.local(node);
            places[node] = bone.parent.map_or(local, |parent| places[usize::from(parent)] * local);
        }
    }

    /// The place of one node in the space of the model, to the last bit the one that [`places`](Self::places) gives. That
    /// is quicker for whoever needs only a few.
    pub fn place(&self, node: usize) -> Affine3 {
        let local = self.local(node);
        let parent = self.skeleton.bones[node].parent;
        parent.map_or(local, |parent| self.place(usize::from(parent)) * local)
    }

    /// The place of a node in the space of its parent.
    fn local(&self, node: usize) -> Affine3 {
        let bone = &self.skeleton.bones[node];
        Affine3::from_scale_rotation_translation(
            Vec3::splat(self.value(node, Property::SCALE, bone.scale)),
            self.turn(node),
            self.value(node, Property::POSITION, bone.position),
        )
    }

    /// Whether anything that plays has a say in a node. Of all others the values are those at rest.
    pub fn moves(&self, node: usize) -> bool {
        self.running.iter().flatten().any(|running| running.clip.tracks(node).next().is_some())
    }

    /// A number that belongs to a node, such as the alpha of a mesh or the birth rate of an emitter. `default` is for
    /// models that don't say it.
    pub fn scalar(&self, node: usize, property: Property, default: f32) -> f32 {
        self.other(node, property, default)
    }

    /// A vector that belongs to a node, such as the colour of a light. `default` is for models that don't say it.
    pub fn vector(&self, node: usize, property: Property, default: Vec3) -> Vec3 {
        self.other(node, property, default)
    }

    fn other<V: Value>(&self, node: usize, property: Property, default: V) -> V {
        let model = self.skeleton.model();
        self.value(node, property, model.at_rest(&model.nodes[node], property).unwrap_or(default))
    }

    pub(crate) fn value<V: Value>(&self, node: usize, property: Property, rest: V) -> V {
        let Moment { step, fraction } = self.moment;
        // Most of the time one play has its full weight, or nothing moves the node at all.
        let mut moved = false;
        for running in self.running.iter().rev().flatten() {
            let Some(track) = running.clip.track(node, property) else { continue };
            if running.part == Part::All {
                return running.at(&track, running.time, rest);
            }
            moved = true;
            if running.part == Part::Some {
                break;
            }
        }
        if !moved {
            return rest;
        }
        let mut channel = Channel { movers: [None; MOST], count: 0, rest };
        for running in self.running.iter().flatten() {
            if let Some(track) = running.clip.track(node, property) {
                channel.movers[channel.count] = Some((running, track));
                channel.count += 1;
            }
        }
        let now = channel.after(step, channel.count, 1.0);
        if fraction > 0.0 { now.blend(channel.step(now, step + 1), fraction) } else { now }
    }
}

impl<'a> Running<'a> {
    fn new(clip: BoundClip<'a>, course: Course, lip: Option<&'a Lip>, Moment { step, fraction }: Moment) -> Self {
        let part = if if fraction > 0.0 { course.holds(step) } else { course.weight(step) >= 1.0 } {
            Part::All
        } else if course.weight(step) > 0.0 || course.weight(step + 1) > 0.0 {
            Part::Some
        } else {
            Part::None
        };
        let time = course.time(step.saturating_sub(course.since) as f64 + f64::from(fraction));
        Self { clip, course, lip, part, time }
    }

    /// Its value right after a step.
    fn sample<V: Value>(&self, track: &Track<'_>, step: u64, rest: V) -> V {
        self.at(track, self.course.time(step.saturating_sub(self.course.since) as f64), rest)
    }

    /// Its value at a time in the clip.
    fn at<V: Value>(&self, track: &Track<'_>, time: f32, rest: V) -> V {
        let value = |time| self.clip.value(track, time, rest).unwrap_or(rest);
        let Some(lip) = self.lip else { return value(time) };
        // Every shape of the mouth is a moment of the clip (K1 0x00616310).
        let shape = |key: usize| value((f32::from(lip.keys[key].shape) + 1.0) / 16.0 * self.clip.animation.length);
        let next = lip.keys.partition_point(|key| key.time < time);
        match next.checked_sub(1) {
            _ if lip.keys.is_empty() => rest,
            None => shape(0),
            Some(last) if next == lip.keys.len() => shape(last),
            Some(before) => {
                let [from, to] = [before, next].map(|key| lip.keys[key].time);
                shape(before).blend(shape(next), (time - from) / (to - from))
            }
        }
    }
}

/// One property of one node, with all that moves it.
struct Channel<'p, 'a, V> {
    movers: [Option<(&'p Running<'a>, Track<'a>)>; MOST],
    count: usize,
    rest: V,
}

impl<V: Value> Channel<'_, '_, V> {
    /// The value after the first `count` movers have done their part in a step. The result has only the `share` in what is
    /// asked for.
    fn after(&self, step: u64, count: usize, share: f32) -> V {
        let movers = self.movers[..count].iter().enumerate().rev();
        let mut active = movers.filter_map(|(index, mover)| {
            let (running, track) = mover.as_ref()?;
            let weight = running.course.weight(step);
            (weight > 0.0).then_some((index, running, track, weight))
        });
        if let Some((index, running, track, weight)) = active.next() {
            let value = running.sample(track, step, self.rest);
            let left = share * (1.0 - weight);
            // Between two that pull it, a turn stays on the side on which it began, however small that share is by now.
            // Only one alone makes everything before it go away.
            let alone = count == self.count && active.next().is_none();
            let is_all = left <= 0.0 || (alone && left < FORGOTTEN);
            return if is_all { value } else { self.after(step, index, left).blend(value, weight) };
        }
        let earlier = self.movers.iter().flatten().filter_map(|(running, _)| running.course.last_before(step));
        earlier.max().map_or(self.rest, |step| self.after(step, self.count, share))
    }

    /// The value after a step, from that before it.
    fn step(&self, before: V, step: u64) -> V {
        self.movers.iter().flatten().fold(before, |value, (running, track)| {
            let weight = running.course.weight(step);
            if weight > 0.0 { value.blend(running.sample(track, step, self.rest), weight) } else { value }
        })
    }
}

/// The place of a model that hangs on a node of another: a head, a weapon, a mask. It takes over the position and the
/// turn of the node, but not its scale.
pub fn attach(node: &Affine3) -> Affine3 {
    let columns = node.matrix3.to_cols().map(|column| column.normalize_or_zero());
    Affine3 { matrix3: Mat3::from_cols(columns[0], columns[1], columns[2]), translation: node.translation }
}

/// Fills in the matrices that take the vertices of a skin from where they were made to where they are in the space of the
/// model, one for every bone. `places` are those of the model's nodes.
///
/// # Panics
///
/// Panics when there isn't one matrix for every bone.
pub fn skin(skin: &Skin, places: &[Affine3], matrices: &mut [Affine3]) {
    assert_eq!(matrices.len(), skin.bones.len(), "one matrix for every bone");
    for (matrix, bone) in matrices.iter_mut().zip(&skin.bones) {
        *matrix = places[bone.node] * Affine3::from_rotation_translation(bone.rotation, bone.translation);
    }
}
