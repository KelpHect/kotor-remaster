use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use ke_math::Vec3;

/// The vertices of a mesh, as many of each.
#[derive(Clone, Copy)]
pub(super) struct Vertices<'a> {
    pub(super) positions: &'a [Vec3],
    pub(super) normals: &'a [Vec3],
}

/// Shows a surface with about `wanted` triangles, and says how far it may be from where it was.
///
/// It moves one vertex after the other onto a neighbour, always the one that changes the surface least, until few enough are
/// left or no more can go. The vertices stay as they are. Borders stay borders, and seams between two pieces of a texture stay
/// closed. The distance is measured with quadrics: Garland and Heckbert, Surface Simplification Using Quadric Error Metrics
/// (1997).
pub(super) fn simplify(triangles: &[[u32; 3]], vertices: Vertices<'_>, wanted: usize) -> (Vec<[u32; 3]>, f32) {
    let mut surface = Surface::new(triangles, vertices);
    let mut queue: BinaryHeap<Move> = BinaryHeap::new();
    for corner in 0..surface.corners.len() as u32 {
        surface.moves_of(corner, &mut queue);
    }
    let mut farthest = 0.0_f32;
    while surface.count > wanted
        && let Some(next) = queue.pop()
    {
        if next.age != surface.age_of(next.from, next.to) || !surface.can_go(next.from, next.to) {
            continue;
        }
        farthest = farthest.max(next.distance);
        surface.go(next.from, next.to);
        surface.moves_of(next.to, &mut queue);
        for neighbour in surface.neighbours(next.to) {
            surface.moves_of(neighbour, &mut queue);
        }
    }
    (surface.triangles.into_iter().flatten().collect(), farthest)
}

/// A corner of the surface: all vertices at one place. It has several where the texture or the normal jumps.
struct Corner {
    position: Vec3,
    /// The triangles around it. Some may be gone.
    triangles: Vec<u32>,
    quadric: Quadric,
    is_border: bool,
    /// Counts up when something around it changes.
    age: u32,
    is_gone: bool,
}

struct Surface<'a> {
    vertices: Vertices<'a>,
    corners: Vec<Corner>,
    /// The corner of every vertex.
    corner_of: Vec<u32>,
    triangles: Vec<Option<[u32; 3]>>,
    count: usize,
}

/// A corner that could move onto another.
#[derive(PartialEq)]
struct Move {
    cost: f64,
    distance: f32,
    from: u32,
    to: u32,
    age: u32,
}

impl Eq for Move {}

impl PartialOrd for Move {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Move {
    /// The cheapest is the greatest, which the queue gives first. The numbers make the order the same in every run.
    fn cmp(&self, other: &Self) -> Ordering {
        let numbers = |this: &Self| (this.from, this.to, this.age);
        other.cost.total_cmp(&self.cost).then_with(|| numbers(other).cmp(&numbers(self)))
    }
}

/// The sum of the squared distances to some planes, each as heavy as its triangle is large.
#[derive(Clone, Copy, Default)]
struct Quadric {
    /// xx, xy, xz, xw, yy, yz, yw, zz, zw, ww
    sums: [f64; 10],
    weight: f64,
}

impl Quadric {
    fn plane(normal: Vec3, point: Vec3, weight: f64) -> Self {
        let [x, y, z] = normal.to_array().map(f64::from);
        let w = -point.to_array().into_iter().zip([x, y, z]).map(|(p, n)| f64::from(p) * n).sum::<f64>();
        let sums = [x * x, x * y, x * z, x * w, y * y, y * z, y * w, z * z, z * w, w * w].map(|sum| sum * weight);
        Self { sums, weight }
    }

    fn add(&mut self, other: &Self) {
        self.sums.iter_mut().zip(other.sums).for_each(|(sum, other)| *sum += other);
        self.weight += other.weight;
    }

