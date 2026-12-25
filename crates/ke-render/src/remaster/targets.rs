use ke_gpu::Format;
use ke_graph::{Extent, Frame, Name, TextureId};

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

    /// Those that solid surfaces fill, in the order of `Solid` in `solid.hlsli`: the formats of [`Self::solid`].
    pub(crate) const SOLID: [Format; 6] =
        [Self::PICTURE, Self::ALBEDO, Self::NORMAL, Self::MATTER, Self::BAKED, Self::MOTION];

    pub(crate) fn solid(&self) -> [TextureId<'f>; 6] {
        [self.picture, self.albedo, self.normal, self.matter, self.baked, self.motion]
    }

    /// Those of the player's picture.
    pub(crate) fn new(frame: &mut Frame<'f>, size: Extent) -> Self {
        Self::named(frame, size, Name::from)
    }

    /// Those of a picture that is only a part of the player's, such as a mirror or a side of a probe. They are called
    /// `depth 1` and so on, so that whoever looks for `depth` finds the player's.
    pub(crate) fn of_a_part(frame: &mut Frame<'f>, size: Extent) -> Self {
        Self::named(frame, size, |name| Name::from((name, 1)))
    }

    fn named(frame: &mut Frame<'f>, size: Extent, name: impl Fn(&'static str) -> Name) -> Self {
        let mut texture = |text, format| frame.texture(name(text), format, size);
        Self {
            picture: texture("picture", Self::PICTURE),
            depth: texture("depth", Self::DEPTH),
            motion: texture("motion", Self::MOTION),
            albedo: texture("albedo", Self::ALBEDO),
            normal: texture("normal", Self::NORMAL),
            matter: texture("matter", Self::MATTER),
            baked: texture("baked light", Self::BAKED),
        }
    }
}
