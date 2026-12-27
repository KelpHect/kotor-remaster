use ke_assets::BladeTrail;
use ke_formats::ResRef;
use ke_math::{Affine3, Vec3};

use super::place::{turn_between, unit};
use super::{Corner, Mixing, Placement, Quad, QuadList, QuadStyle};

/// The blade of a lightsaber at the moment of a picture, with the trail that it leaves (K1 0x00481ae0, 0x00471860).
///
/// The original remembers where the blade was for 12 thousandths of a second, but counts no more than 10 for a picture. At 60
/// pictures a second that is one place: the one in the picture before. It fans out one plane of the blade back to there and
/// the other one ahead by the same way, and doesn't draw the blade itself. One that stands still has its two crossed planes.
#[derive(Clone, Copy, Debug)]
pub struct Blade<'a> {
    /// Its vertices.
    pub shape: &'a BladeTrail,
    /// The texture.
    pub texture: ResRef,
    /// Whether the fog of the area covers it.
    pub has_fog: bool,
    /// Where its node is. The size of a blade that is switched off is 0.
    pub now: Affine3,
    /// Where it was a step earlier. Nothing for one that wasn't there.
    pub before: Option<Affine3>,
}

/// How many vertices there are from the hilt to the tip.
const ROW: usize = 4;

/// The first vertex of each plane. Its first row is in the middle of the blade, and the next one on its edge.
const PLANES: [usize; 2] = [0, 88];

/// How many strips a trail has. Each stands for a thousandth of a second out of 10, and the last one isn't reached.
const STRIPS: usize = 9;

/// A blade that has moved farther than this between two pictures, in metres, begins a new trail (K1 0x00481ae0). Nothing else
/// limits it: in a leap of the Force it is a sheet as wide as the way of two pictures.
const FARTHEST: f32 = 1.0;

/// One row of vertices with its places on the texture.
type Row = [Corner; ROW];

impl Blade<'_> {
    /// Adds the blade to a list. Its light doesn't depend on that around it.
    pub fn draw(&self, list: &mut QuadList) {
        let size = self.now.matrix3.x_axis.length();
        // Broken files could have fewer vertices.
        let is_whole = self.shape.positions.len().min(self.shape.texture_coordinates.len()) >= PLANES[1] + 2 * ROW;
        if size <= 0.0 || !is_whole {
            return;
        }
        let now = Placement::from(self.now);
        let before = self.before.map(Placement::from);
        let before = before
            .filter(|before| before.position != now.position && before.position.distance(now.position) <= FARTHEST);
        let style = QuadStyle { texture: self.texture, mixing: Mixing::Add, has_fog: self.has_fog };
        list.add(style, |quads| {
            let first = quads.len();
            match before {
                Some(before) => {
                    let ahead = self.ahead(&now, &before);
                    let side = now.turn * self.width();
                    self.sweep(&now, &before, PLANES[1], side, quads);
                    self.sweep(&now, &ahead, PLANES[0], -side, quads);
                }
                None => {
                    for plane in PLANES {
                        join(
                            &self.row(&now, &now, plane, plane),
                            &self.row(&now, &now, plane + ROW, plane + ROW),
                            quads,
                        );
                    }
                }
            }
            // So far they were counted from the blade.
            for corner in quads[first..].as_flattened_mut() {
                corner.position = now.position + corner.position * size;
            }
        });
    }

    /// From the middle of the blade to its edge, in the space of the node.
    fn width(&self) -> Vec3 {
        self.shape.positions[ROW] - self.shape.positions[0]
    }

    /// Where the blade gets when it goes on as it did.
    fn ahead(&self, now: &Placement, before: &Placement) -> Placement {
        let along = self.shape.positions[ROW - 1] - self.shape.positions[0];
        let along_before = now.turn.inverse() * (before.turn * along);
        let turn = turn_between(unit(along_before), unit(along));
        Placement { position: now.position * 2.0 - before.position, turn: now.turn * turn }
    }

    /// A row of vertices of a blade at `place`, counted from where it is now, with the places on the texture of another row.
    fn row(&self, now: &Placement, place: &Placement, first: usize, texture_row: usize) -> Row {
        std::array::from_fn(|index| Corner {
            position: place.position - now.position + place.turn * self.shape.positions[first + index],
            color: [255; 4],
            uv: self.shape.texture_coordinates[texture_row + index],
        })
    }

    /// Fans out a plane from where the blade is to another place. The last strip is as wide as the blade and has its soft
    /// edge. `side` is where it goes when the blade hardly moves.
    fn sweep(&self, now: &Placement, to: &Placement, plane: usize, side: Vec3, quads: &mut Vec<Quad>) {
        let mut last = self.row(now, now, plane, plane);
        let mut ways = [Vec3::ZERO; ROW];
        for strip in 1..=STRIPS {
            let share = strip as f32 / (STRIPS + 1) as f32;
            let place =
                Placement { position: now.position.lerp(to.position, share), turn: now.turn.slerp(to.turn, share) };
            let next = self.row(now, &place, plane, plane);
            join(&last, &next, quads);
            ways = std::array::from_fn(|index| next[index].position - last[index].position);
            last = next;
        }
        let width = self.width().length();
        let edge = std::array::from_fn(|index| {
            let (way, length) = (ways[index], ways[index].length());
            let way = match length {
                0.0 => way,
                _ if length >= width * 0.5 => way * (width / length),
                _ => side,
            };
            let uv = self.shape.texture_coordinates[plane + ROW + index];
            Corner { position: last[index].position + way, uv, ..last[index] }
        });
        join(&last, &edge, quads);
    }
}

