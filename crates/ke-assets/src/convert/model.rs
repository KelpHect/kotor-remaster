use ke_formats::model::{self, Dangly, Keys, MeshKind as FileKind, ModelClass, Property, Skin};
use ke_math::{Affine3, Vec2, Vec3};

use super::meshlets::{Cut, cut};
use super::pack::{self, Data};
use crate::{
    BladeTrail, Bone, Bounds, Caster, CasterFace, DetailLevel, Geometry, Material, Mesh, MeshKind, Model, Node,
    NodeKind,
};

/// Turns a model into what is drawn, and the data that goes to the graphics card.
pub(crate) fn convert(model: model::Model) -> (Model, Vec<u8>) {
    let mut data = Data::default();
    let mut meshes = Vec::new();
    let mut casters = Vec::new();
    let mut nodes = Vec::with_capacity(model.nodes.len());
    let mut places: Vec<Affine3> = Vec::with_capacity(model.nodes.len());
    let mut corners = Vec::new();
    let throws_shadows = matches!(model.class, ModelClass::Character | ModelClass::Placeable);
    for (index, node) in model.nodes.iter().enumerate() {
        let own = Affine3::from_rotation_translation(node.orientation, node.position);
        let place = node.parent.map_or(own, |parent| places[parent] * own);
        places.push(place);
        let kind = match &node.kind {
            model::NodeKind::Dummy => NodeKind::Dummy,
            model::NodeKind::Camera => NodeKind::Camera,
            model::NodeKind::Light(light) => NodeKind::Light(light.clone()),
            model::NodeKind::Emitter(emitter) => NodeKind::Emitter(emitter.clone()),
            model::NodeKind::Reference(reference) => NodeKind::Reference(reference.clone()),
            model::NodeKind::Mesh(mesh) => {
                if throws_shadows && let Some(caster) = caster(index, mesh) {
                    casters.push(caster);
                }
                // The original draws no mesh to walk on (K1 0x00471560) and none without this mark (K1 0x0046ee40).
                let is_drawn = mesh.render && !matches!(mesh.kind, FileKind::Walkmesh(_)) && !mesh.triangles.is_empty();
                if is_drawn {
                    let mesh = convert_mesh(&model, index, mesh, &mut data);
                    corners.extend(mesh.bounds.corners().map(|corner| place.transform_point3(corner)));
                    meshes.push(mesh);
                    NodeKind::Mesh(meshes.len() as u32 - 1)
                } else {
                    NodeKind::Hidden
                }
            }
        };
        nodes.push(Node {
            name: node.name.clone(),
            part: node.part,
            parent: node.parent.map(|parent| parent as u32),
            position: node.position,
            orientation: node.orientation,
            kind,
            rest: node.tracks,
        });
    }
    let converted = Model {
        game: model.game,
        class: model.class,
        subclass: model.subclass,
        fog: model.fog,
        supermodel: model.supermodel,
        animation_scale: model.animation_scale,
        animation_root: model.animation_root as u32,
        has_clips: !model.animations.is_empty(),
        name: model.name,
        nodes,
        meshes,
        casters,
        rest: model.rest,
        bounds: Bounds::around(corners.iter().copied()),
    };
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
    let cut = cut(&mesh.triangles, &mesh.positions);
    let lightmap_frame = lightmap_frame(mesh);
    let geometry = write_geometry(mesh, &cut, lightmap_frame, data);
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
            lightmap_frame,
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
        },
        bounds: Bounds::around(cut.vertices.iter().map(|vertex| mesh.positions[usize::from(*vertex)])),
        geometry,
        levels: vec![DetailLevel {
            first: 0,
            count: cut.meshlets.len() as u32,
            triangles: cut.triangles.len() as u32,
            error: 0.0,
        }],
    }
}

/// The smallest lightmap coordinates and how far they reach.
fn lightmap_frame(mesh: &model::Mesh) -> [Vec2; 2] {
    let used = mesh.lightmap.is_some().then_some(&mesh.lightmap_coordinates);
    let mut used = used.into_iter().flatten().filter(|at| at.is_finite());
    let Some(first) = used.next() else { return [Vec2::ZERO; 2] };
    let (min, max) = used.fold((*first, *first), |(min, max), at| (min.min(*at), max.max(*at)));
    [min, max - min]
}

fn write_geometry(mesh: &model::Mesh, cut: &Cut, [low, reach]: [Vec2; 2], data: &mut Data) -> Geometry {
    let vertices = || cut.vertices.iter().map(|vertex| usize::from(*vertex));
    let positions = data.part();
    for vertex in vertices() {
        data.floats(mesh.positions[vertex].to_array());
    }
    let surfaces = data.part();
    for vertex in vertices() {
        data.words([pack::direction(mesh.normals[vertex])]);
        data.floats(mesh.texture_coordinates.get(vertex).copied().unwrap_or(Vec2::ZERO).to_array());
        let on_lightmap = mesh.lightmap_coordinates.get(vertex).map_or(Vec2::ZERO, |at| *at - low);
        let part = |at: f32, reach: f32| if reach > 0.0 { (at / reach * 65_535.0).round() as u16 } else { 0 };
        data.words([u32::from(part(on_lightmap.x, reach.x)) | u32::from(part(on_lightmap.y, reach.y)) << 16]);
    }
    let tangents = (!mesh.tangents.is_empty()).then(|| data.part());
    for frame in vertices().filter_map(|vertex| mesh.tangents.get(vertex)) {
        data.words([frame.along_v, frame.against_u, frame.normal].map(pack::direction));
    }
    let pulls = if let FileKind::Skin(skin) = &mesh.kind {
        let part = data.part();
        for vertex in vertices() {
            // A damaged file may lack them. Then the vertices stay with the node of the mesh.
            let weights = skin.weights.get(vertex).copied().unwrap_or_default();
            let joints = skin.joints.get(vertex).copied().unwrap_or_default();
            let [a, b, c, d] = pack::weights(weights).map(u32::from);
            data.words([a | b << 16, c | d << 16, u32::from_le_bytes(joints)]);
        }
        Some(part)
    } else {
        None
    };
    let constraints = if let FileKind::Dangly(cloth) = &mesh.kind {
        let part = data.part();
        vertices().for_each(|vertex| data.floats([cloth.constraints[vertex]]));
        Some(part)
    } else {
        None
    };
    let meshlets = data.part();
    cut.meshlets.iter().for_each(|meshlet| data.0.extend(meshlet.to_bytes()));
    let triangles = data.part();
    cut.triangles.iter().for_each(|[a, b, c]| data.words([u32::from_le_bytes([*a, *b, *c, 0])]));
    Geometry {
        vertices: cut.vertices.len() as u32,
        positions,
        surfaces,
        tangents,
        pulls,
        constraints,
        meshlets,
        triangles,
    }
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
