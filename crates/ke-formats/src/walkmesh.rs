use ke_math::Vec3;

use crate::{Reader, Result};

/// The simple mesh of a room (WOK), a door (DWK) or a placeable (PWK) that stops creatures, carries them and is hit by lines
/// of sight.
#[derive(Clone, Debug, PartialEq)]
pub struct Walkmesh {
    /// Whether the vertices are places in the area, as in rooms. Everything in the mesh of a door or placeable is relative:
    /// `position` is added, the sum turned with the object, and the object's place added (K1 0x00596aa0).
    pub in_area: bool,
    /// Where the mesh is relative to its object.
    pub position: Vec3,
    /// Where creatures stand to use the object, relative to `position`. Zero means that there is no such place.
    pub use_points: [Vec3; 2],
    /// The corners of the faces.
    pub vertices: Vec<Vec3>,
    /// The faces. Those one can walk on come first.
    pub faces: Vec<WalkFace>,
    /// For every face one can walk on, the edges beyond its three sides. `None` is where the ground ends or another room
    /// begins.
    pub neighbours: Vec<[Option<WalkEdge>; 3]>,
    /// The faces as a tree of boxes, for rooms. The first box contains all others.
    pub boxes: Vec<WalkBox>,
    /// The sides of faces without a neighbour, as closed lines around the ground.
    pub borders: Vec<Vec<WalkBorder>>,
}

/// A triangle of a walkmesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkFace {
    /// Its corners in `vertices`.
    pub vertices: [u32; 3],
    /// Its row in `surfacemat.2da`, which says whether one can walk on it, see through it, and how steps sound.
    pub surface: u32,
    /// The direction it looks in.
    pub normal: Vec3,
    /// Minus the dot product of the normal and any point of the face.
    pub distance: f32,
}

/// A side of a face: from the corner with this number to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkEdge {
    /// The face.
    pub face: u32,
    /// The side, from 0 to 2.
    pub side: u32,
}

/// A side where the ground ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WalkBorder {
    /// The side.
    pub edge: WalkEdge,
    /// The room behind it, by its number in the layout, when the ground goes on there.
    pub room: Option<u32>,
}

/// A box around some of the faces.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WalkBox {
    /// The corner with the smallest numbers.
    pub min: Vec3,
    /// The corner with the largest numbers.
    pub max: Vec3,
    /// What is in it.
    pub content: WalkBoxContent,
}

/// What a box contains.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WalkBoxContent {
    /// One face.
    Face(u32),
    /// Two smaller boxes.
    Boxes {
        /// Their places in `boxes`.
        children: [u32; 2],
        /// The directions in which a line meets the first of them before the second, as bits: 1, 2 and 4 along x, y and z, 8,
        /// 16 and 32 against them (K1 0x00580920).
        first_when: u32,
    },
}

impl Walkmesh {
    /// Reads a walkmesh.
    ///
    /// # Errors
    ///
    /// Fails when the file isn't BWM V1.0 or is damaged.
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let file = Reader::new("BWM", bytes);
        let mut header = file.clone();
        if header.array()? != *b"BWM V1.0" {
            return Err(file.error("not BWM V1.0"));
        }
        let in_area = header.u32()? != 0;
        let mut use_points = [header.vec3()?, header.vec3()?];
        // The meshes of doors have a second pair, which contains `position` already. The original puts it in the place of
        // the first (K1 0x005ce770), so `position` counts twice there.
        for point in &mut use_points {
            let other = header.vec3()?;
            if other != Vec3::ZERO {
                *point = other;
            }
        }
        let position = header.vec3()?;
        let sections = header.clone();
        let mut fields = [0; 16];
        for field in &mut fields {
            *field = header.u32()?;
        }
        let [vertex_count, vertices, face_count, corners, surfaces, normals, distances, box_count, ..] = fields;
        let [.., boxes, root, neighbour_count, neighbours, border_count, borders, loop_count, loops] = fields;

        let vertices = items(&file, vertices, vertex_count, 12, Reader::vec3)?;
        let corners = items(&file, corners, face_count, 12, |file| Ok([file.u32()?, file.u32()?, file.u32()?]))?;
        let surfaces = items(&file, surfaces, face_count, 4, Reader::u32)?;
        let normals = items(&file, normals, face_count, 12, Reader::vec3)?;
        let distances = items(&file, distances, face_count, 4, Reader::f32)?;
        if corners.iter().flatten().any(|corner| *corner as usize >= vertices.len()) {
            return Err(sections.error("a face has a corner that doesn't exist"));
        }
        let faces = corners.into_iter().zip(surfaces).zip(normals.into_iter().zip(distances));
        let faces =
            faces.map(|((vertices, surface), (normal, distance))| WalkFace { vertices, surface, normal, distance });
        let faces: Vec<_> = faces.collect();

