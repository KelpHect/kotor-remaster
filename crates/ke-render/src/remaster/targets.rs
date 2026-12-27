use ke_gpu::{Format, TextureUsage};
use ke_graph::{Extent, Frame, History, Kept, Name, TextureId};

use super::view::Past;
use crate::RenderError;

/// The textures that the stages of a picture share. `targets.hlsli` packs and unpacks them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Targets<'f> {
    /// The picture so far, as light. The solid stage starts it with what surfaces give off.
    pub(crate) picture: TextureId<'f>,
    /// Depth is reversed: 1 is near, and 0 is where nothing solid is.
    pub(crate) depth: TextureId<'f>,
    /// The same of the last frame, which may have another size. `None` when that frame has shown something else.
    pub(crate) depth_before: Option<TextureId<'f>>,
    /// How far everything has moved in the picture since the last frame, in shares of its size and without the jitter.
    pub(crate) motion: TextureId<'f>,
    /// How little the last frame says about a pixel whatever its motion, from 0 to 1: it is mixed from several things, or
    /// what it shows changes.
    pub(crate) mask: TextureId<'f>,
    /// The colour of the solid surfaces, and how much of the light from all around reaches them.
    pub(crate) albedo: TextureId<'f>,
    /// The way they face, and how rough they are.
    pub(crate) normal: TextureId<'f>,
    /// How much of a metal they are, and their kind.
    pub(crate) matter: TextureId<'f>,
    /// The light from all around, and whether a lightmap says it.
    pub(crate) baked: TextureId<'f>,
}

impl<'f> Targets<'f> {
    pub(crate) const PICTURE: Format = Format::Rgba16Float;
    pub(crate) const DEPTH: Format = Format::D32Float;
    pub(crate) const MOTION: Format = Format::Rg16Float;
    pub(crate) const MASK: Format = Format::R8Unorm;
    pub(crate) const ALBEDO: Format = Format::Rgba8Unorm;
    pub(crate) const NORMAL: Format = Format::Rgba8Unorm;
    pub(crate) const MATTER: Format = Format::Rg8Unorm;
    pub(crate) const BAKED: Format = Format::Rgb10A2Unorm;

    /// Those that solid surfaces fill, in the order of `Solid` in `solid.hlsli`: the formats of [`Self::solid`].
    pub(crate) const SOLID: [Format; 7] =
        [Self::PICTURE, Self::ALBEDO, Self::NORMAL, Self::MATTER, Self::BAKED, Self::MOTION, Self::MASK];

    pub(crate) fn solid(&self) -> [TextureId<'f>; 7] {
        [self.picture, self.albedo, self.normal, self.matter, self.baked, self.motion, self.mask]
    }

    /// What keeps the depth of the player's picture for the next frame.
    pub(crate) fn depths() -> History {
        History::new("depth", Self::DEPTH, TextureUsage::DEPTH | TextureUsage::SAMPLED)
    }

    /// Those of the player's picture.
    pub(crate) fn new(
        frame: &mut Frame<'f>,
        size: Extent,
        depths: &mut History,
        past: Past,
    ) -> Result<Self, RenderError> {
        if past == Past::Another {
            depths.forget();
        }
        let Kept { before, now } = depths.next(frame, size)?;
        Ok(Self { depth_before: before, ..Self::with_depth(frame, now, Name::from) })
    }

    /// Those of a picture that is only a part of the player's, such as a mirror or a side of a probe. They are called
    /// `depth 1` and so on, so that whoever looks for `depth` finds the player's.
    pub(crate) fn of_a_part(frame: &mut Frame<'f>, size: Extent) -> Self {
        let name = |name| Name::from((name, 1));
        let depth = frame.texture(name("depth"), Self::DEPTH, size);
        Self::with_depth(frame, depth, name)
    }

    fn with_depth(frame: &mut Frame<'f>, depth: TextureId<'f>, name: impl Fn(&'static str) -> Name) -> Self {
        let size = frame.size_of(depth);
        let mut texture = |text, format| frame.texture(name(text), format, size);
        Self {
            picture: texture("picture", Self::PICTURE),
            depth,
            depth_before: None,
            motion: texture("motion", Self::MOTION),
            mask: texture("mask", Self::MASK),
            albedo: texture("albedo", Self::ALBEDO),
            normal: texture("normal", Self::NORMAL),
            matter: texture("matter", Self::MATTER),
            baked: texture("baked light", Self::BAKED),
        }
    }
}
