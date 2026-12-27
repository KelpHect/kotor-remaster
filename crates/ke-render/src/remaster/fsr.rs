use std::path::PathBuf;

use ke_gpu::{Device, UpscaleView, Upscaler};
use ke_graph::{Extent, Frame, TextureId, Upscale};

use super::{FrameView, Targets};

/// Smooths and enlarges the picture with AMD's FSR.
#[derive(Debug)]
pub(crate) struct Fsr {
    device: Device,
    /// Where AMD's libraries are.
    folder: Option<PathBuf>,
    made: Made,
    /// The time of the last frame, in the seconds of [`Shot::seconds`](crate::Shot::seconds).
    seconds: f32,
}

#[derive(Debug)]
enum Made {
    NotYet,
    For(Extent, Upscaler),
    /// It can't be used on this machine, for a reason that the log names.
    Never,
}

impl Fsr {
    pub(super) fn new(device: &Device) -> Self {
        Self { device: device.clone(), folder: None, made: Made::NotYet, seconds: 0.0 }
    }

    /// Takes AMD's libraries from this folder.
    pub(super) fn set_folder(&mut self, folder: PathBuf) {
        if self.folder.as_ref() != Some(&folder) {
            (self.folder, self.made) = (Some(folder), Made::NotYet);
        }
    }

    /// Lets go of the memory, when something else is wanted.
    pub(super) fn rest(&mut self) {
        if matches!(self.made, Made::For(..)) {
            self.made = Made::NotYet;
        }
    }

    /// Gets ready for a display of this size. Without the libraries, or when they can't do it, it says no.
    pub(super) fn is_ready(&mut self, display: Extent) -> bool {
        match &self.made {
            Made::For(size, _) if *size == display => return true,
            Made::Never => return false,
            Made::For(..) | Made::NotYet => {}
        }
        // The one for the old size goes first, or there would be memory for both.
        self.made = Made::NotYet;
        let Some(folder) = &self.folder else {
            ke_log::warn!("nobody has said where FSR is, so our own filter takes its place");
            self.made = Made::Never;
            return false;
        };
        self.made = match Upscaler::new(&self.device, folder, [display.width, display.height]) {
            Ok(upscaler) => Made::For(display, upscaler),
            Err(error) => {
                ke_log::warn!("our own filter takes the place of FSR: {error}");
                Made::Never
            }
        };
        matches!(self.made, Made::For(..))
    }

    /// Adds the pass that makes a smooth picture of the size of the display. `None` when it isn't [ready](Self::is_ready).
    pub(super) fn add<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        view: &FrameView,
        targets: &Targets<'f>,
        seconds: f32,
    ) -> Option<TextureId<'f>> {
        let Made::For(_, upscaler) = &self.made else { return None };
        let output = frame.texture("smooth picture", Targets::PICTURE, frame.display());
        let camera = view.camera();
        let how = UpscaleView {
            jitter: view.jitter().to_array(),
            milliseconds: ((seconds - self.seconds) * 1e3).clamp(1.0, 100.0),
            // Also after some frames without the Remaster.
            reset: targets.depth_before.is_none(),
            range: camera.range,
            field_of_view: camera.field_of_view.to_radians(),
        };
        self.seconds = seconds;
        let Targets { picture: color, depth, motion, mask, .. } = *targets;
        let mut pass = frame.pass("fsr");
        for texture in [color, depth, motion, mask] {
            pass.read(texture);
        }
        pass.write(output);
        let upscaler = upscaler.clone();
        pass.record(move |commands| {
            commands.upscale(&upscaler, &Upscale { color, depth, motion, mask, output }, how);
        });
        Some(output)
    }
}