        let boxes = items(&file, boxes, box_count, 44, |file| WalkBox::read(file, face_count))?;
        if !boxes.is_empty() && (root != 0 || !is_tree(&boxes)) {
            return Err(sections.error("the boxes aren't a tree that starts with the first"));
        }
        if neighbour_count > face_count {
            return Err(sections.error("there are more faces with neighbours than faces"));
        }
        let edge = |file: &mut Reader| -> Result<Option<WalkEdge>> {
            let place = file.clone();
            match file.u32()? {
                u32::MAX => Ok(None),
                edge if edge / 3 < face_count => Ok(Some(WalkEdge { face: edge / 3, side: edge % 3 })),
                _ => Err(place.error("the edge belongs to a face that doesn't exist")),
            }
        };
        let neighbours =
            items(&file, neighbours, neighbour_count, 12, |file| Ok([edge(file)?, edge(file)?, edge(file)?]))?;
        let borders = items(&file, borders, border_count, 8, |file| {
            let edge = edge(file)?.ok_or_else(|| file.error("a border without an edge"))?;
            Ok(WalkBorder { edge, room: Some(file.u32()?).filter(|room| *room != u32::MAX) })
        })?;
        let mut start = 0;
        let borders = items(&file, loops, loop_count, 4, |file| {
            let end = file.u32()? as usize;
            let line =
                borders.get(start..end).ok_or_else(|| file.error("a border ends before it starts or too late"))?;
            start = end;
            Ok(line.to_vec())
        })?;
        Ok(Self { in_area, position, use_points, vertices, faces, neighbours, boxes, borders })
    }
}

impl WalkBox {
    fn read(file: &mut Reader, face_count: u32) -> Result<Self> {
        let place = file.clone();
        let (min, max, face) = (file.vec3()?, file.vec3()?, file.u32()?);
        // Always 4, and not read.
        file.u32()?;
        let (first_when, children) = (file.u32()?, [file.u32()?, file.u32()?]);
        let content = match face {
            u32::MAX => WalkBoxContent::Boxes { children, first_when },
            face if face < face_count => WalkBoxContent::Face(face),
            _ => return Err(place.error("the box contains a face that doesn't exist")),
        };
        Ok(Self { min, max, content })
    }
}

/// Whether every box lies in one other and the first in none, so that a search always ends.
fn is_tree(boxes: &[WalkBox]) -> bool {
    let mut free = vec![true; boxes.len()];
    free[0] = false;
    boxes.iter().all(|node| match node.content {
        WalkBoxContent::Face(_) => true,
        WalkBoxContent::Boxes { children, .. } => {
            children.iter().all(|child| free.get_mut(*child as usize).is_some_and(std::mem::take))
        }
    })
}

