use ke_formats::model::{self, Dangly, Keys, MeshKind as FileKind, ModelClass, Property, Skin};
use ke_math::{Affine3, Vec2, Vec3};

use super::meshlets::{Cut, cut};
use super::pack::{self, Data};
use crate::{BladeTrail, Bone, Bounds, Caster, CasterFace, DetailLevel, Geometry, Material, Mesh, MeshKind, Model};

/// Turns a model into what is drawn, and the data that goes to the graphics card.
pub(crate) fn convert(model: &model::Model) -> (Model, Vec<u8>) {
    let mut data = Data::default();
    let mut converted = Model::default();
    let mut places: Vec<Affine3> = Vec::with_capacity(model.nodes.len());
    let mut corners = Vec::new();
    let throws_shadows = matches!(model.class, ModelClass::Character | ModelClass::Placeable);
    for (index, node) in model.nodes.iter().enumerate() {
        let own = Affine3::from_rotation_translation(node.orientation, node.position);
        let place = node.parent.map_or(own, |parent| places[parent] * own);
        places.push(place);
        let Some(mesh) = node.mesh() else { continue };
        if throws_shadows {
            converted.casters.extend(caster(index, mesh));
        }
        // The original draws no mesh to walk on (K1 0x00471560) and none without this mark (K1 0x0046ee40).
        if mesh.render && !matches!(mesh.kind, FileKind::Walkmesh(_)) && !mesh.triangles.is_empty() {
            let mesh = convert_mesh(model, index, mesh, &mut data);
            corners.extend(mesh.bounds.corners().map(|corner| place.transform_point3(corner)));
            converted.meshes.push(mesh);
        }
    }
    converted.bounds = Bounds::around(corners.iter().copied());
    (converted, data.0)
}

/// The volume's triangles, for a mesh that throws a shadow. Skins and blades don't: K1 0x00477b90, 0x0043e3a0.
fn caster(node: usize, mesh: &model::Mesh) -> Option<Caster> {
    let throws = (mesh.shadow || mesh.beaming)
        && matches!(mesh.kind, FileKind::Rigid | FileKind::Dangly(_))
        && !mesh.triangles.is_empty();
    let faces = mesh.triangles.iter().zip(&mesh.faces).map(|(vertices, face)| CasterFace {
        vertices: *vertices,
        neighbours: face.neighbours,
        normal: face.normal,
        distance: face.distance,
    });
    throws.then(|| Caster {
        node: node as u32,
        beaming: mesh.beaming,
        positions: mesh.positions.clone(),
        faces: faces.collect(),
    })
}

fn convert_mesh(model: &model::Model, node: usize, mesh: &model::Mesh, data: &mut Data) -> Mesh {
    let triangles: Vec<[u32; 3]> = mesh.triangles.iter().map(|triangle| triangle.map(u32::from)).collect();
    let cut = cut(&triangles, &mesh.positions);
    let geometry = write_geometry(mesh, &cut, data);
    let rest = |property| {
        let node = &model.nodes[node];
        model.rest_tracks(node).find(|track| track.property == property).map(|track| track.keys)
    };
    let alpha = match rest(Property::ALPHA) {
        Some(Keys::Scalars(keys)) => keys[0],
        _ => 1.0,
    };
    let self_illumination = match rest(Property::SELF_ILLUMINATION) {
        Some(Keys::Vectors(keys)) => keys[0],
        _ => Vec3::ZERO,
    };
    Mesh {
        node: node as u32,
        kind: match &mesh.kind {
            FileKind::Skin(skin) => MeshKind::Skin(bones(skin, &mesh.positions)),
            FileKind::Dangly(Dangly { displacement, tightness, period, .. }) => {
                MeshKind::Dangly { displacement: *displacement, tightness: *tightness, period: *period }
            }
            FileKind::LightsaberBlade => MeshKind::LightsaberBlade(Box::new(BladeTrail {
                positions: mesh.positions.clone(),
                texture_coordinates: mesh.texture_coordinates.clone(),
            })),
            FileKind::Rigid | FileKind::Walkmesh(_) => MeshKind::Rigid,
        },
        material: Material {
            texture: mesh.texture,
            lightmap: mesh.lightmap,
            diffuse: mesh.diffuse,
            ambient: mesh.ambient,
            self_illumination,
            alpha,
            transparency_hint: mesh.transparency_hint,
            scroll: mesh.scroll,
            beaming: mesh.beaming,
            rotate_texture: mesh.rotate_texture,
            background: mesh.background,
            dirt: mesh.dirt,
            hidden_in_holograms: mesh.hidden_in_holograms,
            own: None,
        },
        bounds: Bounds::around(cut.vertices.iter().map(|vertex| mesh.positions[*vertex as usize])),
        geometry,
        levels: vec![DetailLevel {
            first: 0,
            count: cut.meshlets.len() as u32,
            triangles: cut.triangles.len() as u32,
            error: 0.0,
        }],
    }
}

