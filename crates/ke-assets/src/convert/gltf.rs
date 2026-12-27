use ke_formats::FormatError;
use ke_formats::gltf::{Gltf, GltfAlpha, GltfMaterial, GltfMesh};
use ke_math::{Vec2, Vec3};

use super::meshlets::{Cut, cut};
use super::model::write_groups;
use super::pack::{self, Data};
use super::simplify::{Vertices, gather, simplify};
use crate::{Bounds, DetailLevel, Geometry, Material, Mesh, MeshKind, Meshlet, Model, OwnMaterial};

/// Turns a model of ours into what is drawn. Everything with one material becomes one mesh. A file without levels of detail
/// gets coarser ones.
pub(crate) fn convert(file: &[u8]) -> Result<(Model, Vec<u8>), FormatError> {
    let gltf = Gltf::read(file)?;
    let mut data = Data::default();
    let all = Bounds::around(gltf.meshes.iter().flat_map(|mesh| mesh.positions.iter().copied()));
    let last_level = gltf.meshes.iter().map(|mesh| mesh.level).max().unwrap_or(0);
    let mut meshes = Vec::new();
    for material in (0..gltf.materials.len()).map(Some).chain([None]) {
        let parts = gltf.meshes.iter().filter(|mesh| mesh.material == material && !mesh.triangles.is_empty());
        let mut surface = Surface::default();
        surface.levels.resize(last_level as usize + 1, Vec::new());
        parts.for_each(|part| surface.add(part));
        if surface.levels.iter().all(Vec::is_empty) {
            continue;
        }
        let levels = if last_level == 0 { surface.coarser() } else { surface.levels_as_made(all.radius) };
        let look = material.map_or_else(plain, |material| own_material(&gltf.materials[material]));
        meshes.push(surface.write(&levels, look, &mut data));
    }
    Ok((Model { meshes, casters: Vec::new(), bounds: all }, data.0))
}

/// What a surface without a material looks like.
fn plain() -> Material {
    own_material(&GltfMaterial { metalness: 0.0, ..GltfMaterial::default() })
}

fn own_material(material: &GltfMaterial) -> Material {
    let picture = |number: Option<usize>| number.map(|number| number as u32);
    let own = OwnMaterial {
        kind: material.kind.as_deref().map(Into::into),
        color_picture: picture(material.color_picture),
        normal_picture: picture(material.normal_picture),
        matter_picture: picture(material.matter_picture),
        has_occlusion: material.has_occlusion,
        glow_picture: picture(material.glow_picture),
        roughness: material.roughness,
        metalness: material.metalness,
        holes: if let GltfAlpha::Holes(least) = material.alpha { Some(least) } else { None },
        is_glass: material.alpha == GltfAlpha::Glass,
        two_sided: material.two_sided,
    };
    Material {
        texture: None,
        lightmap: None,
        diffuse: material.color.truncate(),
        ambient: material.color.truncate(),
        self_illumination: material.glow,
        alpha: if own.is_glass { material.color.w } else { 1.0 },
        transparency_hint: 0,
        scroll: None,
        beaming: false,
        rotate_texture: false,
        background: false,
        dirt: None,
        hidden_in_holograms: false,
        own: Some(Box::new(own)),
    }
}

/// Everything of a model that has one material.
#[derive(Default)]
struct Surface {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    texture_coordinates: Vec<Vec2>,
    /// The triangles of every level in the file.
    levels: Vec<Vec<[u32; 3]>>,
}

/// Triangles, and how far they may be from the finest ones.
type Level = (Vec<[u32; 3]>, f32);

impl Surface {
    fn add(&mut self, part: &GltfMesh) {
        let first = self.positions.len() as u32;
        self.positions.extend(&part.positions);
        self.normals.extend(&part.normals);
        self.texture_coordinates.extend(&part.texture_coordinates);
        let triangles = part.triangles.iter().map(|triangle| triangle.map(|vertex| first + vertex));
        self.levels[part.level as usize].extend(triangles);
    }

    /// The finest level, and others that each have about half the triangles of the one before.
    fn coarser(&self) -> Vec<Level> {
        /// A meshlet or two are drawn as fast as anything smaller.
        const FEW: usize = 96;
        let radius = Bounds::around(self.positions.iter().copied()).radius;
        let vertices = Vertices { positions: &self.positions, normals: &self.normals };
        let mut levels = vec![(self.levels[0].clone(), 0.0)];
        while let Some((last, last_error)) = levels.last()
            && last.len() > FEW
        {
            let (triangles, error) = simplify(last, vertices, last.len() / 2);
            let error = last_error + error;
            // Where little goes, the next step would hardly be faster and look worse.
            if triangles.is_empty() || triangles.len() * 5 > last.len() * 4 || error > radius * 0.25 {
                break;
            }
            levels.push((triangles, error));
        }
        levels
    }

