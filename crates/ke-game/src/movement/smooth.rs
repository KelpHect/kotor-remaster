//! Making a way shorter and rounder (K1 0x004c15f0, 0x004c13e0, 0x004bfe20).

use ke_math::Vec2;

/// Shortens a way and cuts its corners. The two questions say whether one can go straight from one point to another; the
/// one for shortening may ask for more room than the one for corners. `coarse` is the length from which on the first look
/// cuts a leg into pieces.
pub(super) fn smooth(
    way: &[Vec2],
    coarse: f32,
    can_shorten: impl Fn(Vec2, Vec2) -> bool,
    can_cut: impl Fn(Vec2, Vec2) -> bool,
) -> Vec<Vec2> {
    const FINE: f32 = 1.1;
    let way = follow(way, Some(coarse), None::<&fn(Vec2, Vec2) -> bool>);
    let way = follow(&way, Some(FINE), Some(&can_shorten));
    let way = follow(&way, None, Some(&can_shorten));
    cut_corners(&way, can_cut)
}

/// Goes along a way and writes a new one (K1 0x004c0180). It leaves out points where it can, and cuts legs of at least
/// `limit` metres into pieces of a metre, so that it can leave the old way between its points.
fn follow(way: &[Vec2], limit: Option<f32>, is_clear: Option<&impl Fn(Vec2, Vec2) -> bool>) -> Vec<Vec2> {
    let Some(first) = way.first() else { return Vec::new() };
    let mut new = vec![*first];
    let mut here = *first;
    // How far it is on the old way, and what is left of a leg that was cut, the nearest piece at the end.
    let mut at = 0;
    let mut pieces: Vec<Vec2> = Vec::new();
    while at + 1 < way.len() || !pieces.is_empty() {
        let skipped = is_clear.map_or(0, |is_clear| farthest(&way[at + 1..], |point| is_clear(here, point)));
        let mut next = if skipped > 0 || pieces.is_empty() {
            at += skipped.max(1);
            pieces.clear();
            way[at]
        } else {
            pieces.pop().unwrap_or(here)
        };
        if limit.is_some_and(|limit| here.distance(next) >= limit) {
            pieces = pieces_between(here, next);
            next = pieces.pop().unwrap_or(next);
        }
        new.push(next);
        here = next;
    }
    new
}

/// How many points of a way one can go ahead at once. It looks at the last one first, then half as far, and at each of the
/// first four.
fn farthest(ahead: &[Vec2], is_clear: impl Fn(Vec2) -> bool) -> usize {
    let mut count = ahead.len();
    while count > 0 && !is_clear(ahead[count - 1]) {
        count = if count > 4 { count / 2 } else { count - 1 };
    }
    count
}

/// Points between two others, a metre apart, counted from the far end. The nearest one comes last.
fn pieces_between(from: Vec2, to: Vec2) -> Vec<Vec2> {
    let length = from.distance(to);
    (0..length.ceil() as u32).map(|number| from + (to - from) * ((length - number as f32) / length)).collect()
}

/// Replaces sharp corners by a short way across, and the two new corners once more.
fn cut_corners(way: &[Vec2], is_clear: impl Fn(Vec2, Vec2) -> bool) -> Vec<Vec2> {
    let [first, .., last] = way else { return way.to_vec() };
    let cut = |before, corner, after| cut_corner(before, corner, after, &is_clear);
    let mut new = vec![*first];
    let mut before = *first;
    for pair in way[1..].windows(2) {
        let (corner, after) = (pair[0], pair[1]);
        if let Some((near, far)) = cut(before, corner, after) {
            if let Some((a, b)) = cut(before, near, far) {
                new.extend([a, b]);
                before = b;
            } else {
                new.push(near);
                before = near;
            }
            match cut(before, far, after) {
                Some((c, d)) => new.extend([c, d]),
                None => new.push(far),
            }
        } else {
            new.push(corner);
        }
        before = new[new.len() - 1];
    }
    new.push(*last);
    new
}

/// Where to leave a corner out: a point before it and one as far behind it, so wide apart as there is room
/// (K1 0x004be3a0).
fn cut_corner(before: Vec2, corner: Vec2, after: Vec2, is_clear: impl Fn(Vec2, Vec2) -> bool) -> Option<(Vec2, Vec2)> {
    let (arriving, leaving) = (corner - before, after - corner);
    let (from, to) = (arriving.length(), leaving.length());
    if from < 0.0001 || to < 0.0001 || arriving.dot(leaving) / (from * to) >= 0.9 {
        return None;
    }
    let shorter = from.min(to);
    let (mut share, mut step, mut best) = (0.5, 0.25, None);
    loop {
        let distance = share * shorter;
        let cut = (corner - arriving * (distance / from), corner + leaving * (distance / to));
        if is_clear(cut.0, cut.1) {
            best = Some(cut);
            share += step;
        } else {
            share -= step;
        }
        step *= 0.5;
        if step * shorter <= 0.1 {
            return best;
        }
    }
}
