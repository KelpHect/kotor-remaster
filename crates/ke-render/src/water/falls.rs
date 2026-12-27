use std::collections::HashMap;

use ke_gpu::{
    BlendMode, Buffer, BufferDesc, DepthTest, Device, MemoryKind, MeshDesc, Pipeline, SamplerIndex, ViewIndex,
    shader_data,
};
use ke_graph::{Contents, Frame};
use ke_math::{Vec2, Vec3};

use super::content::{Fall, Liquid};
use super::mirrors::Mirrored;
use super::scenery::{Part, Scenery};
use super::{AreaWater, MeshName};
use crate::RenderError;
use crate::remaster::{Behind, LightConstants, Stage, Targets, ViewConstants};
use crate::rows::{Row, rows};
use crate::shaders::water::{FALL_MS, FALL_PS};

/// Draws water that falls: sheets and threads that run down the meshes of the original.
#[derive(Debug)]
pub(super) struct Falls(Pipeline);

/// A fall on the graphics card.
#[derive(Debug)]
pub(super) struct CardFall {
    corners: Buffer,
    triangles: u32,
    density: f32,
    foam: Vec3,
    /// See [`Body::room_light`](super::Body::room_light).
    pub(super) room_light: Option<Vec3>,
    pub(super) middle: Vec3,
    radius: f32,
}

rows! {
    /// `Corner` in fall.ms.hlsl.
    struct Corner {
        place: Vec3,
        /// How far it is along the edge over which the water comes, in metres.
        across: f32,
        normal: Vec3,
        /// How long the water needs from the edge to here, in seconds.
        falls_for: f32,
        /// How far below the edge it is, in metres.
        drop: f32,
    }
}

shader_data! {
    struct FallConstants {
        view: ViewConstants,
        light: LightConstants,
        foam: Vec3,
        density: f32,
        room_light: Vec3,
        is_open: f32,
        seconds: f32,
        sky: ViewIndex,
        behind_depth: ViewIndex,
        ends: SamplerIndex,
    }

    struct Push { corners: ViewIndex, triangles: u32 }
}

/// How many triangles a mesh shader group draws. The same in fall.ms.hlsl.
const GROUP: u32 = 42;

/// How fast the water comes over the edge, in metres per second.
const START: f32 = 0.7;

/// Water that runs down a wall gets no faster than this, and water that falls freely no faster than that.
const FASTEST: [f32; 2] = [2.5, 14.0];

/// A fall this high, in metres, comes off its wall.
const FREE: f32 = 3.0;

impl Falls {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        Ok(Self(device.create_mesh_pipeline(&MeshDesc {
            name: "water: falls",
            amplification: None,
            mesh: &FALL_MS,
            pixel: Some(&FALL_PS),
            colors: &[Targets::PICTURE, Targets::MASK],
            depth_format: Some(Targets::DEPTH),
            depth: DepthTest::ReadOnly,
            blend: BlendMode::Premultiplied,
            two_sided: true,
        })?))
    }

    /// Adds the pass that draws all falls, the farthest first.
    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        stage: &Stage<'_, 'f>,
        falls: &[CardFall],
        behind: &Behind<'f>,
        mirrored: &Mirrored<'f>,
        (seconds, ends): (f32, SamplerIndex),
    ) {
        let eye = stage.view.eye();
        let mut sorted: Vec<&CardFall> = falls.iter().filter(|fall| fall.is_in_view(stage)).collect();
        sorted.sort_by(|a, b| b.middle.distance_squared(eye).total_cmp(&a.middle.distance_squared(eye)));
        for fall in sorted {
            let corners = frame.import_buffer("water: corners of a fall", &fall.corners);
            let mut pass = frame.pass("water: falls");
            let push = Push { corners: pass.read(corners), triangles: fall.triangles };
            let constants = FallConstants {
                view: stage.view.constants(),
                light: stage.light.read_in(&mut pass),
                foam: fall.foam,
                density: fall.density,
                room_light: fall.room_light.unwrap_or(Vec3::ZERO),
                is_open: if fall.room_light.is_none() { 1.0 } else { 0.0 },
                seconds,
                sky: mirrored.sky.map_or(ViewIndex::NONE, |sky| pass.read(sky)),
                behind_depth: pass.read(behind.depth),
                ends,
            };
            pass.constants(&constants);
            pass.color(stage.targets.picture, Contents::Keep);
            pass.color(stage.targets.mask, Contents::Keep);
            pass.test_depth(stage.targets.depth);
            let pipeline = self.0.clone();
            pass.record(move |commands| {
                commands.pipeline(&pipeline);
                commands.push(&push);
                commands.dispatch_mesh([push.triangles.div_ceil(GROUP), 1, 1]);
            });
        }
    }
}

/// The meshes of a fall that no body has: what runs down in the bed of a stream is drawn with the stream.
pub(super) fn meshes_of<'a>(water: &'a AreaWater, fall: &'a Fall) -> impl Iterator<Item = &'a MeshName> {
    fall.meshes.iter().filter(|mesh| !water.bodies.iter().any(|body| body.meshes.contains(mesh)))
}

