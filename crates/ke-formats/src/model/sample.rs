use ke_math::{Quat, Vec3};

use super::{Keys, Node, Property, Track};

/// Something a track gives for every moment.
pub trait Value: Copy {
    /// The value at a time in seconds. Before the first key it is that of the first, after the last that of the last.
    /// Nothing when the track holds something else.
    fn sample(track: &Track<'_>, time: f32) -> Option<Self>;

    /// The value that a node itself names for a property.
    fn of_node(node: &Node, property: Property) -> Option<Self>;

    /// The value a `share` of the way to `other`, from 0 to 1.
    fn blend(self, other: Self, share: f32) -> Self;

    /// This value and a step away from it, for tracks that say how far something is from its place at rest.
    fn plus(self, step: Self, scale: f32) -> Self;
}

impl Value for f32 {
    fn sample(track: &Track<'_>, time: f32) -> Option<Self> {
        match track.keys {
            Keys::Scalars(keys) => keyed(track.times, keys, time, |key| *key, |a, b, share| a.blend(*b, share)),
            _ => None,
        }
    }

    fn of_node(_: &Node, property: Property) -> Option<Self> {
        (property == Property::SCALE).then_some(1.0)
    }

    fn blend(self, other: Self, share: f32) -> Self {
        self + (other - self) * share
    }

    fn plus(self, step: Self, scale: f32) -> Self {
        self + step * scale
    }
}

impl Value for Vec3 {
    fn sample(track: &Track<'_>, time: f32) -> Option<Self> {
        match track.keys {
            Keys::Vectors(keys) => keyed(track.times, keys, time, |key| *key, |a, b, share| a.blend(*b, share)),
            Keys::Curves(keys) => keyed(track.times, keys, time, |[value, ..]| *value, curve),
            _ => None,
        }
    }

    fn of_node(node: &Node, property: Property) -> Option<Self> {
        (property == Property::POSITION).then_some(node.position)
    }

    fn blend(self, other: Self, share: f32) -> Self {
        self + (other - self) * share
    }

    fn plus(self, step: Self, scale: f32) -> Self {
        self + step * scale
    }
}

impl Value for Quat {
    fn sample(track: &Track<'_>, time: f32) -> Option<Self> {
        let open = |key: &u32| Keys::unpack_rotation(*key);
        match track.keys {
            Keys::Rotations(keys) => keyed(track.times, keys, time, |key| *key, |a, b, share| a.blend(*b, share)),
            Keys::PackedRotations(keys) => {
                keyed(track.times, keys, time, open, |a, b, share| open(a).blend(open(b), share))
            }
            _ => None,
        }
    }

    fn of_node(node: &Node, property: Property) -> Option<Self> {
        (property == Property::ORIENTATION).then_some(node.orientation)
    }

    /// Turns evenly, the shorter way round (K1 0x004a9e00, K2 0x00515390).
    ///
    /// The original doesn't turn at all when both are so close that their product rounds to 1. That leaves an error of up
    /// to 0.0003 radians, which differs from frame to frame, so it is left out.
    fn blend(self, other: Self, share: f32) -> Self {
        // In 64 bits: with half a turn between both, the sign of what is left decides which way it goes.
        let product = |a: f32, b: f32| f64::from(a) * f64::from(b);
        let cosine =
            product(self.x, other.x) + product(self.y, other.y) + product(self.z, other.z) + product(self.w, other.w);
        let (other, cosine) = if cosine < 0.0 { (-other, -cosine) } else { (other, cosine) };
        let [a, b] = shares(cosine, share.into()).map(|share| share as f32);
        let mix = |from: f32, to: f32| from * a + to * b;
        Self::from_xyzw(mix(self.x, other.x), mix(self.y, other.y), mix(self.z, other.z), mix(self.w, other.w))
    }

    fn plus(self, step: Self, _scale: f32) -> Self {
        self * step
    }
}

/// How much of both ends is in a turn: `sin((1 - share) * angle) / sin(angle)` and `sin(share * angle) / sin(angle)`, from
/// the cosine of the angle, which is at most a right one.
///
/// The arccosine and the sines would take most of the time of a pose. This power series in `cosine - 1` gives the same to
/// the last bit of 32, and keys of a clip are so close to each other that it soon ends.
fn shares(cosine: f64, share: f64) -> [f64; 2] {
    /// 1 / (n * (2 * n + 1)) for n from 1 on.
    const FACTORS: [f64; 28] = {
        let mut factors = [0.0; 28];
        let mut n = 1;
        while n <= 28 {
            factors[n - 1] = 1.0 / (n * (2 * n + 1)) as f64;
            n += 1;
        }
        factors
    };
    let factors = if cosine > 0.8 { &FACTORS[..8] } else { &FACTORS };
    let mut term = [1.0 - share, share];
    let squares = term.map(|share| share * share);
    let (mut sum, mut n) = (term, 1.0);
    for factor in factors {
        for (term, square) in term.iter_mut().zip(squares) {
            *term *= (cosine - 1.0) * (square - n * n) * factor;
        }
        let next = [sum[0] + term[0], sum[1] + term[1]];
        // Every term has at most half the size of the one before, so the others change nothing either.
        if next == sum {
            break;
        }
        (sum, n) = (next, n + 1.0);
    }
    sum
}

/// Finds the keys around a time (K1 0x00482b70) and takes the value of one or of the way between both.
fn keyed<K, V>(
    times: &[f32],
    keys: &[K],
    time: f32,
    value: impl Fn(&K) -> V,
    between: impl Fn(&K, &K, f32) -> V,
) -> Option<V> {
    let next = times.partition_point(|key| *key < time);
    let Some(before) = next.checked_sub(1) else { return keys.first().map(value) };
    let (Some(from), Some(to)) = (keys.get(before), keys.get(next)) else { return keys.last().map(value) };
    Some(between(from, to, (time - times[before]) / (times[next] - times[before])))
}

/// A cubic Bézier curve. Its control points are given from their keys (K1 0x00482d20, 0x004ac110).
fn curve([from, _, leaving]: &[Vec3; 3], [to, arriving, _]: &[Vec3; 3], share: f32) -> Vec3 {
    let rest = 1.0 - share;
    *from * (rest * rest * rest)
        + (*from + *leaving) * (3.0 * share * rest * rest)
        + (*to + *arriving) * (3.0 * share * share * rest)
        + *to * (share * share * share)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_are_those_of_an_even_turn() {
        for degrees in 1..=900 {
            let angle = f64::from(degrees) * 0.1_f64.to_radians();
            for share in [0.0, 0.01, 0.3, 0.5, 0.77, 1.0] {
                let exact = [1.0 - share, share].map(|share: f64| (share * angle).sin() / angle.sin());
                let ours = shares(angle.cos(), share);
                let error = (ours[0] - exact[0]).abs().max((ours[1] - exact[1]).abs());
                assert!(error < 1e-8, "{degrees} tenths of a degree, {share}: {ours:?} instead of {exact:?}");
            }
        }
        assert_eq!(shares(1.0, 0.25), [0.75, 0.25], "no angle");
    }
}
