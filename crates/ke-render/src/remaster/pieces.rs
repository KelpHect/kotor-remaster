use ke_math::Vec3;

use crate::scene::{Cover, MeshKey, Piece, Scene, Tasks};
use crate::surfaces::SurfaceKind;

/// The parts of all models, by the stage that draws them.
#[derive(Debug, Default)]
pub(crate) struct Pieces {
    /// What hides everything behind it, apart from holes.
    pub(crate) solid: Tasks<SolidState>,
    /// The domes and planes on which an area has its sky.
    pub(crate) sky: Tasks<()>,
    /// What lets something shine through, the farthest first.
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
    /// Whether something behind it is still hidden after it was drawn.
    pub(crate) hides: bool,
    pub(crate) is_two_sided: bool,
}

impl Pieces {
    /// Sorts what `eye` may see, without the meshes in place of which a stage draws something else.
    pub(crate) fn sort(scene: &Scene, eye: Vec3, replaced: &[MeshKey]) -> Self {
        let mut pieces = Self::default();
        let is_drawn = |piece: &Piece| !replaced.contains(&piece.mesh);
        scene.solid_pieces().iter().filter(|piece| is_drawn(piece)).for_each(|piece| pieces.add(scene, piece));
        scene.moving_pieces(eye).filter(is_drawn).for_each(|piece| pieces.add(scene, &piece));
        pieces
    }

    /// The solid parts of all rooms, also of those that are hidden from where the player is.
    pub(crate) fn of_rooms(scene: &Scene) -> Self {
        let mut pieces = Self::default();
        scene.pieces_of_all_rooms().for_each(|piece| pieces.add(scene, &piece));
        pieces
    }

    fn add(&mut self, scene: &Scene, piece: &Piece) {
        let (part, material) = (scene.part(piece.part), scene.material(piece.material));
        let is_two_sided = material.is_two_sided();
        match material.cover() {
            _ if scene.kind_of(piece) == SurfaceKind::Sky => self.sky.add(piece, ()),
            Cover::Solid if part.is_opaque() => self.solid.add(piece, SolidState { has_holes: false, is_two_sided }),
            Cover::Holes if part.is_opaque() => {
                self.solid.add(piece, SolidState { has_holes: true, is_two_sided });
                // The edges of the holes are smooth.
                self.blended.add(piece, BlendedState { hides: false, is_two_sided });
            }
            _ => self.blended.add(piece, BlendedState { hides: material.writes_depth(), is_two_sided }),
        }
    }
}