    fn at(&self, point: Vec3) -> f64 {
        let [x, y, z] = point.to_array().map(f64::from);
        let [xx, xy, xz, xw, yy, yz, yw, zz, zw, ww] = self.sums;
        let mixed = xy * x * y + xz * x * z + yz * y * z + xw * x + yw * y + zw * z;
        (xx * x * x + yy * y * y + zz * z * z + ww + 2.0 * mixed).max(0.0)
    }
}

impl<'a> Surface<'a> {
    fn new(triangles: &[[u32; 3]], vertices: Vertices<'a>) -> Self {
        let mut numbers: HashMap<[u32; 3], u32> = HashMap::new();
        let mut corners: Vec<Corner> = Vec::new();
        let corner_of = vertices.positions.iter().map(|position| {
            // Adding 0 makes one number of the two zeros.
            *numbers.entry(position.to_array().map(|part| (part + 0.0).to_bits())).or_insert_with(|| {
                corners.push(Corner {
                    position: *position,
                    triangles: Vec::new(),
                    quadric: Quadric::default(),
                    is_border: false,
                    age: 0,
                    is_gone: false,
                });
                corners.len() as u32 - 1
            })
        });
        let corner_of: Vec<u32> = corner_of.collect();
        let mut this = Self { vertices, corners, corner_of, triangles: Vec::new(), count: 0 };
        // How many triangles have an edge, and the vertices of the first.
        let mut edges: HashMap<[u32; 2], (u32, [u32; 2], Vec3)> = HashMap::new();
        let mut seams = Vec::new();
        for triangle in triangles {
            let own = triangle.map(|vertex| this.corner_of[vertex as usize]);
            let [a, b, c] = own.map(|corner| this.corners[corner as usize].position);
            let across = (b - a).cross(c - a);
            let Some(normal) = across.try_normalize() else { continue };
            let number = this.triangles.len() as u32;
            this.triangles.push(Some(*triangle));
            let plane = Quadric::plane(normal, a, f64::from(across.length()) * 0.5);
            for (place, corner) in own.into_iter().enumerate() {
                this.corners[corner as usize].quadric.add(&plane);
                this.corners[corner as usize].triangles.push(number);
                let next = own[(place + 1) % 3];
                let ends = [triangle[place], triangle[(place + 1) % 3]];
                let (key, ends) =
                    if corner < next { ([corner, next], ends) } else { ([next, corner], [ends[1], ends[0]]) };
                let edge = edges.entry(key).or_insert((0, ends, normal));
                edge.0 += 1;
                if edge.1 != ends {
                    seams.push((key, normal));
                }
            }
        }
        this.count = this.triangles.len();
        let borders = edges.iter().filter(|(_, (count, ..))| *count == 1).map(|(key, (.., normal))| (*key, *normal));
        let mut borders: Vec<([u32; 2], Vec3)> = borders.collect();
        for corner in borders.iter().flat_map(|(key, _)| *key) {
            this.corners[corner as usize].is_border = true;
        }
        borders.extend(seams);
        borders.sort_by_key(|(key, _)| *key);
        for (key, normal) in borders {
            this.hold(key, normal);
        }
        this
    }

    /// Lets the corners of an edge move along it, but hardly away from it.
    fn hold(&mut self, ends: [u32; 2], normal: Vec3) {
        let [a, b] = ends.map(|corner| self.corners[corner as usize].position);
        let Some(aside) = (b - a).cross(normal).try_normalize() else { return };
        let mut plane = Quadric::plane(aside, a, 4.0 * f64::from((b - a).length_squared()));
        // It adds to the cost, not to the size of the surface.
        plane.weight = 0.0;
        ends.into_iter().for_each(|corner| self.corners[corner as usize].quadric.add(&plane));
    }

    fn around(&self, corner: u32) -> impl Iterator<Item = (u32, [u32; 3])> + '_ {
        let triangles = &self.corners[corner as usize].triangles;
        triangles.iter().filter_map(|number| Some((*number, self.triangles[*number as usize]?)))
    }