/// The quads between two rows.
fn join(a: &Row, b: &Row, quads: &mut Vec<Quad>) {
    quads.extend((1..ROW).map(|next| [a[next - 1], b[next - 1], b[next], a[next]]));
}

#[cfg(test)]
mod tests {
    use ke_math::{Quat, Vec2};

    use super::*;

    /// A blade of 1 m along Z and 10 cm from its middle to its edge: one plane along X, the other along Y.
    fn shape() -> BladeTrail {
        let vertex = |index: usize| {
            let (row, along) = (index / ROW, (index % ROW) as f32 / 3.0);
            let across = if row % 2 == 1 { 0.1 } else { 0.0 };
            let place = if index < PLANES[1] { Vec3::new(across, 0.0, along) } else { Vec3::new(0.0, across, along) };
            (place, Vec2::new(0.5 + across * 5.0, along))
        };
        let (positions, texture_coordinates) = (0..176).map(vertex).unzip();
        BladeTrail { positions, texture_coordinates }
    }

    fn quads(now: Affine3, before: Option<Affine3>) -> Vec<Quad> {
        let mut list = QuadList::default();
        let texture = ResRef::new("w_lsabreblue01").expect("short");
        Blade { shape: &shape(), texture, has_fog: true, now, before }.draw(&mut list);
        assert!(list.runs().iter().all(|run| run.style == QuadStyle { texture, mixing: Mixing::Add, has_fog: true }));
        list.quads().to_vec()
    }

    fn at(x: f32) -> Affine3 {
        sized(x, 1.0)
    }

    fn sized(x: f32, size: f32) -> Affine3 {
        Affine3::from_scale_rotation_translation(Vec3::splat(size), Quat::IDENTITY, Vec3::new(x, 0.0, 5.0))
    }

    #[test]
    fn a_still_blade_has_two_planes_and_one_that_is_off_none() {
        let still = quads(at(1.0), None);
        assert_eq!(still.len(), 6);
        assert_eq!(still, quads(at(1.0), Some(at(1.0))), "in the same place");
        assert_eq!(still, quads(at(1.0), Some(at(-0.5))), "a jump of more than a metre");
        assert_eq!(still[0].map(|corner| corner.position.x), [1.0, 1.1, 1.1, 1.0]);
        assert_eq!(still[3].map(|corner| corner.position.y), [0.0, 0.1, 0.1, 0.0]);
        assert!(quads(sized(1.0, 0.0), None).is_empty());
        let growing = quads(sized(1.0, 0.5), None);
        assert!((growing[2][3].position.z - 5.5).abs() < 1e-6, "half as long while it is switched on");
    }

    #[test]
    fn a_blade_that_moves_fans_out_back_and_ahead() {
        let quads = quads(at(1.0), Some(at(0.0)));
        // Nine strips and the edge, each of three quads, twice.
        assert_eq!(quads.len(), 60);
        let ends = |quads: &[Quad]| {
            let x = quads.as_flattened().iter().map(|corner| corner.position.x);
            (x.clone().fold(f32::MAX, f32::min), x.fold(f32::MIN, f32::max))
        };
        let near =
            |a: (f32, f32), b: (f32, f32)| assert!((a.0 - b.0).abs() < 1e-5 && (a.1 - b.1).abs() < 1e-5, "{a:?}");
        // Nine tenths of the way, and as far again as the blade is wide.
        near(ends(&quads[..27]), (0.1, 1.0));
        near(ends(&quads[27..30]), (0.0, 0.1));
        near(ends(&quads[30..57]), (1.0, 1.9));
        near(ends(&quads[57..]), (1.9, 2.0));
        // Only the outer rows of the two last strips have the soft edge of the texture.
        let soft: Vec<usize> = (0..60).filter(|index| quads[*index].iter().any(|corner| corner.uv.x != 0.5)).collect();
        assert_eq!(soft, [27, 28, 29, 57, 58, 59]);
    }

    #[test]
    fn a_swing_goes_on_by_the_same_angle() {
        // A tenth of a turn about Y, away from the X axis, with a hilt that hardly moves.
        let turned = |angle: f32, x: f32| {
            Affine3::from_rotation_translation(Quat::from_rotation_y(angle), Vec3::new(x, 0.0, 0.0))
        };
        let quads = quads(turned(0.6, 0.001), Some(turned(0.0, 0.0)));
        let tip = |quad: &Quad, corner: usize| {
            let at = quad[corner].position;
            at.x.atan2(at.z)
        };
        assert!((tip(&quads[26], 2) - 0.06).abs() < 1e-2, "back by nine tenths: {}", tip(&quads[26], 2));
        assert!((tip(&quads[56], 2) - 1.14).abs() < 1e-2, "ahead by as much: {}", tip(&quads[56], 2));
        // At the hilt it moves less than half its width in a strip. There the edge goes to the side of the plane.
        let hilt = quads[27][1].position - quads[27][0].position;
        assert!(hilt.distance(Quat::from_rotation_y(0.6) * Vec3::new(0.1, 0.0, 0.0)) < 1e-5, "{hilt:?}");
        let tip = quads[29][2].position - quads[29][3].position;
        assert!((tip.length() - 0.1).abs() < 1e-5 && tip.x < 0.0, "{tip:?}");
    }
}
