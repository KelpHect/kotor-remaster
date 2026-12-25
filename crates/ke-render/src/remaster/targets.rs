use ke_gpu::Format;
use ke_graph::{Extent, Frame, TextureId};

/// The textures that the stages of a picture share. `targets.hlsli` packs and unpacks them.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Targets<'f> {
    /// The picture so far, as light. The solid stage starts it with what surfaces give off.
    pub(crate) picture: TextureId<'f>,
    /// Depth is reversed: 1 is near, and 0 is where nothing solid is.
    pub(crate) depth: TextureId<'f>,
    /// How far everything has moved in the picture since the last frame, in shares of its size and without the jitter.
    pub(crate) motion: TextureId<'f>,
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
    pub(crate) const ALBEDO: Format = Format::Rgba8Unorm;
    pub(crate) const NORMAL: Format = Format::Rgba8Unorm;
    pub(crate) const MATTER: Format = Format::Rg8Unorm;
    pub(crate) const BAKED: Format = Format::Rgb10A2Unorm;

    pub(crate) fn new(frame: &mut Frame<'f>, size: Extent) -> Self {
        Self {
            picture: frame.texture("picture", Self::PICTURE, size),
            depth: frame.texture("depth", Self::DEPTH, size),
            motion: frame.texture("motion", Self::MOTION, size),
            albedo: frame.texture("albedo", Self::ALBEDO, size),
            normal: frame.texture("normal", Self::NORMAL, size),
            matter: frame.texture("matter", Self::MATTER, size),
            baked: frame.texture("baked light", Self::BAKED, size),
        }
    }
}