    fn corners_of(&self, triangle: [u32; 3]) -> [u32; 3] {
        triangle.map(|vertex| self.corner_of[vertex as usize])
    }

    fn neighbours(&self, corner: u32) -> Vec<u32> {
        let mut all: Vec<u32> = self.around(corner).flat_map(|(_, triangle)| self.corners_of(triangle)).collect();
        all.sort_unstable();
        all.dedup();
        all.retain(|other| *other != corner);
        all
    }

    fn age_of(&self, from: u32, to: u32) -> u32 {
        let [from, to] = [from, to].map(|corner| &self.corners[corner as usize]);
        if from.is_gone || to.is_gone { u32::MAX } else { from.age + to.age }
    }

    /// Queues every way in which a corner can move.
    fn moves_of(&self, from: u32, queue: &mut BinaryHeap<Move>) {
        let corner = &self.corners[from as usize];
        for to in self.neighbours(from) {
            let other = &self.corners[to as usize];
            let mut quadric = corner.quadric;
            quadric.add(&other.quadric);
            let moved = quadric.at(other.position);
            let weight = quadric.weight.max(f64::MIN_POSITIVE);
            queue.push(Move {
                cost: moved + self.jump(from, to) * f64::from(corner.position.distance_squared(other.position)),
                distance: (moved / weight).sqrt() as f32,
                from,
                to,
                age: self.age_of(from, to),
            });
        }
    }

    /// How much the look changes from one corner to the other, where the shape doesn't.
    fn jump(&self, from: u32, to: u32) -> f64 {
        let pairs = self.pairs(from, to);
        let change = |(a, b): &(u32, u32)| {
            let normals = [*a, *b].map(|vertex| self.vertices.normals[vertex as usize]);
            f64::from(normals[0].distance_squared(normals[1])) * 0.05
        };
        pairs.iter().map(change).fold(0.0, f64::max)
    }

    /// For the vertices of a corner the one at the other corner on the same piece of the surface.
    fn pairs(&self, from: u32, to: u32) -> Vec<(u32, u32)> {
        let mut pairs = Vec::new();
        for (_, triangle) in self.around(from) {
            let at = |corner| triangle.into_iter().find(|vertex| self.corner_of[*vertex as usize] == corner);
            if let (Some(a), Some(b)) = (at(from), at(to)) {
                pairs.push((a, b));
            }
        }
        pairs
    }

    fn can_go(&self, from: u32, to: u32) -> bool {
        let pairs = self.pairs(from, to);
        // On a border it stays on the border, whose edges have a triangle on one side only.
        if self.corners[from as usize].is_border && pairs.len() != 1 {
            return false;
        }
        // Two sheets must not grow together: whoever is next to both is in a triangle with both.
        let (own, other) = (self.neighbours(from), self.neighbours(to));
        if own.iter().filter(|corner| other.binary_search(corner).is_ok()).count() != pairs.len() {
            return false;
        }
        let target = self.corners[to as usize].position;
        self.around(from).all(|(_, triangle)| {
            let corners = self.corners_of(triangle);
            if corners.contains(&to) {
                return true;
            }
            let is_paired = triangle.into_iter().zip(corners).filter(|(_, corner)| *corner == from);
            let mut is_paired = is_paired.map(|(vertex, _)| pairs.iter().any(|(own, _)| *own == vertex));
            let places = corners.map(|corner| self.corners[corner as usize].position);
            let moved = [0, 1, 2].map(|at| if corners[at] == from { target } else { places[at] });
            let facing = |[a, b, c]: [Vec3; 3]| (b - a).cross(c - a).try_normalize();
            let turns = facing(places).zip(facing(moved)).is_none_or(|(before, after)| before.dot(after) < 0.3);
            is_paired.all(|is_paired| is_paired) && !turns
        })
    }