impl CardFall {
    /// `None` when all its meshes belong to bodies, or are missing.
    pub(super) fn new(
        device: &Device,
        scenery: &Scenery,
        water: &AreaWater,
        fall: &Fall,
        liquid: &Liquid,
    ) -> Result<Option<Self>, RenderError> {
        let named = |part: &&Part| meshes_of(water, fall).any(|name| name.is(part.name.model, &part.name.node));
        let corners: Vec<Corner> = scenery.parts.iter().filter(named).flat_map(corners).collect();
        if corners.is_empty() {
            return Ok(None);
        }
        let bytes = super::bytes(&corners);
        let desc = BufferDesc {
            name: "water: corners of a fall",
            size: bytes.len() as u64,
            memory: MemoryKind::Upload,
            shader_writes: false,
        };
        let buffer = device.create_buffer(&desc)?;
        buffer.write_at(0, &bytes);
        buffer.set_rest(ke_gpu::Rest { filled: true, ..buffer.rest() });
        let middle = corners.iter().map(|corner| corner.place).sum::<Vec3>() / corners.len() as f32;
        Ok(Some(Self {
            radius: corners.iter().map(|corner| corner.place.distance(middle)).fold(0.0, f32::max),
            middle,
            corners: buffer,
            triangles: corners.len() as u32 / 3,
            density: fall.density,
            foam: liquid.foam,
            room_light: None,
        }))
    }
}

impl CardFall {
    pub(super) fn is_in_view(&self, stage: &Stage<'_, '_>) -> bool {
        stage.view.planes().iter().all(|plane| plane.dot(self.middle.extend(1.0)) > -self.radius)
    }
}

/// The triangles of a mesh, corner by corner.
fn corners(part: &Part) -> Vec<Corner> {
    let key = |place: Vec3| (place * 100.0).to_array().map(|part| part.round() as i32);
    let mut normals: HashMap<[i32; 3], Vec3> = HashMap::new();
    for [a, b, c] in &part.triangles {
        let normal = (*b - *a).cross(*c - *a);
        [a, b, c].into_iter().for_each(|corner| *normals.entry(key(*corner)).or_default() += normal);
    }
    let all = || part.triangles.iter().flatten();
    let top = all().map(|corner| corner.z).fold(f32::MIN, f32::max);
    let height = top - all().map(|corner| corner.z).fold(f32::MAX, f32::min);
    let fastest = FASTEST[usize::from(height > FREE)];

    // The texture runs down with the water, so its other axis goes along the edge.
    let edge = if part.scroll == Vec2::ZERO { Vec2::X } else { part.scroll.normalize().perp() };
    let mut metres = (0.0, 0.0);
    for ([a, b, c], places) in part.triangles.iter().zip(&part.coordinates) {
        let [u, v, w] = places.map(|place| place.dot(edge));
        let longest = [(*b - *a, v - u), (*c - *a, w - u), (*c - *b, w - v)];
        let level = longest.into_iter().map(|(way, on_texture)| (way.truncate().length(), on_texture.abs()));
        metres = level.fold(metres, |(way, texture), (more, on_texture)| (way + more, texture + on_texture));
    }
    let metres = metres.0 / metres.1.max(1e-3);

    let mut corners = Vec::with_capacity(part.triangles.len() * 3);
    for (triangle, places) in part.triangles.iter().zip(&part.coordinates) {
        for (place, on_texture) in triangle.iter().zip(places) {
            let drop = top - place.z;
            corners.push(Corner {
                place: *place,
                across: on_texture.dot(edge) * metres,
                normal: normals[&key(*place)].normalize_or_zero(),
                falls_for: time_of_fall(drop, fastest),
                drop,
            });
        }
    }
    corners
}

/// How long water needs that comes over an edge and falls this deep.
fn time_of_fall(drop: f32, fastest: f32) -> f32 {
    const GRAVITY: f32 = 9.81;
    let until_fastest = (fastest * fastest - START * START) / (2.0 * GRAVITY);
    let speed = (START * START + 2.0 * GRAVITY * drop.min(until_fastest)).sqrt();
    (speed - START) / GRAVITY + (drop - until_fastest).max(0.0) / fastest
}

const _: () = assert!(Corner::SIZE == 36);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_falls_faster_until_the_air_holds_it() {
        assert_eq!(time_of_fall(0.0, 14.0), 0.0);
        // From standing still a metre takes 0.45 s; this water already moves.
        assert!((time_of_fall(1.0, 14.0) - 0.386).abs() < 0.002, "{}", time_of_fall(1.0, 14.0));
        let speed = |drop: f32, fastest: f32| 0.01 / (time_of_fall(drop + 0.01, fastest) - time_of_fall(drop, fastest));
        assert!((speed(30.0, 14.0) - 14.0).abs() < 0.1 && (speed(2.0, 2.5) - 2.5).abs() < 0.05);
        assert!(speed(0.05, 2.5) < 1.5);
    }
}
