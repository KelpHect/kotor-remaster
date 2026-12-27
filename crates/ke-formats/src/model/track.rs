use std::fmt;

use ke_math::{Quat, Vec3};
use ke_reflect::Reflect;

/// What a track changes, by the number the files use.
///
/// The number is a place in the original's memory of a node, so its meaning depends on the kind of node: 88 is the
/// radius of a light and the birth rate of an emitter.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
pub struct Property(pub u16);

macro_rules! properties {
    ($($(#[$doc:meta])* $name:ident = $number:literal;)+) => {
        impl Property {
            $($(#[$doc])* pub const $name: Self = Self($number);)+
        }
    };
}

// The names are those of the original's text format (K1 0x00465560, 0x00469700, 0x00469150, 0x004658b0).
properties! {
    /// The place in the parent's space, a vector.
    POSITION = 8;
    /// The turn in the parent's space, a rotation.
    ORIENTATION = 20;
    /// The size of the node and everything below it.
    SCALE = 36;

    /// Mesh: the light it gives off, a colour.
    SELF_ILLUMINATION = 100;
    /// Mesh: 1 is solid, 0 invisible.
    ALPHA = 132;

    /// Light: the colour.
    LIGHT_COLOR = 76;
    /// Light: how far it reaches.
    LIGHT_RADIUS = 88;
    /// Light: how far its shadows reach.
    LIGHT_SHADOW_RADIUS = 96;
    /// Light: how much higher than its node it shines from.
    LIGHT_VERTICAL_DISPLACEMENT = 100;
    /// Light: the strength.
    LIGHT_MULTIPLIER = 140;

    /// Emitter: opacity of a dying particle.
    EMITTER_ALPHA_END = 80;
    /// Emitter: opacity of a new particle.
    EMITTER_ALPHA_START = 84;
    /// Emitter: particles per second.
    EMITTER_BIRTH_RATE = 88;
    /// Emitter: how much speed a bounce keeps.
    EMITTER_BOUNCE = 92;
    /// Emitter: when particles that fly to a target join.
    EMITTER_COMBINE_TIME = 96;
    /// Emitter: how much the air brakes.
    EMITTER_DRAG = 100;
    /// Emitter: pictures per second.
    EMITTER_FPS = 104;
    /// Emitter: the last picture of the texture.
    EMITTER_FRAME_END = 108;
    /// Emitter: the first picture of the texture.
    EMITTER_FRAME_START = 112;
    /// Emitter: the pull towards a target.
    EMITTER_GRAVITY = 116;
    /// Emitter: how long a particle lives.
    EMITTER_LIFE_EXPECTANCY = 120;
    /// Emitter: how quickly particles fall.
    EMITTER_MASS = 124;
    /// Emitter: second control point of the way to a target.
    EMITTER_BEZIER_2 = 128;
    /// Emitter: third control point of the way to a target.
    EMITTER_BEZIER_3 = 132;
    /// Emitter: how fast particles spin.
    EMITTER_ROTATION = 136;
    /// Emitter: the random part of the speed.
    EMITTER_RANDOM_VELOCITY = 140;
    /// Emitter: size of a new particle.
    EMITTER_SIZE_START = 144;
    /// Emitter: size of a dying particle.
    EMITTER_SIZE_END = 148;
    /// Emitter: height of a new particle, when it isn't square.
    EMITTER_SIZE_START_Y = 152;
    /// Emitter: height of a dying particle, when it isn't square.
    EMITTER_SIZE_END_Y = 156;
    /// Emitter: the angle that particles leave in.
    EMITTER_SPREAD = 160;
    /// Emitter: how near a target particles vanish.
    EMITTER_THRESHOLD = 164;
    /// Emitter: the speed of a new particle.
    EMITTER_VELOCITY = 168;
    /// Emitter: width of the area particles come from.
    EMITTER_X_SIZE = 172;
    /// Emitter: depth of the area particles come from.
    EMITTER_Y_SIZE = 176;
    /// Emitter: length of the motion blur.
    EMITTER_BLUR_LENGTH = 180;
    /// Lightning: seconds between two shapes.
    EMITTER_LIGHTNING_DELAY = 184;
    /// Lightning: how far it strays.
    EMITTER_LIGHTNING_RADIUS = 188;
    /// Lightning: the width.
    EMITTER_LIGHTNING_SCALE = 192;
    /// Lightning: how often it is divided.
    EMITTER_LIGHTNING_SUBDIVISION = 196;
    /// Lightning: how jagged it is.
    EMITTER_LIGHTNING_ZIGZAG = 200;
    /// Emitter: opacity in mid-life.
    EMITTER_ALPHA_MID = 216;
    /// Emitter: share of the life at which the first phase ends.
    EMITTER_PERCENT_START = 220;
    /// Emitter: share of the life at which the middle lies.
    EMITTER_PERCENT_MID = 224;
    /// Emitter: share of the life at which the last phase begins.
    EMITTER_PERCENT_END = 228;
    /// Emitter: size in mid-life.
    EMITTER_SIZE_MID = 232;
    /// Emitter: height in mid-life, when it isn't square.
    EMITTER_SIZE_MID_Y = 236;
    /// Emitter: the random part of the birth rate.
    EMITTER_RANDOM_BIRTH_RATE = 240;
    /// Emitter: the size of the target.
    EMITTER_TARGET_SIZE = 252;
    /// Emitter: how many control points a linked chain has.
    EMITTER_CONTROL_POINT_COUNT = 256;
    /// Emitter: how far control points stray.
    EMITTER_CONTROL_POINT_RADIUS = 260;
    /// Emitter: seconds between moves of the control points.
    EMITTER_CONTROL_POINT_DELAY = 264;
    /// Emitter: how far tangents at control points spread.
    EMITTER_TANGENT_SPREAD = 268;
    /// Emitter: how long tangents at control points are.
    EMITTER_TANGENT_LENGTH = 272;
    /// Emitter: colour in mid-life.
    EMITTER_COLOR_MID = 284;
    /// Emitter: colour of a dying particle.
    EMITTER_COLOR_END = 380;
    /// Emitter: colour of a new particle.
    EMITTER_COLOR_START = 392;
    /// Emitter: a burst of an explosion starts.
    EMITTER_DETONATE = 502;
}

impl fmt::Debug for Property {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "property {}", self.0)
    }
}

/// How one property of a node changes over time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Track<'a> {
    /// What changes.
    pub property: Property,
    /// Whether the keys are added to the value in the node's header instead of replacing it. In the shipped files that
    /// is so for the positions of all clips and for nothing else.
    pub additive: bool,
    /// The moments of the keys in seconds, in ascending order in every shipped file.
    pub times: &'a [f32],
    /// The values, as many as there are times and at least one.
    pub keys: Keys<'a>,
}

/// The values of a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Keys<'a> {
    /// Single numbers.
    Scalars(&'a [f32]),
    /// Vectors and colours.
    Vectors(&'a [Vec3]),
    /// Vectors joined by Bézier curves: the value, then the ways from it to the control points before and after it.
    Curves(&'a [[Vec3; 3]]),
    /// Rotations.
    Rotations(&'a [Quat]),
    /// Rotations in 32 bits. [`unpack_rotation`](Keys::unpack_rotation) opens them.
    PackedRotations(&'a [u32]),
}

impl Keys<'_> {
    /// Opens a rotation packed into 11, 11 and 10 bits for x, y and z.
    ///
    /// Where rounding made the vector part longer than 1, it is brought back to 1 and `w` is 0 (K1 0x00483050). Like the
    /// original it computes in 64 bits from factors of 32, so a 0 comes out as a very small negative number. That matters
    /// when a node is turned by half a circle: it decides the direction.
    pub fn unpack_rotation(packed: u32) -> Quat {
        const FINE: f32 = 1.0 / 1023.0;
        const COARSE: f32 = 1.0 / 511.0;
        let open = |number: u32, step: f32| f64::from((f64::from(number) * f64::from(step) - 1.0) as f32);
        let [x, y, z] = [open(packed & 0x7ff, FINE), open(packed >> 11 & 0x7ff, FINE), open(packed >> 22, COARSE)];
        let length_squared = z * z + y * y + x * x;
        let (scale, w) = if length_squared > 1.0 {
            (1.0 / length_squared.sqrt(), 0.0)
        } else {
            (1.0, (1.0 - length_squared).sqrt())
        };
        Quat::from_xyzw((x * scale) as f32, (y * scale) as f32, (z * scale) as f32, w as f32)
    }
}

/// Which tracks of a [`Tracks`] belong to a node.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct TrackSpan {
    pub(super) first: u32,
    pub(super) count: u32,
}

/// The key frames of many nodes.
///
/// They lie together in a few arrays: a room can have 58,000 tracks, and an allocation for each would take longer than
/// reading them.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Tracks {
    entries: Vec<Entry>,
    times: Vec<f32>,
    scalars: Vec<f32>,
    vectors: Vec<Vec3>,
    curves: Vec<[Vec3; 3]>,
    rotations: Vec<Quat>,
    packed: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "Track")]
struct Entry {
    property: Property,
    additive: bool,
    shape: Shape,
    count: u16,
    first_time: u32,
    first_key: u32,
}

/// Which array holds the values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "TrackShape")]
enum Shape {
    Scalars,
    Vectors,
    Curves,
    Rotations,
    PackedRotations,
}

impl Tracks {
    /// The tracks of one node.
    ///
    /// # Panics
    ///
    /// Panics when the span belongs to another model or clip and reaches past the end.
    pub fn span(&self, span: TrackSpan) -> impl Iterator<Item = Track<'_>> {
        self.entries[span.first as usize..][..span.count as usize].iter().map(|entry| self.view(entry))
    }

    /// The track of one property of a node.
    ///
    /// # Panics
    ///
    /// As [`span`](Self::span).
    pub fn find(&self, span: TrackSpan, property: Property) -> Option<Track<'_>> {
        let entries = &self.entries[span.first as usize..][..span.count as usize];
        entries.iter().find(|entry| entry.property == property).map(|entry| self.view(entry))
    }

    /// Every track of every node.
    pub fn iter(&self) -> impl Iterator<Item = Track<'_>> {
        self.entries.iter().map(|entry| self.view(entry))
    }

    fn view(&self, entry: &Entry) -> Track<'_> {
        fn part<'a, T>(all: &'a [T], first: u32, entry: &Entry) -> &'a [T] {
            &all[first as usize..][..usize::from(entry.count)]
        }
        let first = entry.first_key;
        Track {
            property: entry.property,
            additive: entry.additive,
            times: part(&self.times, entry.first_time, entry),
            keys: match entry.shape {
                Shape::Scalars => Keys::Scalars(part(&self.scalars, first, entry)),
                Shape::Vectors => Keys::Vectors(part(&self.vectors, first, entry)),
                Shape::Curves => Keys::Curves(part(&self.curves, first, entry)),
                Shape::Rotations => Keys::Rotations(part(&self.rotations, first, entry)),
                Shape::PackedRotations => Keys::PackedRotations(part(&self.packed, first, entry)),
            },
        }
    }

    /// Adds the tracks of a node, for models made in code.
    ///
    /// # Panics
    ///
    /// Panics when a track has another number of times than of values, or more than 65,535.
    pub fn add(&mut self, tracks: &[Track<'_>]) -> TrackSpan {
        fn store<T: Copy>(all: &mut Vec<T>, keys: &[T], track: &Track<'_>) -> u32 {
            assert_eq!(keys.len(), track.times.len(), "{:?} has a time for every value", track.property);
            all.extend(keys);
            index(all.len() - keys.len())
        }
        let first = self.next();
        for track in tracks {
            let count = u16::try_from(track.times.len()).expect("a track has at most 65,535 keys");
            let (shape, first_key) = match track.keys {
                Keys::Scalars(keys) => (Shape::Scalars, store(&mut self.scalars, keys, track)),
                Keys::Vectors(keys) => (Shape::Vectors, store(&mut self.vectors, keys, track)),
                Keys::Curves(keys) => (Shape::Curves, store(&mut self.curves, keys, track)),
                Keys::Rotations(keys) => (Shape::Rotations, store(&mut self.rotations, keys, track)),
                Keys::PackedRotations(keys) => (Shape::PackedRotations, store(&mut self.packed, keys, track)),
            };
            let first_time = index(self.times.len());
            self.times.extend(track.times);
            let (property, additive) = (track.property, track.additive);
            self.entries.push(Entry { property, additive, shape, count, first_time, first_key });
        }
        TrackSpan { first, count: self.next() - first }
    }

    /// Where the next track goes.
    pub(super) fn next(&self) -> u32 {
        index(self.entries.len())
    }

    /// Makes room for that many more tracks.
    pub(super) fn reserve(&mut self, count: usize) {
        self.entries.reserve(count);
    }

    /// Adds a track. `times` and `values` hold little-endian floats, `values` a multiple of the size of a key.
    pub(super) fn push(&mut self, property: Property, additive: bool, times: &[u8], values: KeyBytes<'_>) {
        let count = u16::try_from(times.len() / 4).expect("the file counts keys in 16 bits");
        let first_time = index(self.times.len());
        self.times.extend(times.as_chunks().0.iter().map(|key| f32::from_le_bytes(*key)));
        let (shape, first_key) = match values {
            KeyBytes::Scalars(bytes) => {
                let first = index(self.scalars.len());
                self.scalars.extend(bytes.as_chunks().0.iter().map(|key| f32::from_le_bytes(*key)));
                (Shape::Scalars, first)
            }
            KeyBytes::Vectors(bytes) => {
                let first = index(self.vectors.len());
                self.vectors.extend(bytes.as_chunks::<12>().0.iter().map(|key| Vec3::from_array(floats(key))));
                (Shape::Vectors, first)
            }
            KeyBytes::Curves(bytes) => {
                let first = index(self.curves.len());
                self.curves.extend(bytes.as_chunks::<36>().0.iter().map(|key| {
                    let [a, b, c, d, e, f, g, h, i] = floats(key);
                    [Vec3::new(a, b, c), Vec3::new(d, e, f), Vec3::new(g, h, i)]
                }));
                (Shape::Curves, first)
            }
            KeyBytes::Rotations(bytes) => {
                let first = index(self.rotations.len());
                self.rotations.extend(bytes.as_chunks::<16>().0.iter().map(|key| {
                    let [x, y, z, w] = floats(key);
                    Quat::from_xyzw(x, y, z, w)
                }));
                (Shape::Rotations, first)
            }
            KeyBytes::PackedRotations(bytes) => {
                let first = index(self.packed.len());
                self.packed.extend(bytes.as_chunks().0.iter().map(|key| u32::from_le_bytes(*key)));
                (Shape::PackedRotations, first)
            }
        };
        self.entries.push(Entry { property, additive, shape, count, first_time, first_key });
    }
}