    fn go(&mut self, from: u32, to: u32) {
        let pairs = self.pairs(from, to);
        let all: Vec<(u32, [u32; 3])> = self.around(from).collect();
        for (number, triangle) in all {
            let place = &mut self.triangles[number as usize];
            if triangle.iter().any(|vertex| self.corner_of[*vertex as usize] == to) {
                *place = None;
                self.count -= 1;
                continue;
            }
            let moved = |vertex: u32| pairs.iter().find(|(own, _)| *own == vertex).map_or(vertex, |(_, other)| *other);
            *place = Some(triangle.map(moved));
            self.corners[to as usize].triangles.push(number);
        }
        let quadric = self.corners[from as usize].quadric;
        self.corners[from as usize].is_gone = true;
        self.corners[to as usize].quadric.add(&quadric);
        self.corners[to as usize].age += 1;
        for neighbour in self.neighbours(to) {
            self.corners[neighbour as usize].age += 1;
        }
        let Self { corners, triangles, .. } = self;
        corners[to as usize].triangles.retain(|number| triangles[*number as usize].is_some());
    }
}

/// Puts triangles into an order in which neighbours follow each other, so that few meshlets hold them.
pub(super) fn gather(
    triangles: &[[u32; 3]],
    positions: &[Vec3],
    most_vertices: usize,
    most_triangles: usize,
) -> Vec<[u32; 3]> {
    let mut around: Vec<Vec<u32>> = vec![Vec::new(); positions.len()];
    for (number, triangle) in triangles.iter().enumerate() {
        triangle.iter().for_each(|vertex| around[*vertex as usize].push(number as u32));
    }
    let middle =
        |triangle: &[u32; 3]| triangle.iter().map(|vertex| positions[*vertex as usize]).sum::<Vec3>() * (1.0 / 3.0);
    let mut ordered = Vec::with_capacity(triangles.len());
    let mut is_taken = vec![false; triangles.len()];
    let mut next_seed = 0;
    let mut near: Vec<u32> = Vec::new();
    while ordered.len() < triangles.len() {
        // A new group starts beside the last one, or where nothing has been taken yet.
        let beside = near.iter().copied().find(|number| !is_taken[*number as usize]);
        let seed = beside.unwrap_or_else(|| {
            next_seed += is_taken[next_seed..].iter().take_while(|is_taken| **is_taken).count();
            next_seed as u32
        });
        near.clear();
        let mut own: Vec<u32> = Vec::with_capacity(most_vertices);
        let (mut next, mut count, mut sum) = (Some(seed), 0, Vec3::ZERO);
        while let Some(number) = next {
            let triangle = triangles[number as usize];
            is_taken[number as usize] = true;
            ordered.push(triangle);
            count += 1;
            sum += middle(&triangle);
            for vertex in triangle {
                if !own.contains(&vertex) {
                    own.push(vertex);
                    near.extend(around[vertex as usize].iter().filter(|number| !is_taken[**number as usize]));
                }
            }
            near.retain(|number| !is_taken[*number as usize]);
            if count == most_triangles {
                break;
            }
            let center = sum * (1.0 / count as f32);
            let new = |number: u32| triangles[number as usize].iter().filter(|vertex| !own.contains(vertex)).count();
            let fitting =
                near.iter().map(|number| (new(*number), *number)).filter(|(new, _)| own.len() + new <= most_vertices);
            let away = |number: u32| middle(&triangles[number as usize]).distance_squared(center);
            next = fitting
                .min_by(|(a_new, a), (b_new, b)| a_new.cmp(b_new).then_with(|| away(*a).total_cmp(&away(*b))))
                .map(|(_, number)| number);
        }
    }
    ordered
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sheet of squares with sides of 1 m, as high as `height` says.
    fn sheet(side: u32, height: impl Fn(f32, f32) -> f32) -> (Vec<[u32; 3]>, Vec<Vec3>) {
        let at = |x: u32, y: u32| Vec3::new(x as f32, y as f32, height(x as f32, y as f32));
        let positions = (0..=side).flat_map(|y| (0..=side).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect();
        let square = |x: u32, y: u32| {
            let corner = y * (side + 1) + x;
            let above = corner + side + 1;
            [[corner, corner + 1, above + 1], [corner, above + 1, above]]
        };
        ((0..side).flat_map(|y| (0..side).flat_map(move |x| square(x, y))).collect(), positions)
    }

    fn simpler(triangles: &[[u32; 3]], positions: &[Vec3], wanted: usize) -> (Vec<[u32; 3]>, f32) {
        let normals = vec![Vec3::Z; positions.len()];
        simplify(triangles, Vertices { positions, normals: &normals }, wanted)
    }

    fn area(triangles: &[[u32; 3]], positions: &[Vec3]) -> f32 {
        let area = |[a, b, c]: [Vec3; 3]| (b - a).cross(c - a).z * 0.5;
        triangles.iter().map(|triangle| area(triangle.map(|vertex| positions[vertex as usize]))).sum()
    }

    #[test]
    fn a_flat_sheet_needs_two_triangles() {
        let (triangles, positions) = sheet(12, |_, _| 3.0);
        let (few, distance) = simpler(&triangles, &positions, 2);
        assert!(few.len() <= 4 && distance < 1e-3, "{} triangles, {distance} off", few.len());
        assert!((area(&few, &positions) - 144.0).abs() < 1e-3, "it covers the same square");
    }

    #[test]
    fn a_ridge_stays_and_the_distance_is_told() {
        let (triangles, positions) = sheet(16, |x, _| 4.0 - (x - 8.0).abs() * 0.5);
        let (few, distance) = simpler(&triangles, &positions, 8);
        assert!(few.len() <= 12 && distance < 1e-3, "{} triangles, {distance} off", few.len());
        let top = few.iter().flatten().map(|vertex| positions[*vertex as usize].z).fold(0.0, f32::max);
        assert_eq!(top, 4.0);
        let (triangles, positions) = sheet(16, |x, y| (x * 0.7).sin() + (y * 0.9).cos());
        let (few, distance) = simpler(&triangles, &positions, 100);
        assert!(few.len() <= 100 && (0.01..1.0).contains(&distance), "{} triangles, {distance} off", few.len());
    }

    #[test]
    fn a_seam_of_the_texture_stays_closed() {
        // Two sheets that meet at x = 4 with vertices of their own.
        let (one, positions) = sheet(4, |_, _| 0.0);
        let count = positions.len() as u32;
        let other = one.iter().map(|triangle| triangle.map(|vertex| vertex + count));
        let triangles: Vec<[u32; 3]> = one.iter().copied().chain(other).collect();
        let all: Vec<Vec3> = positions.iter().copied().chain(positions.iter().map(|at| *at + Vec3::X * 4.0)).collect();
        let (few, _) = simpler(&triangles, &all, 4);
        assert!(few.len() <= 8 && (area(&few, &all) - 32.0).abs() < 1e-3, "{few:?}");
        assert!(few.iter().all(|[a, b, c]| (*a < count) == (*b < count) && (*b < count) == (*c < count)));
    }

    #[test]
    fn gathering_keeps_all_triangles_and_fills_the_groups() {
        let (triangles, positions) = sheet(40, |_, _| 0.0);
        let ordered = gather(&triangles, &positions, 64, 126);
        let sorted = |triangles: &[[u32; 3]]| {
            let mut all = triangles.to_vec();
            all.sort_unstable();
            all
        };
        assert_eq!(sorted(&ordered), sorted(&triangles));
        let groups = super::super::meshlets::cut(&ordered, &positions).meshlets.len();
        assert!(groups < 45, "{groups} groups for 3200 triangles");
    }
}
