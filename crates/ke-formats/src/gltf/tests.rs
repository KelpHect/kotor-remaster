use super::made_up::{Squares, glb, png};
use super::*;
use crate::damage::damage;
use crate::texture::Texture;

fn square(node: (&'static str, &'static str), material: &'static str) -> Vec<u8> {
    Squares { nodes: vec![node], materials: vec![material], pictures: vec![png(2, 1, |x, _| [x as u8, 1, 2, 3]); 2] }
        .file()
}

fn read(file: &[u8]) -> Gltf {
    Gltf::read(file).unwrap_or_else(|error| panic!("{error}"))
}

fn near(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < 1e-5
}

#[test]
fn a_model_stands_as_it_stood_in_blender() {
    // One metre up and two to the front, in the axes of the file.
    let gltf = read(&square(("a", r#""translation": [0, 1, -2]"#), ""));
    let mesh = &gltf.meshes[0];
    assert_eq!(mesh.positions[0], Vec3::new(-1.0, 1.0, 1.0));
    assert_eq!(mesh.positions[2], Vec3::new(1.0, 3.0, 1.0));
    assert_eq!((mesh.normals[0], mesh.texture_coordinates[2]), (Vec3::Z, Vec2::new(1.0, 0.0)));
    let [a, b, c] = mesh.triangles[0].map(|corner| mesh.positions[corner as usize]);
    assert!((b - a).cross(c - a).z > 0.0, "it is seen from above");
}

#[test]
fn nodes_turn_enlarge_and_mirror() {
    // A quarter turn to the left, seen from above.
    let turn = r#""rotation": [0, 0.70710678, 0, 0.70710678], "scale": [2, 1, 1]"#;
    let turned = read(&square(("a", turn), "")).meshes.remove(0);
    assert!(near(turned.positions[1], Vec3::new(1.0, 2.0, 0.0)), "{:?}", turned.positions);
    let mirror = r#""matrix": [-1,0,0,0, 0,1,0,0, 0,0,1,0, 5,0,0,1]"#;
    let mirrored = read(&square(("a", mirror), "")).meshes.remove(0);
    assert!(near(mirrored.positions[0], Vec3::new(6.0, -1.0, 0.0)), "{:?}", mirrored.positions);
    let [a, b, c] = mirrored.triangles[0].map(|corner| mirrored.positions[corner as usize]);
    assert!((b - a).cross(c - a).z > 0.0 && near(mirrored.normals[0], Vec3::Z), "the front stays in front");
}

#[test]
fn a_root_node_says_the_level_of_detail() {
    let nodes = vec![("lod0", ""), ("lod2", ""), ("lodge", "")];
    let levels: Vec<u32> =
        read(&Squares { nodes, ..Squares::default() }.file()).meshes.iter().map(|mesh| mesh.level).collect();
    assert_eq!(levels, [0, 2, 0]);
}

#[test]
fn a_material_says_what_a_surface_is() {
    let text = r#""name": "leaf", "alphaMode": "MASK", "alphaCutoff": 0.3, "doubleSided": true, "extras": {"kind": "leaves"},
        "pbrMetallicRoughness": {"baseColorFactor": [1, 0.5, 0, 1], "baseColorTexture": {"index": 0}, "roughnessFactor": 0.7,
            "metallicFactor": 0, "metallicRoughnessTexture": {"index": 1}},
        "occlusionTexture": {"index": 1}, "normalTexture": {"index": 1}, "emissiveFactor": [1, 1, 0.5],
        "extensions": {"KHR_materials_emissive_strength": {"emissiveStrength": 4}}"#;
    let file = square(("a", ""), text);
    let expected = GltfMaterial {
        name: "leaf".to_owned(),
        kind: Some("leaves".to_owned()),
        color: Vec4::new(1.0, 0.5, 0.0, 1.0),
        color_picture: Some(0),
        roughness: 0.7,
        metalness: 0.0,
        matter_picture: Some(1),
        has_occlusion: true,
        normal_picture: Some(1),
        glow: Vec3::new(4.0, 4.0, 2.0),
        glow_picture: None,
        alpha: GltfAlpha::Holes(0.3),
        two_sided: true,
    };
    assert_eq!(read(&file).materials, [expected]);
    let picture = Gltf::picture(&file, 1).and_then(Texture::read_png).expect("a whole picture");
    assert_eq!((picture.width, picture.height, &picture.data[..]), (2, 1, &[0, 1, 2, 3, 1, 1, 2, 3][..]));
    assert!(Gltf::picture(&file, 2).is_err());
}

#[test]
fn a_file_says_what_is_wrong_with_it() {
    let complaint = |file: &[u8]| Gltf::read(file).expect_err("it is wrong").to_string();
    let with = |json: &str| complaint(&glb(json, &[]));
    assert!(with(r#"{"extensionsRequired": ["KHR_draco_mesh_compression"]}"#).contains("KHR_draco_mesh_compression"));
    assert!(with("{}").contains("scenes"));
    let loops = r#"{"scenes": [{"nodes": [0]}], "nodes": [{"children": [1]}, {"children": [0]}]}"#;
    assert!(with(loops).contains("hangs on two others"));
    let primitive =
        r#"{"scenes": [{"nodes": [0]}], "nodes": [{"name": "lid", "mesh": 0}], "meshes": [{"primitives": [{}]}]}"#;
    assert!(with(primitive).contains("node `lid`: its vertices have no POSITION"));
    let two = r#""name": "m", "occlusionTexture": {"index": 0},
        "pbrMetallicRoughness": {"metallicRoughnessTexture": {"index": 1}}"#;
    assert!(complaint(&square(("a", ""), two)).contains("material `m`: occlusion"));
    assert!(complaint(b"glTF\x01\0\0\0").contains("version 1"));
    assert!(complaint(b"Kaydara FBX").contains("binary glTF"));
}

#[test]
fn a_damaged_file_does_no_harm() {
    let file = square(("lod1", r#""rotation": [0, 0, 0, 1]"#), r#""normalTexture": {"index": 0}"#);
    damage(&file, |bytes| {
        let gltf = Gltf::read(bytes).ok()?;
        Some(gltf.meshes.iter().map(|mesh| mesh.positions.len() * 32 + mesh.triangles.len() * 12).sum())
    });
    damage(&png(5, 3, |x, y| [x as u8, y as u8, 7, 255]), |bytes| Some(Texture::read_png(bytes).ok()?.data.len()));
}
