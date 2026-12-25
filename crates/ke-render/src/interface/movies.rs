use ke_gpu::{BlendMode, ComputeDesc, Device, Format, Pipeline, ViewIndex, shader_data};
use ke_graph::{Contents, Extent, Frame, TextureId, fullscreen_pipeline};
use ke_math::Vec2;
use ke_movie::Picture;

use crate::RenderError;
use crate::shaders::interface::{MOVIE_COLORS_CS, MOVIE_PS};

/// Shows pictures of movies.
#[derive(Debug)]
pub(super) struct Movies {
    colors: Pipeline,
    show: Pipeline,
}

shader_data! {
    struct ColorsPush {
        planes: ViewIndex,
        first_byte: u32,
        size: Extent,
        colors: ViewIndex,
    }

    struct ShowPush {
        picture: ViewIndex,
        /// How many pixels of the display one of the movie takes.
        scale: f32,
        /// Where its first corner lies on the display.
        corner: Vec2,
    }
}

impl Movies {
    pub(super) fn new(device: &Device, output: Format) -> Result<Self, RenderError> {
        Ok(Self {
            colors: device.create_compute_pipeline(&ComputeDesc { name: "movie colours", shader: &MOVIE_COLORS_CS })?,
            show: fullscreen_pipeline(device, "movie", &MOVIE_PS, &[output], BlendMode::Opaque)?,
        })
    }

    /// Fills `output` with a picture in the middle, as large as it fits, and black around it.
    pub(super) fn add<'f>(
        &self,
        frame: &mut Frame<'f>,
        picture: &Picture,
        output: TextureId<'f>,
    ) -> Result<(), RenderError> {
        let planes = [&picture.y, &picture.cb, &picture.cr];
        let bytes: Vec<u8> = planes.iter().flat_map(|plane| plane.rows()).flatten().copied().collect();
        let memory = frame.upload(&bytes)?;
        let size = Extent::new(picture.y.width() as u32, picture.y.height() as u32);
        let colors = frame.texture("movie", Format::Rgba8Unorm, size);
        let mut pass = frame.pass("movie colours");
        let push = ColorsPush {
            planes: memory.buffer().read_view(),
            first_byte: memory.offset() as u32,
            size,
            colors: pass.write(colors),
        };
        pass.dispatch(&self.colors, &push, size.groups(8));

        let display = frame.size_of(output);
        let [room, needed] = [display, size].map(|size| Vec2::new(size.width as f32, size.height as f32));
        let scale = (room.x / needed.x).min(room.y / needed.y);
        let mut pass = frame.pass("movie");
        let push = ShowPush { picture: pass.read(colors), scale, corner: (room - needed * scale) / 2.0 };
        pass.color(output, Contents::Replace);
        pass.fullscreen(&self.show, &push);
        Ok(())
    }
}
