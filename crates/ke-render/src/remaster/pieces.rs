use ke_math::Vec3;

use crate::scene::{Cover, Piece, Scene, Tasks};

/// The parts of all models, by the stage that draws them.
#[derive(Debug, Default)]
pub(crate) struct Pieces {
    /// What hides everything behind it, apart from holes.
    pub(crate) solid: Tasks<SolidState>,
    /// The domes and planes on which an area has its sky.
    pub(crate) sky: Tasks<()>,
    /// What lets something shine through, the farthest last.
    pub(crate) blended: Tasks<BlendedState>,
}

/// What can't change while the graphics card draws one run of solid parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SolidState {
    pub(crate) has_holes: bool,
    pub(crate) is_two_sided: bool,
}

/// The same for parts that let something shine through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct BlendedState {
    pub(crate) is_two_sided: bool,
}

impl Pieces {
    /// Sorts what `eye` may see.
    pub(crate) fn sort(scene: &Scene, eye: Vec3) -> Self {
        let mut pieces = Self::default();
        for piece in scene.solid_pieces() {
            pieces.add(scene, piece, !scene.part(piece.part).has_fog());
        }
        for piece in scene.moving_pieces(eye) {
            pieces.add(scene, &piece, false);
        }
        pieces
    }

    fn add(&mut self, scene: &Scene, piece: &Piece, is_sky: bool) {
        let (part, material) = (scene.part(piece.part), scene.material(piece.material));
        let is_two_sided = material.is_two_sided();
        match material.cover() {
            _ if is_sky => self.sky.add(piece, ()),
            cover @ (Cover::Solid | Cover::Holes) if part.is_opaque() => {
                self.solid.add(piece, SolidState { has_holes: cover == Cover::Holes, is_two_sided });
            }
            _ => self.blended.add(piece, BlendedState { is_two_sided }),
        }
    }
}
