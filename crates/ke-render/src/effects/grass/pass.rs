use ke_formats::ResRef;
use ke_gpu::{
    BlendMode, DepthTest, Device, Format, MeshDesc, Pipeline, SamplerIndex, Shader, UploadSlice, ViewIndex, shader_data,
};
use ke_graph::{Contents, Frame};
use ke_math::{Vec3, Vec4};

use super::{FAR, Grass, Lightmaps, Sway, strength};
use crate::RenderError;
use crate::effects::Onto;
use crate::rows::{Copies, Row, rows};
use crate::scene::FigureId;
use crate::shaders::effects::grass::BLADES_MS;

/// Draws the grass around the camera onto the targets of a look.
#[derive(Debug)]
pub(crate) struct GrassPass(Pipeline);

shader_data! {
    /// `Push` in `blades.hlsli`.
    struct Push {
        /// The buffer with everything that changes from frame to frame, and where the first row lies in it.
        data: ViewIndex,
        first: u32,
    }
}

rows! {
    /// `Grass` in `blades.hlsli`. The numbers of rows are places in the same buffer, in bytes.
    struct GrassRow {
        chances: Vec4,
        light: Vec3,
        size: f32,
        texture: ViewIndex,
        texture_sampler: SamplerIndex,
        faces: ViewIndex,
        gusts: u32,
        gust_count: u32,
        patches: u32,
        groups: u32,
    }

    /// `Gust`.
    struct GustRow {
        position: Vec3,
        radius: f32,
        strength: f32,
        strength_before: f32,
    }

    /// `Patch`.
    struct PatchRow {
        middle: Vec3,
        radius: f32,
        lightmap: ViewIndex,
        lightmap_sampler: SamplerIndex,
        strength: f32,
        grown: f32,
        tops: [Vec4; 8],
        tops_before: [Vec4; 8],
        grown_before: f32,
    }

    /// The blades that one mesh shader group makes: `Group`.
    struct GroupRow {
        face: u32,
        patch: u32,
        first_blade: u32,
        blades: u32,
    }
}

/// How many blades a mesh shader group makes: `GROUP_BLADES` in `blades.hlsli`.
const GROUP_BLADES: u32 = 64;

/// The most groups that one dispatch may have.
const MOST_GROUPS: usize = 65_535;

/// A texture as shaders find it.
pub(crate) type Seen = (ViewIndex, SamplerIndex);

/// What the grass has to know about a frame.
pub(crate) struct GrassShow<'a> {
    /// Whether a room isn't hidden.
    pub(crate) shows: &'a dyn Fn(FigureId) -> bool,
    /// The textures that are loaded.
    pub(crate) texture: &'a dyn Fn(ResRef) -> Option<Seen>,
}

impl GrassPass {
    /// `pixel` fills targets of these formats, with this many samples in each pixel.
    pub(crate) fn new(
        device: &Device,
        pixel: &Shader,
        targets: &[Format],
        depth: Format,
        blend: BlendMode,
        samples: u8,
    ) -> Result<Self, RenderError> {
        let desc = MeshDesc {
            name: "grass",
            amplification: None,
            mesh: &BLADES_MS,
            pixel: Some(pixel),
            colors: targets,
            depth_format: Some(depth),
            depth: DepthTest::Write,
            blend,
            two_sided: true,
        };
        Ok(Self(device.create_multisampled_pipeline(&desc, samples)?))
    }

    /// Draws the patches around the camera, in the order of their rooms. Those whose textures aren't loaded yet are left out.
    pub(crate) fn add<'f>(
        &self,
        device: &Device,
        frame: &mut Frame<'f>,
        onto: &Onto<'_, 'f>,
        grass: &mut Grass,
        show: &GrassShow<'_>,
    ) -> Result<(), RenderError> {
        let mut copies = Copies::default();
        let faces = grass.faces.send(device, frame, &mut copies)?;
        copies.add_pass(frame);
        let Some((data, groups)) = lay_out(frame, onto.camera.eye, grass, show)? else { return Ok(()) };
        let pipeline = self.0.clone();
        let push = Push { data: data.buffer().read_view(), first: data.offset() as u32 };
        let mut pass = frame.pass("grass");
        pass.read(faces);
        onto.begin(&mut pass);
        pass.depth(onto.depth, Contents::Keep);
        pass.record(move |commands| {
            commands.pipeline(&pipeline);
            commands.push(&push);
            commands.dispatch_mesh([groups, 1, 1]);
        });
        Ok(())
    }
}