fn write_geometry(mesh: &model::Mesh, cut: &Cut, data: &mut Data) -> Geometry {
    let vertices = || cut.vertices.iter().map(|vertex| *vertex as usize);
    let positions = data.part();
    vertices().for_each(|vertex| data.floats(mesh.positions[vertex].to_array()));
    let surfaces = data.part();
    for vertex in vertices() {
        // The original averages normals where meshes meet only in models that it reads as text: K1 0x00438fa0 returns at once
        // for those that 0x004a1030 has marked as compiled.
        data.words([pack::direction(mesh.normals[vertex])]);
        data.floats(mesh.texture_coordinates.get(vertex).copied().unwrap_or(Vec2::ZERO).to_array());
    }
    let has_lightmap = mesh.lightmap.is_some() && !mesh.lightmap_coordinates.is_empty();
    let lightmap = has_lightmap.then(|| {
        let part = data.part();
        vertices().for_each(|vertex| data.floats(mesh.lightmap_coordinates[vertex].to_array()));
        part
    });
    let tangents = (!mesh.tangents.is_empty()).then(|| {
        let part = data.part();
        for frame in vertices().map(|vertex| &mesh.tangents[vertex]) {
            data.words([frame.along_v, frame.against_u, frame.normal].map(pack::direction));
        }
        part
    });
    let mut geometry = Geometry {
        vertices: cut.vertices.len() as u32,
        positions,
        surfaces,
        lightmap,
        tangents,
        ..Geometry::default()
    };
    if let FileKind::Skin(skin) = &mesh.kind {
        geometry.pulls = Some(data.part());
        for vertex in vertices() {
            // A damaged file may lack them. Then the vertices stay with the node of the mesh.
            let weights = skin.weights.get(vertex).copied().unwrap_or_default();
            let joints = skin.joints.get(vertex).copied().unwrap_or_default();
            let [a, b, c, d] = pack::weights(weights).map(u32::from);
            data.words([a | b << 16, c | d << 16, u32::from_le_bytes(joints)]);
        }
    }
    if let FileKind::Dangly(cloth) = &mesh.kind {
        geometry.constraints = Some(data.part());
        vertices().for_each(|vertex| data.floats([cloth.constraints[vertex]]));
    }
    [geometry.meshlets, geometry.triangles] = write_groups(cut, data);
    geometry
}

/// Writes the meshlets and their triangles, and says where they are.
pub(super) fn write_groups(cut: &Cut, data: &mut Data) -> [u32; 2] {
    let meshlets = data.part();
    cut.meshlets.iter().for_each(|meshlet| data.0.extend(meshlet.to_bytes()));
    let triangles = data.part();
    cut.triangles.iter().for_each(|[a, b, c]| data.words([u32::from_le_bytes([*a, *b, *c, 0])]));
    [meshlets, triangles]
}

fn bones(skin: &Skin, positions: &[Vec3]) -> Vec<Bone> {
    let convert = |(number, bone): (usize, &model::SkinBone)| {
        let pulled = positions.iter().zip(&skin.weights).zip(&skin.joints).filter(move |((_, weights), joints)| {
            weights.iter().zip(*joints).any(|(weight, joint)| *weight > 0.0 && usize::from(*joint) == number)
        });
        Bone {
            node: bone.node as u32,
            rotation: bone.rotation,
            translation: bone.translation,
            bounds: Bounds::around(pulled.map(|((at, _), _)| bone.rotation * *at + bone.translation)),
        }
    };
    skin.bones.iter().enumerate().map(convert).collect()
}