/// Reads `count` items of `size` bytes each from `place` on.
fn items<'a, T>(
    file: &Reader<'a>,
    place: u32,
    count: u32,
    size: usize,
    mut item: impl FnMut(&mut Reader<'a>) -> Result<T>,
) -> Result<Vec<T>> {
    let mut file = file.at(place as usize)?;
    if (count as usize).saturating_mul(size) > file.remaining() {
        return Err(file.error(format!("{count} items of {size} bytes don't fit into the file")));
    }
    (0..count).map(|_| item(&mut file)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::damage::damage;

    /// A square of two faces, and a wall that nobody can walk on:
    ///
    /// ```text
    /// 3 --- 2
    /// | 1 / |
    /// | / 0 |
    /// 0 --- 1
    /// ```
    fn square(change: impl Fn(&mut [u32; 16])) -> Vec<u8> {
        const NONE: u32 = u32::MAX;
        let floats = |bytes: &mut Vec<u8>, numbers: &[f32]| bytes.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
        let words = |bytes: &mut Vec<u8>, numbers: &[u32]| bytes.extend(numbers.iter().flat_map(|n| n.to_le_bytes()));
        let mut sections = Vec::new();
        let mut fields = [5, 0, 3, 0, 0, 0, 0, 5, 0, 0, 2, 0, 4, 0, 1, 0];
        let mut begin = |field: usize, sections: &Vec<u8>| fields[field] = 136 + sections.len() as u32;
        begin(1, &sections);
        floats(&mut sections, &[0.0, 0.0, 1.0, 2.0, 0.0, 1.0, 2.0, 2.0, 1.0, 0.0, 2.0, 1.0, 0.0, 0.0, 5.0]);
        begin(3, &sections);
        words(&mut sections, &[0, 1, 2, 0, 2, 3, 0, 1, 4]);
        begin(4, &sections);
        words(&mut sections, &[4, 4, 7]);
        begin(5, &sections);
        floats(&mut sections, &[0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0]);
        begin(6, &sections);
        floats(&mut sections, &[-1.0, -1.0, 0.0]);
        begin(8, &sections);
        for (face, first_when, children) in
            [(NONE, 4, [1, 2]), (NONE, 8, [3, 4]), (2, 0, [NONE; 2]), (0, 0, [NONE; 2]), (1, 0, [NONE; 2])]
        {
            floats(&mut sections, &[0.0, 0.0, 1.0, 2.0, 2.0, 5.0]);
            words(&mut sections, &[face, 4, first_when, children[0], children[1]]);
        }
        begin(11, &sections);
        words(&mut sections, &[NONE, NONE, 3, 2, NONE, NONE]);
        begin(13, &sections);
        words(&mut sections, &[0, NONE, 1, 6, 4, NONE, 5, NONE]);
        begin(15, &sections);
        words(&mut sections, &[4]);
        change(&mut fields);
        let mut bytes = b"BWM V1.0".to_vec();
        words(&mut bytes, &[1]);
        floats(&mut bytes, &[0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 7.0, 0.0, 0.0, 1.0, 2.0, 3.0]);
        words(&mut bytes, &fields);
        bytes.extend(sections);
        bytes
    }

    fn read(change: impl Fn(&mut [u32; 16])) -> Result<Walkmesh> {
        Walkmesh::read(&square(change))
    }

    #[test]
    fn a_square() -> Result<()> {
        let mesh = read(|_| {})?;
        assert!(mesh.in_area);
        assert_eq!(mesh.position, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(mesh.use_points, [Vec3::new(0.5, 0.0, 0.0), Vec3::new(7.0, 0.0, 0.0)], "a door's own point wins");
        let floor = WalkFace { vertices: [0, 2, 3], surface: 4, normal: Vec3::new(0.0, 0.0, 1.0), distance: -1.0 };
        assert_eq!((mesh.vertices.len(), mesh.faces.len(), mesh.faces[1]), (5, 3, floor));
        let edge = |face, side| WalkEdge { face, side };
        assert_eq!(mesh.neighbours, [[None, None, Some(edge(1, 0))], [Some(edge(0, 2)), None, None]]);
        assert_eq!(mesh.boxes[0].content, WalkBoxContent::Boxes { children: [1, 2], first_when: 4 });
        assert_eq!(mesh.boxes[2].content, WalkBoxContent::Face(2));
        let [border] = mesh.borders.as_slice() else { panic!("one line around the square") };
        assert_eq!(
            border.iter().map(|border| border.edge).collect::<Vec<_>>(),
            [edge(0, 0), edge(0, 1), edge(1, 1), edge(1, 2)]
        );
        assert_eq!(border[1].room, Some(6));
        assert_eq!(border[0].room, None);
        Ok(())
    }

    #[test]
    fn refuses_what_doesnt_fit_together() {
        let problem = |change: fn(&mut [u32; 16])| read(change).expect_err("damaged").problem;
        assert_eq!(problem(|fields| fields[0] = 3), "a face has a corner that doesn't exist");
        assert_eq!(problem(|fields| fields[9] = 1), "the boxes aren't a tree that starts with the first");
        assert_eq!(problem(|fields| fields[7] = 2), "the boxes aren't a tree that starts with the first");
        assert_eq!(problem(|fields| fields[2] = 2), "the box contains a face that doesn't exist");
        assert_eq!(problem(|fields| fields[10] = 4), "there are more faces with neighbours than faces");
        assert_eq!(problem(|fields| fields[12] = 3), "a border ends before it starts or too late");
        assert!(problem(|fields| fields[0] = u32::MAX).contains("don't fit into the file"));
        let bytes = square(|_| {});
        for length in 0..bytes.len() {
            assert!(Walkmesh::read(&bytes[..length]).is_err(), "cut off after {length} bytes");
        }
    }

    #[test]
    fn survives_damage() {
        damage(&square(|_| {}), |bytes| {
            let mesh = Walkmesh::read(bytes).ok()?;
            // A search from the first box ends.
            let mut open = if mesh.boxes.is_empty() { vec![] } else { vec![0] };
            let mut visited = 1;
            while let Some(node) = open.pop() {
                visited += 1;
                if let WalkBoxContent::Boxes { children, .. } = mesh.boxes[node as usize].content {
                    open.extend(children);
                }
            }
            Some(visited + 12 * (mesh.vertices.len() + mesh.faces.len() + mesh.neighbours.len()))
        });
    }
}