    /// The levels that somebody has made. How far each is from the finest is a guess, the same for all surfaces of the model
    /// so that they change together: a hundredth of its radius, and twice as much for each further level.
    fn levels_as_made(&self, radius: f32) -> Vec<Level> {
        let error = |level: usize| if level == 0 { 0.0 } else { radius * 0.01 * (1_u32 << (level - 1).min(16)) as f32 };
        self.levels.iter().enumerate().map(|(level, triangles)| (triangles.clone(), error(level))).collect()
    }

    fn write(&self, levels: &[Level], material: Material, data: &mut Data) -> Mesh {
        let mut whole = Cut::default();
        let mut details = Vec::new();
        for (triangles, error) in levels {
            let ordered = gather(triangles, &self.positions, Meshlet::MOST_VERTICES, Meshlet::MOST_TRIANGLES);
            let level = cut(&ordered, &self.positions);
            let (first_vertex, first_triangle) = (whole.vertices.len() as u32, whole.triangles.len() as u32);
            details.push(DetailLevel {
                first: whole.meshlets.len() as u32,
                count: level.meshlets.len() as u32,
                triangles: level.triangles.len() as u32,
                error: *error,
            });
            whole.meshlets.extend(level.meshlets.into_iter().map(|meshlet| Meshlet {
                first_vertex: meshlet.first_vertex + first_vertex,
                first_triangle: meshlet.first_triangle + first_triangle,
                ..meshlet
            }));
            whole.vertices.extend(level.vertices);
            whole.triangles.extend(level.triangles);
        }
        let vertices = || whole.vertices.iter().map(|vertex| *vertex as usize);
        let positions = data.part();
        vertices().for_each(|vertex| data.floats(self.positions[vertex].to_array()));
        let surfaces = data.part();
        for vertex in vertices() {
            data.words([pack::direction(self.normals[vertex])]);
            data.floats(self.texture_coordinates[vertex].to_array());
        }
        let [meshlets, triangles] = write_groups(&whole, data);
        Mesh {
            node: 0,
            kind: MeshKind::Rigid,
            material,
            bounds: Bounds::around(vertices().map(|vertex| self.positions[vertex])),
            geometry: Geometry {
                vertices: whole.vertices.len() as u32,
                positions,
                surfaces,
                meshlets,
                triangles,
                ..Geometry::default()
            },
            levels: details,
        }
    }
}

#[cfg(test)]
mod tests {
    use ke_formats::gltf::made_up::Squares;

    use super::*;

    #[test]
    fn one_material_is_one_mesh_and_levels_made_by_hand_stay() {
        let nodes = vec![("body", ""), ("lod1", r#""translation":[0,0,-5]"#), ("lamp", r#""translation":[3,0,0]"#)];
        let materials = vec![r#""name":"a""#, r#""name":"a""#, r#""emissiveFactor":[1,0.5,0]"#];
        let (model, _) = convert(&Squares { nodes, materials, pictures: Vec::new() }.file()).expect("a whole file");
        assert_eq!((model.bounds.min, model.bounds.max), (Vec3::new(-1.0, -1.0, 0.0), Vec3::new(4.0, 6.0, 0.0)));
        let counts =
            model.meshes.iter().map(|mesh| mesh.levels.iter().map(|level| level.triangles).collect::<Vec<_>>());
        assert_eq!(counts.collect::<Vec<_>>(), [[2, 0], [0, 2], [2, 0]]);
        assert_eq!(model.meshes[2].material.self_illumination, Vec3::new(1.0, 0.5, 0.0));
        let errors = model.meshes[0].levels.iter().map(|level| level.error).collect::<Vec<_>>();
        assert!(errors[0] == 0.0 && errors[1] > 0.0, "{errors:?}");
    }

    #[test]
    fn a_model_without_levels_gets_some() {
        // A hill of 64 by 64 squares.
        let at = |x: u32, y: u32| Vec3::new(x as f32, y as f32, (x as f32 * 0.1).sin() * (y as f32 * 0.1).cos() * 4.0);
        let corners = (0..65).flat_map(|y| (0..65).map(move |x| (x, y)));
        let positions: Vec<Vec3> = corners.map(|(x, y)| at(x, y)).collect();
        let square = |x: u32, y: u32| {
            let corner = y * 65 + x;
            [[corner, corner + 1, corner + 66], [corner, corner + 66, corner + 65]]
        };
        let surface = Surface {
            normals: vec![Vec3::Z; positions.len()],
            texture_coordinates: vec![Vec2::ZERO; positions.len()],
            levels: vec![(0..64).flat_map(|y| (0..64).flat_map(move |x| square(x, y))).collect()],
            positions,
        };
        let levels = surface.coarser();
        assert!(levels.len() > 4, "{} levels", levels.len());
        for pair in levels.windows(2) {
            assert!(pair[1].0.len() <= pair[0].0.len() / 2 && pair[1].1 >= pair[0].1);
        }
        let mesh = surface.write(&levels, plain(), &mut Data::default());
        assert_eq!(mesh.levels.len(), levels.len());
        let meshlets = mesh.levels.iter().map(|level| level.count).sum::<u32>();
        assert_eq!(mesh.levels.last().map(|level| level.first + level.count), Some(meshlets));
    }
}
