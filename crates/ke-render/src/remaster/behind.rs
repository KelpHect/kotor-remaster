use ke_graph::{Contents, Frame, TextureId};

use super::targets::Targets;

/// Copies of the picture and of its depth, for stages that draw something through which one sees what is behind it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Behind<'f> {
    pub(crate) picture: TextureId<'f>,
    pub(crate) depth: TextureId<'f>,
}

impl<'f> Behind<'f> {
    /// Copies them as they are at this place of the frame.
    pub(crate) fn new(frame: &mut Frame<'f>, targets: &Targets<'f>) -> Self {
        let size = frame.size_of(targets.picture);
        let picture = frame.texture("picture behind", Targets::PICTURE, size);
        let depth = frame.texture("depth behind", Targets::DEPTH, size);
        for (name, from, to) in [("copy picture", targets.picture, picture), ("copy depth", targets.depth, depth)] {
            let mut pass = frame.pass(name);
            pass.copy_from(from);
            pass.copy_to(to, Contents::Replace);
            pass.record(move |commands| commands.copy_texture(from, to));
        }
        Self { picture, depth }
    }
}
