use std::path::PathBuf;

use ke_gpu::{Device, FsrError, GpuError, UpscaleView, Upscaler};
use ke_graph::{Extent, Frame, TextureId, Upscale};
use ke_jobs::{Background, Requests};

use super::{FrameView, Targets};
use crate::RenderError;

/// Smooths and enlarges the picture with AMD's FSR.
#[derive(Debug)]
pub(crate) struct Fsr {
    device: Device,
    /// Where AMD's libraries are.
    folder: Option<PathBuf>,
    /// Makes the upscaler, which takes longer than a frame.
    background: Background,
    asked: Requests<Result<Upscaler, GpuError>>,
    made: Made,
    /// The last frame was made without it.
    has_rested: bool,
    /// The time of the last frame, in the seconds of [`Shot::seconds`](crate::Shot::seconds).
    seconds: f32,
}

#[derive(Debug)]
enum Made {
    NotYet,
    /// It is on its way for a display of this size.
    Soon(Extent),
    For(Extent, Upscaler),
    /// It can't be used on this machine, for a reason that the log names.
    Never,
}

impl Fsr {
    pub(super) fn new(device: &Device) -> Result<Self, RenderError> {
        let background = Background::new(1).map_err(RenderError::Thread)?;
        Ok(Self {
            device: device.clone(),
            folder: None,
            asked: background.requests(),
            background,
            made: Made::NotYet,
            has_rested: true,
            seconds: 0.0,
        })
    }

    /// Takes AMD's libraries from this folder.
    pub(super) fn set_folder(&mut self, folder: PathBuf) {
        if self.folder.as_ref() != Some(&folder) {
            (self.folder, self.made) = (Some(folder), Made::NotYet);
        }
    }

    /// Notes that a frame does without it.
    pub(super) fn rest(&mut self) {
        self.has_rested = true;
    }

    /// Lets go of the memory, when something else is wanted for good.
    pub(super) fn forget(&mut self) {
        if !matches!(self.made, Made::Never) {
            self.made = Made::NotYet;
        }
    }

    /// Whether nothing is on its way.
    pub(super) fn is_complete(&self) -> bool {
        !matches!(self.made, Made::Soon(_))
    }

    /// Gets ready for a display of this size, which takes some frames. Without the libraries, or when they can't do it, it
    /// never says yes.
    pub(super) fn is_ready(&mut self, display: Extent) -> bool {
        match &self.made {
            Made::For(size, _) if *size == display => return true,
            Made::Never => return false,
            Made::Soon(size) if *size == display => {
                match self.asked.take_ready() {
                    None => return false,
                    Some(Ok(upscaler)) => self.made = Made::For(display, upscaler),
                    Some(Err(error)) => {
                        // Most people have built the program without the libraries.
                        if let GpuError::Upscaler(FsrError::Library { .. }) = error {
                            ke_log::info!("our own filter takes the place of FSR: {error}");
                        } else {
                            ke_log::warn!("our own filter takes the place of FSR: {error}");
                        }
                        self.made = Made::Never;
                    }
                }
                return matches!(self.made, Made::For(..));
            }
            Made::For(..) | Made::Soon(_) | Made::NotYet => {}
        }
        let Some(folder) = self.folder.clone() else {
            ke_log::info!("nobody has said where FSR is, so our own filter takes its place");
            self.made = Made::Never;
            return false;
        };
        // The one for the old size goes first, or there would be memory for both.
        self.made = Made::Soon(display);
        self.asked = self.background.requests();
        let device = self.device.clone();
        self.asked.ask(move || Upscaler::new(&device, &folder, [display.width, display.height]));
        false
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
            // There is no such depth after a jump, and after some frames without the Remaster.
            reset: std::mem::take(&mut self.has_rested) || targets.depth_before.is_none(),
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