/// The values of a track as the file stores them.
pub(super) enum KeyBytes<'a> {
    Scalars(&'a [u8]),
    Vectors(&'a [u8]),
    Curves(&'a [u8]),
    Rotations(&'a [u8]),
    PackedRotations(&'a [u8]),
}

fn index(length: usize) -> u32 {
    u32::try_from(length).expect("a file of less than 4 GB holds fewer keys")
}

/// `N` little-endian floats from the start of `bytes`.
pub(super) fn floats<const N: usize>(bytes: &[u8]) -> [f32; N] {
    std::array::from_fn(|i| f32::from_le_bytes([bytes[4 * i], bytes[4 * i + 1], bytes[4 * i + 2], bytes[4 * i + 3]]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_rotations() {
        let near = |packed, [x, y, z, w]: [f32; 4]| {
            let rotation = Keys::unpack_rotation(packed);
            let distance = [rotation.x - x, rotation.y - y, rotation.z - z, rotation.w - w].map(f32::abs);
            assert!(distance.iter().all(|distance| *distance < 1e-3), "{packed:#x} became {rotation:?}");
        };
        // 1023, 1023 and 511 are the zeros.
        near(1023 | 1023 << 11 | 511 << 22, [0.0, 0.0, 0.0, 1.0]);
        near(2046 | 1023 << 11 | 511 << 22, [1.0, 0.0, 0.0, 0.0]);
        near(1023 | 511 << 22, [0.0, -1.0, 0.0, 0.0]);
        near(1023 | 1023 << 11 | 872 << 22, [0.0, 0.0, 0.7065, 0.7077]);
        // Three times the largest number would be longer than 1.
        near(2046 | 2046 << 11 | 1022 << 22, [0.577_35, 0.577_35, 0.577_35, 0.0]);
    }
}
