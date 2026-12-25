//! Triangles that are found by where they are.

use ke_math::{Vec2, Vec3};

/// Triangles of a walkmesh in a tree of boxes, so that a question about a place looks at a few of them only.
#[derive(Clone, Debug, Default)]
pub(super) struct Faces {
    nodes: Vec<Node>,
    /// The triangles in the order of the tree.
    faces: Vec<Face>,
}

/// A triangle.
#[derive(Clone, Copy, Debug)]
pub(super) struct Face {
    /// Its number in the walkmesh.
    pub number: u32,
    /// Its corners. Seen from its front they go against the clock.
    pub corners: [Vec3; 3],
}

/// A box and what is in it.
#[derive(Clone, Copy, Debug)]
struct Node {
    min: Vec3,
    max: Vec3,
    /// The first of its triangles, or the first of its two boxes when `count` is 0.
    first: u32,
    count: u32,
}

/// So many triangles aren't worth another box.
const LEAF: usize = 4;

impl Face {
    fn min(&self) -> Vec3 {
        self.corners[0].min(self.corners[1]).min(self.corners[2])
    }

    fn max(&self) -> Vec3 {
        self.corners[0].max(self.corners[1]).max(self.corners[2])
    }

    /// Whether a point lies in it or on its edge, seen from above. Only for a triangle whose front looks up.
    pub fn is_under(&self, point: Vec2) -> bool {
        (0..3).all(|side| {
            let (start, end) = (self.corners[side].truncate(), self.corners[(side + 1) % 3].truncate());
            (end - start).perp_dot(point - start) >= 0.0
        })
    }

    /// How high its plane is at a point. An upright triangle has the height of its first corner.
    pub fn height(&self, point: Vec2) -> f32 {
        let [a, b, c] = self.corners;
        let normal = (b - a).cross(c - a);
        let from = point - a.truncate();
        if normal.z == 0.0 { a.z } else { a.z - (normal.x * from.x + normal.y * from.y) / normal.z }
    }
}

impl Faces {
    /// No triangles at all.
    pub const EMPTY: Self = Self { nodes: Vec::new(), faces: Vec::new() };

    /// Puts triangles into a tree.
    pub fn new(mut faces: Vec<Face>) -> Self {
        let mut nodes = Vec::with_capacity(faces.len());
        if !faces.is_empty() {
            nodes.push(Node { min: Vec3::ZERO, max: Vec3::ZERO, first: 0, count: 0 });
            Self::split(&mut nodes, 0, &mut faces, 0);
        }
        Self { nodes, faces }
    }

    /// Fills the box `at` with triangles, of which the first has the place `first` in the end. Each half goes on in a box
    /// of its own, so the tree is never deeper than the number of triangles has bits.
    fn split(nodes: &mut Vec<Node>, at: usize, faces: &mut [Face], first: usize) {
        let min = faces.iter().map(Face::min).reduce(Vec3::min).unwrap_or(Vec3::ZERO);
        let max = faces.iter().map(Face::max).reduce(Vec3::max).unwrap_or(Vec3::ZERO);
        if faces.len() <= LEAF {
            nodes[at] = Node { min, max, first: first as u32, count: faces.len() as u32 };
            return;
        }
        let size = max - min;
        let middle = |face: &Face| {
            let sum = face.min() + face.max();
            if size.x >= size.y { sum.x } else { sum.y }
        };
        let half = faces.len() / 2;
        faces
            .select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)).then_with(|| a.number.cmp(&b.number)));
        let children = nodes.len();
        nodes[at] = Node { min, max, first: children as u32, count: 0 };
        nodes.extend([nodes[at]; 2]);
        let (left, right) = faces.split_at_mut(half);
        Self::split(nodes, children, left, first);
        Self::split(nodes, children + 1, right, first + half);
    }

    /// The box around all triangles.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        self.nodes.first().map(|node| (node.min, node.max))
    }

    /// The triangles for whose boxes `touches` holds, given two corners. The order is that of the tree.
    ///
    /// Each triangle has to be asked for itself: an upright one is "under" every point that is in line with it, also far away.
    pub fn near(&self, touches: impl Fn(Vec3, Vec3) -> bool) -> impl Iterator<Item = &Face> {
        // Every level adds one box at most.
        let mut open = [0_u32; 40];
        let mut count = usize::from(!self.nodes.is_empty());
        let mut found: &[Face] = &[];
        std::iter::from_fn(move || {
            loop {
                if let Some((face, rest)) = found.split_first() {
                    found = rest;
                    if touches(face.min(), face.max()) {
                        return Some(face);
                    }
                    continue;
                }
                count = count.checked_sub(1)?;
                let node = &self.nodes[open[count] as usize];
                if !touches(node.min, node.max) {
                    continue;
                }
                let first = node.first as usize;
                if node.count > 0 {
                    found = &self.faces[first..first + node.count as usize];
                } else {
                    (open[count], open[count + 1]) = (node.first, node.first + 1);
                    count += 2;
                }
            }
        })
    }

    /// The highest triangle at a point, of those that look up.
    pub fn highest(&self, point: Vec2) -> Option<(&Face, f32)> {
        let is_over = |min: Vec3, max: Vec3| (min.x..=max.x).contains(&point.x) && (min.y..=max.y).contains(&point.y);
        let under = self.near(is_over).filter(|face| face.is_under(point));
        under.map(|face| (face, face.height(point))).reduce(|best, face| if face.1 > best.1 { face } else { best })
    }
}
