//! What is shown in the place of an asset that is missing or broken. It can't be taken for content.

use ke_formats::model::{self, Face, MeshKind, ModelClass, NodeKind, TrackSpan, Tracks};
use ke_formats::texture::{Arrangement, PixelFormat};
use ke_formats::{Game, Txi, texture};
use ke_math::{Quat, Vec2, Vec3};

use crate::{Model, Texture, convert};

/// Squares of magenta and black.
pub(crate) fn texture() -> (Texture, Vec<u8>) {
    const SIDE: u32 = 64;
    let color = |x: u32, y: u32| if (x / 8 + y / 8).is_multiple_of(2) { [255, 0, 255, 255] } else { [0, 0, 0, 255] };
    let pixels = (0..SIDE).flat_map(|y| (0..SIDE).flat_map(move |x| color(x, y)));
    let picture = texture::Texture {
        format: PixelFormat::Rgba8,
        width: SIDE,
        height: SIDE,
        arrangement: Arrangement::Single,
        levels: 1,
        data: pixels.collect(),
        alpha_mean: 1.0,
        settings: None,
    };
    convert::texture(picture, Txi::default()).expect("a square of 64 pixels has all levels")
}

/// A magenta cube of half a metre that stands on the ground.
pub(crate) fn model() -> (Model, Vec<u8>) {
    const MAGENTA: Vec3 = Vec3::new(1.0, 0.0, 1.0);
    let mut mesh = model::Mesh {
        kind: MeshKind::Rigid,
        positions: Vec::new(),
        normals: Vec::new(),
        texture_coordinates: Vec::new(),
        lightmap_coordinates: Vec::new(),
        tangents: Vec::new(),
        triangles: Vec::new(),
        faces: Vec::new(),
        min: Vec3::ZERO,
        max: Vec3::ZERO,
        texture: None,
        lightmap: None,
        diffuse: MAGENTA,
        ambient: MAGENTA,
        transparency_hint: 0,
        scroll: None,
        render: true,
        shadow: false,
        beaming: false,
        rotate_texture: false,
        background: false,
        dirt: None,
        hidden_in_holograms: false,
    };
    for normal in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z] {
        let right = normal.any_orthonormal_vector();
        let up = normal.cross(right);
        let first = mesh.positions.len() as u16;
        for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
            let corner = normal * 0.5 + right * (x - 0.5) + up * (y - 0.5);
            mesh.positions.push((corner + Vec3::Z * 0.5) * 0.5);
            mesh.normals.push(normal);
            mesh.texture_coordinates.push(Vec2::new(x, y));
        }
        for triangle in [[first, first + 1, first + 2], [first, first + 2, first + 3]] {
            mesh.triangles.push(triangle);
            mesh.faces.push(Face { normal, distance: 0.0, surface: 0, neighbours: [None; 3] });
        }
    }
    convert::model(model::Model {
        game: Game::K1,
        name: "stand-in".into(),
        supermodel: None,
        animation_scale: 1.0,
        class: ModelClass::Other,
        subclass: 0,
        fog: true,
        nodes: vec![model::Node {
            name: "stand-in".into(),
            part: 0,
            parent: None,
            position: Vec3::ZERO,
            orientation: Quat::IDENTITY,
            kind: NodeKind::Mesh(Box::new(mesh)),
            tracks: TrackSpan::default(),
        }],
        animation_root: 0,
        animations: Vec::new(),
        rest: Tracks::default(),
    })
}
