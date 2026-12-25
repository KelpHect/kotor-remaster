use ke_gpu::{BlendMode, Filter, Format, Outside, SamplerDesc, SamplerIndex, Sampling, ViewIndex, shader_data};

use crate::handle::sealed::Index as _;
use crate::{Contents, Extent, Frame, GraphError, Shape, TextureId, fullscreen_pipeline, shaders};

shader_data! {
    /// The constants of `show.ps.hlsl`.
    struct Show {
        source: ViewIndex,
        look: u32,
        shape: u32,
        layers: u32,
        size: Extent,
        smooth: SamplerIndex,
    }
}

/// How the numbers in a texture become a picture. The values are those of `show.ps.hlsl`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Color = 0,
    Number = 1,
    Pair = 2,
    Depth = 3,
    Count = 4,
}

impl From<Format> for Look {
    fn from(format: Format) -> Self {
        match format {
            Format::D32Float | Format::D32FloatS8 => Self::Depth,
            Format::R8Uint | Format::R32Uint => Self::Count,
            Format::R8Unorm | Format::R16Float | Format::R32Float | Format::Bc4Unorm => Self::Number,
            Format::Rg8Unorm | Format::Rg16Float | Format::Rg16Unorm | Format::Bc5Unorm => Self::Pair,
            _ => Self::Color,
        }
    }
}

impl<'f> Frame<'f> {
    /// The texture that was declared last under a name, for tools that let somebody look at the frame.
    pub fn find_texture(&self, name: &str) -> Option<TextureId<'f>> {
        self.find(name, true).map(TextureId::new)
    }

    /// The buffer that was declared last under a name.
    pub fn find_buffer(&self, name: &str) -> Option<crate::BufferId<'f>> {
        self.find(name, false).map(crate::BufferId::new)
    }

    fn find(&self, name: &str, is_texture: bool) -> Option<usize> {
        let resources = &self.graph.declared.resources;
        resources.iter().rposition(|resource| resource.is_texture == is_texture && resource.name.is(name))
    }

    /// Shows the largest mip level of a texture on `target`, over whatever is there, so that a person can look at it.
    ///
    /// Depth is shown on a logarithmic scale, near is bright. Single numbers are grey, integers get a colour each, pairs are
    /// red and green around grey. The layers of an array stand side by side and a cube is a panorama.
    ///
    /// # Errors
    ///
    /// Fails when the driver refuses the pipeline.
    pub fn show(&mut self, texture: TextureId<'f>, target: TextureId<'f>) -> Result<(), GraphError> {
        let (format, shape) = (self.format_of(target), self.shape_of(texture));
        let device = self.graph.device.clone();
        let pipeline = match self.graph.show_pipelines.iter().find(|(known, _)| *known == format) {
            Some((_, pipeline)) => pipeline.clone(),
            None => {
                let pixel = &shaders::SHOW_PS;
                let pipeline = fullscreen_pipeline(&device, "show", pixel, &[format], BlendMode::Opaque)?;
                self.graph.show_pipelines.push((format, pipeline.clone()));
                pipeline
            }
        };
        let smooth = SamplerDesc { filter: Filter::Linear, outside: [Outside::Clamp; 2], sampling: Sampling::Value };
        let smooth = device.sampler(smooth)?;
        let look = Look::from(self.format_of(texture));
        let uses = &self.graph.declared.uses;
        let is_drawn = uses.iter().any(|used| used.resource == target.index() && used.uses.writes());
        let mut pass = self.pass("show");
        let push = Show {
            source: pass.read(texture),
            look: look as u32,
            shape: match shape {
                Shape { cube: true, .. } => 2,
                Shape { layers: 1, .. } => 0,
                Shape { .. } => 1,
            },
            layers: if shape.cube { 1 } else { shape.layers.into() },
            size: shape.size,
            smooth,
        };
        pass.color(target, if is_drawn { Contents::Keep } else { Contents::Replace });
        pass.fullscreen(&pipeline, &push);
        Ok(())
    }
}
