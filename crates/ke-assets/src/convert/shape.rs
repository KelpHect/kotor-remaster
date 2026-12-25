use ke_formats::model::{self, MeshKind};

use crate::{Ground, Shape, ShapePart};

/// Takes the triangles that rays hit from a model.
pub(crate) fn convert(model: &model::Model) -> Shape {
    let parts = model.nodes.iter().enumerate().filter_map(|(node, content)| {
        let mesh = content.mesh()?;
        let ground = match &mesh.kind {
            MeshKind::Skin(_) => return None,
            MeshKind::Walkmesh(boxes) => Some(Box::new(Ground {
                surfaces: mesh.faces.iter().map(|face| face.surface).collect(),
                boxes: boxes.clone(),
                lightmap: mesh.lightmap,
                lightmap_coordinates: mesh.lightmap_coordinates.clone(),
            })),
            MeshKind::Rigid | MeshKind::Dangly(_) | MeshKind::LightsaberBlade => None,
        };
        Some(ShapePart {
            node: node as u32,
            is_drawn: mesh.render && ground.is_none(),
            positions: mesh.positions.clone(),
            triangles: mesh.triangles.clone(),
            ground,
        })
    });
    Shape { parts: parts.collect() }
}
