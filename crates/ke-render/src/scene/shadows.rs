use ke_formats::model::ModelClass;
use ke_gpu::ViewIndex;
use ke_math::{Vec3, Vec4};

use super::Scene;
use crate::rows::rows;

/// The shadows in a frame: volumes of darkness that begin at triangles which a lamp shines on.
#[derive(Clone, Debug)]
pub(crate) struct Shadows {
    /// What throws them, and how many triangles each has.
    pub(crate) casters: Vec<(CasterRow, u32)>,
    /// Where they start from, and how far they reach.
    pub(crate) lamp: Vec3,
    pub(crate) reach: f32,
    /// The height at which they end.
    pub(crate) bottom: f32,
    /// They are seen in a circle on the ground: its middle, its radius, and how dark they are there. At the edge nothing is
    /// left of them.
    pub(crate) middle: Vec3,
    pub(crate) radius: f32,
    pub(crate) darkness: f32,
}

rows! {
    /// Triangles that throw a shadow: `Caster` in `shadows/volume.ms.hlsl`.
    pub(crate) struct CasterRow {
        /// From the space of its node to the world.
        world: [Vec4; 3],
        /// Where the lamp is in that space.
        lamp: Vec3,
        /// The buffer of its model, and where the vertices and the triangles lie in there.
        geometry: ViewIndex,
        positions: u32,
        faces: u32,
    }
}

impl Scene {
    /// What throws shadows, and where they are seen, if there are any.
    pub(crate) fn shadows(&self) -> Option<Shadows> {
        /// Things farther away than this from the one whom the picture is about throw none (K1 0x0078e3c8).
        const FARTHEST: f32 = 35.0;
        /// The lamp has to be higher than that one by this much (K1 0x00451a50).
        const HEIGHT: f32 = 1.75;
        /// The largest circle in which they are seen (K1 0x00450730).
        const WIDEST: f32 = 50.0;
        /// Lamps with a larger radius throw none on what is lower than `SEA` (K1 0x0044ff50).
        const LAMP_OF_THE_SKY: f32 = 1000.0;
        const SEA: f32 = -0.1;

        let focus = self.focus;
        let (lamp, strength) = self.shadow.lamp(&self.stock.lamps)?;
        let shadow = lamp.shadow.filter(|_| focus.z + HEIGHT < lamp.position.z)?;
        let above = lamp.position + Vec3::Z * shadow.lift;
        let mut casters = Vec::new();
        for figure in self.visible_figures() {
            let at = figure.place().translation;
            // The original asks each head and weapon for its own class (K1 0x00450550).
            let throws = matches!(figure.class(), ModelClass::Character | ModelClass::Placeable)
                && at.distance(focus) <= FARTHEST
                && at.distance(lamp.position) < shadow.reach;
            let Some(body) = figure.body().filter(|_| throws) else { continue };
            let model = body.model();
            casters.extend(model.asset.casters.iter().zip(&model.casters).map(|(caster, [positions, faces])| {
                let place = figure.place() * body.nodes()[caster.node as usize];
                let row = CasterRow {
                    world: place.to_rows().map(Vec4::from_array),
                    lamp: place.inverse().transform_point3(above),
                    geometry: model.geometry(),
                    positions: *positions,
                    faces: *faces,
                };
                (row, caster.faces.len() as u32)
            }));
        }
        // Nothing is seen below the area, and long volumes only cost time.
        let bottom = self.area.lowest().min(focus.z) - 0.5;
        let (middle, radius) = if shadow.reach > WIDEST {
            (focus, WIDEST)
        } else {
            let height = lamp.position.z - focus.z;
            let radius = (shadow.reach * shadow.reach - height * height).max(0.0).sqrt();
            (lamp.position.truncate().extend(focus.z), radius)
        };
        (!casters.is_empty()).then_some(Shadows {
            casters,
            lamp: above,
            reach: shadow.reach,
            bottom: if lamp.radius > LAMP_OF_THE_SKY { bottom.max(SEA) } else { bottom },
            middle,
            radius,
            // In whole steps of a byte, as the original's colour has them.
            darkness: (strength * 0.5 * 255.0).floor() / 255.0,
        })
    }
}
