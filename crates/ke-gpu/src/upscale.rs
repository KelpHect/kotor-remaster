use std::path::Path;
use std::sync::{Arc, Mutex};

use fsr_sys::{Context, Dispatch, FsrError, Library, TextureFormat};
use windows::core::Interface;

use crate::device::{Dropped, in_library};
use crate::{CommandList, Device, Format, Result, Texture};

/// AMD's upscaler FSR: makes a smooth picture of the size of the display from drawings that may be smaller, each moved by
/// another part of a pixel. It remembers the frames before by itself.
#[derive(Clone, Debug)]
pub struct Upscaler(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    /// `None` only while it is dropped.
    context: Mutex<Option<Context>>,
    version: String,
    device: Device,
}

/// What an [`Upscaler`] gets for a frame. The textures have the formats that their lines name.
#[derive(Clone, Copy, Debug)]
pub struct UpscaleDesc<'a> {
    /// The picture as light, `Rgba16Float`.
    pub color: &'a Texture,
    /// Its depth, 1 near and 0 far, `D32Float`.
    pub depth: &'a Texture,
    /// How far everything has moved since the last frame, in shares of the picture, to the right and down, `Rg16Float`.
    pub motion: &'a Texture,
    /// How little the last frame says about a pixel, from 0 to 1, `R8Unorm`.
    pub mask: &'a Texture,
    /// Gets the result, `Rgba16Float`. Its size is that of the display.
    pub output: &'a Texture,
    /// The picture beside the textures.
    pub view: UpscaleView,
}

/// How the picture for an [`Upscaler`] was taken.
#[derive(Clone, Copy, Debug)]
pub struct UpscaleView {
    /// How far it is moved, in its pixels to the right and down.
    pub jitter: [f32; 2],
    /// The time since the last frame, in milliseconds.
    pub milliseconds: f32,
    /// Whether the last frame has shown something else.
    pub reset: bool,
    /// The nearest and the farthest distance that is drawn, in metres.
    pub range: [f32; 2],
    /// The camera's opening angle from top to bottom, in radians.
    pub field_of_view: f32,
}

impl Upscaler {
    /// Makes one of the newest version that runs on the card, with the libraries in a folder of the program, for displays and
    /// drawings up to this size.
    ///
    /// Nobody but the program may be able to write into the folder: the code in it runs.
    ///
    /// # Errors
    ///
    /// Fails when the libraries aren't there, or can't do it.
    pub fn new(device: &Device, folder: &Path, largest: [u32; 2]) -> Result<Self> {
        let raw = device.0.raw.as_raw();
        // SAFETY: the folder is the program's own, and holds AMD's libraries or nothing.
        let library = unsafe { Library::load(folder) }?;
        // SAFETY: `raw` is the open device.
        let versions = in_library(|| unsafe { library.versions(raw) })?;
        let mut why = FsrError::NoVersion;
        for version in versions {
            // SAFETY: the device outlives the context: `Inner` holds it, and what it discards goes before the device does.
            let context =
                in_library(|| unsafe { Context::new(library, raw, &version, largest, largest, device.is_checked()) });
            match context {
                Ok(context) => {
                    ke_log::info!("FSR {} for {}x{}", version.name, largest[0], largest[1]);
                    return Ok(Self(Arc::new(Inner {
                        context: Mutex::new(Some(context)),
                        version: version.name,
                        device: device.clone(),
                    })));
                }
                Err(error) => {
                    ke_log::warn!("FSR {}: {error}", version.name);
                    why = error;
                }
            }
        }
        Err(why.into())
    }

    /// Its version, such as `4.1.2`.
    pub fn version(&self) -> &str {
        &self.0.version
    }
}

/// The graphics card may still work on frames that it was used for.
impl Drop for Inner {
    fn drop(&mut self) {
        let context = self.context.get_mut().map(Option::take).unwrap_or_default();
        self.device.discard(Dropped { upscaler: context, ..Default::default() });
    }
}

impl CommandList {
    /// Upscales a frame. Compute shaders have to be able to write the output and to read the other textures.
    ///
    /// # Errors
    ///
    /// Fails when the library does.
    ///
    /// # Panics
    ///
    /// Panics when a texture has another format than its line in [`UpscaleDesc`] names.
    pub fn upscale(&mut self, upscaler: &Upscaler, desc: &UpscaleDesc<'_>) -> Result<()> {
        let texture = |texture: &Texture, format: Format, theirs| {
            assert_eq!(texture.format(), format, "a texture for the upscaler");
            fsr_sys::Texture {
                resource: texture.raw().as_raw(),
                format: theirs,
                size: [texture.width(), texture.height()],
            }
        };
        let drawing = [desc.color.width(), desc.color.height()];
        let view = desc.view;
        let frame = Dispatch {
            color: texture(desc.color, Format::Rgba16Float, TextureFormat::Rgba16Float),
            depth: texture(desc.depth, Format::D32Float, TextureFormat::Depth),
            motion: texture(desc.motion, Format::Rg16Float, TextureFormat::Rg16Float),
            mask: texture(desc.mask, Format::R8Unorm, TextureFormat::R8Unorm),
            output: texture(desc.output, Format::Rgba16Float, TextureFormat::Rgba16Float),
            drawing,
            display: [desc.output.width(), desc.output.height()],
            jitter: view.jitter,
            // Ours says how far a thing has come, and theirs the way back.
            motion_scale: drawing.map(|pixels| -(pixels as f32)),
            milliseconds: view.milliseconds,
            reset: view.reset,
            range: view.range,
            field_of_view: view.field_of_view,
        };
        let mut context = upscaler.0.context.lock().expect("the upscaler's lock is never poisoned");
        let context = context.as_mut().expect("it is there until the upscaler is dropped");
        // SAFETY: the list is recording. The textures and the context live until the card is done, because the device keeps
        // what is dropped before that. The states are those that the caller promises, and `bind_shared` puts ours back.
        let done = unsafe { context.dispatch(self.raw().as_raw(), &frame) };
        self.bind_shared();
        Ok(done?)
    }
}
