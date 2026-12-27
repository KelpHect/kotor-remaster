use ke_assets::{Assets, Handle, State, Texture};
use ke_formats::{Blending, ResRef};
use ke_gpu::{
    BlendMode, DepthTest, Device, Filter, Format, MeshDesc, Outside, Pipeline, SamplerDesc, SamplerIndex, Sampling,
    Shader, ViewIndex, shader_data,
};
use ke_graph::Frame;

use super::{Mixing, Onto, QuadList, QuadRun};
use crate::RenderError;
use crate::scene::Textures;
use crate::shaders::effects::QUADS_MS;

/// Draws lists of quads into the picture of a look.
#[derive(Debug)]
pub(crate) struct Quads {
    pipeline: Pipeline,
    /// For quads without a texture.
    no_sampler: SamplerIndex,
}

shader_data! {
    /// `Push` in `quads.hlsli`.
    struct Push {
        /// The buffer with the corners, and where the first one lies in it.
        corners: ViewIndex,
        first: u32,
        /// How many quads there are.
        count: u32,
        texture: ViewIndex,
        sampler: SamplerIndex,
        flags: u32,
        /// Pixels with no more alpha than this aren't drawn.
        alpha_limit: f32,
    }
}

/// The colour is added to what is there.
const ADDS: u32 = 1;
/// The colour takes the place of what is there.
const REPLACES: u32 = 2;
/// Fog hides it.
const HAS_FOG: u32 = 4;
/// The colour is added whatever its alpha, and nothing hides it.
const FLARE: u32 = 8;

/// How many quads a mesh shader group makes: `GROUP_QUADS` in `quads.hlsli`.
const GROUP_QUADS: u32 = 64;

/// The most groups that one dispatch may have.
const MOST_GROUPS: u32 = 65_535;

/// The alpha that a pixel of a texture with holes needs to be drawn (K1 0x0047af70).
const PUNCH_THROUGH_LIMIT: f32 = 0.35;

impl Quads {
    /// `pixel` gives them their colour. The picture has this many samples in each pixel.
    pub(crate) fn new(
        device: &Device,
        pixel: &Shader,
        picture: Format,
        depth: Format,
        samples: u8,
    ) -> Result<Self, RenderError> {
        let pipeline = MeshDesc {
            name: "quads",
            amplification: None,
            mesh: &QUADS_MS,
            pixel: Some(pixel),
            colors: &[picture],
            depth_format: Some(depth),
            depth: DepthTest::ReadOnly,
            blend: BlendMode::Premultiplied,
            // Those that show their back were left out when the list was made.
            two_sided: true,
        };
        let pipeline = device.create_multisampled_pipeline(&pipeline, samples)?;
        let no_sampler = device.sampler(SamplerDesc {
            filter: Filter::Nearest,
            outside: [Outside::Repeat; 2],
            sampling: Sampling::Value,
        })?;
        Ok(Self { pipeline, no_sampler })
    }

    /// Draws a list, one quad after the other. Those whose texture isn't loaded yet are left out.
    pub(crate) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        onto: &Onto<'_, 'f>,
        textures: &Textures,
        assets: &Assets,
        list: &QuadList,
    ) -> Result<(), RenderError> {
        if list.quads().is_empty() {
            return Ok(());
        }
        let bytes: Vec<u8> = list.quads().as_flattened().iter().flat_map(|corner| corner.to_bytes()).collect();
        let corners = frame.upload(&bytes)?;
        let start = corners.offset() as u32;
        let push = |run: &QuadRun| {
            let (texture, sampler, has_holes) = self.texture(run.style.texture, textures, assets)?;
            let mixing = match run.style.mixing {
                Mixing::Over => 0,
                Mixing::Add => ADDS,
                Mixing::Replace => REPLACES,
                Mixing::Flare => FLARE,
            };
            Some(Push {
                corners: corners.buffer().read_view(),
                first: start + (run.quads.start * size_of::<super::Quad>()) as u32,
                count: run.quads.len() as u32,
                texture,
                sampler,
                flags: mixing | if run.style.has_fog { HAS_FOG } else { 0 },
                alpha_limit: match mixing {
                    REPLACES if has_holes => PUNCH_THROUGH_LIMIT,
                    // A texture without holes is solid wherever it has any alpha: the grey clumps of a grenade's shock
                    // wave (`fx_chunks`) have hard edges in the original too (K1 0x0048f040 turns blending off).
                    // Under any alpha.
                    FLARE => -1.0,
                    _ => 0.0,
                },
            })
        };
        let pushes: Vec<Push> = list.runs().iter().filter_map(push).collect();
        let pipeline = self.pipeline.clone();
        let mut pass = frame.pass("effects");
        onto.begin(&mut pass);
        pass.test_depth(onto.depth);
        pass.record(move |commands| {
            commands.pipeline(&pipeline);
            for push in pushes {
                for first in (0..push.count).step_by((MOST_GROUPS * GROUP_QUADS) as usize) {
                    let count = push.count - first;
                    let first = push.first + first * size_of::<super::Quad>() as u32;
                    commands.push(&Push { first, count, ..push });
                    commands.dispatch_mesh([count.div_ceil(GROUP_QUADS).min(MOST_GROUPS), 1, 1]);
                }
            }
        });
        Ok(())
    }

    /// A texture as shaders find it, and whether it has holes. `None` until it is loaded.
    ///
    /// Without a texture the colours of the corners stay as they are. That is also how the original draws those that its
    /// files name and don't have (K1 0x00420970).
    fn texture(&self, name: ResRef, textures: &Textures, assets: &Assets) -> Option<(ViewIndex, SamplerIndex, bool)> {
        let handle: Handle<Texture> = assets.handle(name.as_str());
        if name.is_empty() || matches!(assets.get(handle), State::StandIn(_)) {
            return Some((ViewIndex::NONE, self.no_sampler, false));
        }
        let texture = textures.get(handle)?;
        Some((texture.view, texture.sampler, texture.asset.settings.blending == Blending::PunchThrough))
    }
}