/// Writes what the shaders need for a frame, and says how many groups there are. Nothing when no grass can be seen.
fn lay_out(
    frame: &Frame<'_>,
    eye: Vec3,
    grass: &Grass,
    show: &GrassShow<'_>,
) -> Result<Option<(UploadSlice, u32)>, RenderError> {
    let Some((texture, texture_sampler)) = (show.texture)(grass.kind.texture) else { return Ok(None) };
    let names = grass.patches.iter().filter_map(|patch| patch.lightmap);
    let lightmaps: Lightmaps<Option<Seen>> = names.map(|name| (name, None)).collect();
    let lightmaps: Lightmaps<Option<Seen>> = lightmaps.into_keys().map(|name| (name, (show.texture)(name))).collect();
    let (mut patches, mut groups): (Vec<PatchRow>, Vec<GroupRow>) = (Vec::new(), Vec::new());
    for patch in &grass.patches {
        let distance = patch.middle.distance_squared(eye);
        if distance >= FAR * FAR || !(show.shows)(patch.room) {
            continue;
        }
        let (lightmap, lightmap_sampler) = match patch.lightmap.map(|name| lightmaps[&name]) {
            Some(Some(lightmap)) => lightmap,
            // It isn't there yet.
            Some(None) => continue,
            None => (ViewIndex::NONE, texture_sampler),
        };
        let row = patches.len() as u32;
        patches.push(PatchRow {
            middle: patch.middle,
            // Blades are at most a fifth higher than wide, and lean out of the box.
            radius: patch.radius + 3.0 * grass.kind.size,
            lightmap,
            lightmap_sampler,
            strength: strength(distance, patch.lightmap.is_some()),
            grown: patch.shown.grown,
            tops: in_pairs(&patch.shown),
            tops_before: in_pairs(&patch.shown_before),
            grown_before: patch.shown_before.grown,
        });
        for (face, blades) in patch.faces.clone().zip(&patch.blades) {
            groups.extend((0..*blades).step_by(GROUP_BLADES as usize).map(|first_blade| GroupRow {
                face,
                patch: row,
                first_blade,
                blades: (blades - first_blade).min(GROUP_BLADES),
            }));
        }
    }
    groups.truncate(MOST_GROUPS);
    if groups.is_empty() {
        return Ok(None);
    }
    let gusts: Vec<GustRow> = grass
        .pushes
        .iter()
        .map(|push| GustRow {
            position: push.gust.position,
            radius: push.gust.radius,
            strength: push.gust.strength * push.shown,
            strength_before: push.gust.strength * push.shown_before,
        })
        .collect();
    let gusts_at = GrassRow::SIZE;
    let patches_at = gusts_at + gusts.len() * GustRow::SIZE;
    let groups_at = patches_at + patches.len() * PatchRow::SIZE;
    let mut bytes = vec![0; groups_at + groups.len() * GroupRow::SIZE];
    let first = GrassRow {
        chances: Vec4::from_array(grass.kind.chances),
        light: grass.kind.light,
        size: grass.kind.size,
        texture,
        texture_sampler,
        faces: grass.faces.view(),
        gusts: gusts_at as u32,
        gust_count: gusts.len() as u32,
        patches: patches_at as u32,
        groups: groups_at as u32,
    };
    write(&[first], &mut bytes[..gusts_at]);
    write(&gusts, &mut bytes[gusts_at..patches_at]);
    write(&patches, &mut bytes[patches_at..groups_at]);
    write(&groups, &mut bytes[groups_at..]);
    Ok(Some((frame.upload(&bytes)?, groups.len() as u32)))
}

/// The tops of blades as shaders get them.
fn in_pairs(sway: &Sway) -> [Vec4; 8] {
    std::array::from_fn(|pair| {
        let [a, b] = [sway.tops[pair * 2], sway.tops[pair * 2 + 1]];
        Vec4::new(a.x, a.y, b.x, b.y)
    })
}

fn write<R: Row>(rows: &[R], bytes: &mut [u8]) {
    rows.iter().zip(bytes.chunks_exact_mut(R::SIZE)).for_each(|(row, bytes)| row.write(bytes));
}
