use std::path::PathBuf;
use std::time::Duration;

use ke_assets::{Assets, Handle, Texture};
use ke_formats::Game;
use ke_frame::{DrawItem, DrawList, GraphicsSettings, ObjectId, StageView};
use ke_gpu::{Device, Format};
use ke_graph::{Contents, Extent, Frame, FrameSize, TextureId};
use ke_math::{Segment, Vec3};
use ke_movie::Picture;

use crate::classic::Classic;
use crate::effects::Effects;
use crate::gamma::Gamma;
use crate::interface::{self, Interface, Pictures};
use crate::remaster::{DrawingSize, Measured, Remaster, RemasterSettings};
use crate::scene::Scene;
use crate::shadows::ShadowEdges;
use crate::surfaces::SurfaceBook;
use crate::video::Video;
use crate::{RenderError, Shot};

/// Draws frames of a world. One serves the whole program.
#[derive(Debug)]
pub struct Renderer {
    device: Device,
    output: Format,
    scene: Scene,
    effects: Effects,
    look: Look,
    classic: Classic,
    /// Made when it is wanted for the first time.
    remaster: Option<Remaster>,
    remaster_settings: RemasterSettings,
    /// Where AMD's FSR is.
    fsr: Option<PathBuf>,
    drawing_size: DrawingSize,
    measured: Measured,
    video: Video,
    interface: Interface,
    gamma: Gamma,
    choices: Choices,
}

/// What the player has chosen in the options, as far as it isn't kept elsewhere.
#[derive(Clone, Copy, Debug)]
struct Choices {
    samples: u8,
    /// How shadows look. `None` draws none.
    shadows: Option<ShadowEdges>,
    /// Blur, the look of cameras, and the picture that bends.
    frame_buffer_effects: bool,
    force_speed_blur: bool,
}

/// The two ways in which the same world is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// The picture of the original.
    #[default]
    Classic,
    /// The Remaster: light on surfaces that are made of something.
    Remaster,
}

impl Renderer {
    /// The bytes that the frames on their way send to the graphics card together, at most: for
    /// [`Graph::new`](ke_graph::Graph::new).
    pub const UPLOAD_BYTES: u64 = 64 << 20;

    /// Prepares everything that doesn't depend on the world. `output` is the format of the pictures.
    ///
    /// # Errors
    ///
    /// Fails when the driver rejects a shader, or memory runs out.
    pub fn new(device: &Device, assets: Assets, output: Format) -> Result<Self, RenderError> {
        Ok(Self {
            device: device.clone(),
            output,
            effects: Effects::new(device, assets.clone()),
            scene: Scene::new(device, assets)?,
            look: Look::default(),
            classic: Classic::new(device, output, 1)?,
            remaster: None,
            remaster_settings: RemasterSettings::default(),
            fsr: None,
            drawing_size: DrawingSize::Native,
            measured: Measured::default(),
            video: Video::new(device, output)?,
            interface: Interface::new(device, output)?,
            gamma: Gamma::new(device, output)?,
            choices: Choices {
                samples: 1,
                shadows: Some(ShadowEdges::Hard),
                frame_buffer_effects: true,
                force_speed_blur: true,
            },
        })
    }

    /// Draws as the player wants it from the next frame on. Whoever calls it for every frame pays only for changes.
    ///
    /// The quality of the textures is that of the files that are mounted, and when a picture is shown is up to the swap chain.
    ///
    /// # Errors
    ///
    /// Fails when the driver rejects a shader, or memory runs out.
    pub fn set_graphics(&mut self, settings: &GraphicsSettings, game: Game) -> Result<(), RenderError> {
        let samples = Self::samples(&self.device, settings.antialiasing);
        if samples != self.choices.samples {
            self.classic = Classic::new(&self.device, self.output, samples)?;
        }
        self.device.set_anisotropy(settings.anisotropy)?;
        self.set_drawing_size(DrawingSize::of_setting(settings.drawing_size));
        self.effects.show(settings.grass, settings.frame_buffer_effects);
        self.gamma.set(settings.gamma, game);
        let edges = if settings.soft_shadows { ShadowEdges::Soft } else { ShadowEdges::Hard };
        self.choices = Choices {
            samples,
            shadows: settings.shadows.then_some(edges),
            frame_buffer_effects: settings.frame_buffer_effects,
            force_speed_blur: settings.force_speed_blur || game == Game::K1,
        };
        Ok(())
    }

    /// How many samples a pixel gets when the player wants this many: as many as the card offers.
    fn samples(device: &Device, wanted: u8) -> u8 {
        device.caps().samples.iter().copied().filter(|samples| *samples <= wanted).max().unwrap_or(1)
    }

    /// Draws in another look from the next frame on. At first it is Classic. The first change to the Remaster takes a
    /// moment.
    ///
    /// # Errors
    ///
    /// Fails when the driver rejects a shader, or memory runs out. The look stays as it was then.
    pub fn set_look(&mut self, look: Look) -> Result<(), RenderError> {
        if look == Look::Remaster && self.remaster.is_none() {
            let mut remaster = Remaster::new(&self.device, self.output)?;
            if let Some(folder) = &self.fsr {
                remaster.set_fsr(folder.clone());
            }
            self.remaster = Some(remaster);
        }
        self.look = look;
        Ok(())
    }

    /// Takes what the surfaces of the Remaster are made of from another book, from the next frame on.
    pub fn set_surfaces(&mut self, book: SurfaceBook) {
        self.scene.set_surfaces(book);
    }

    /// Takes AMD's libraries for [`Antialiasing::Fsr`](crate::Antialiasing::Fsr) from a folder of the program into which nobody
    /// else can write. They may be missing.
    pub fn set_fsr(&mut self, folder: PathBuf) {
        if let Some(remaster) = &mut self.remaster {
            remaster.set_fsr(folder.clone());
        }
        self.fsr = Some(folder);
    }

    /// How the Remaster looks. A change shows in the next frame.
    pub fn remaster_settings_mut(&mut self) -> &mut RemasterSettings {
        &mut self.remaster_settings
    }

    /// Draws the world of the Remaster at this size from the next frame on. At first it is [`DrawingSize::Native`].
    pub fn set_drawing_size(&mut self, size: DrawingSize) {
        self.drawing_size = size;
    }

    /// Learns how long the graphics card has worked on the last frame that it has finished, for [`DrawingSize::Automatic`].
    /// Whoever wants the same picture every time doesn't tell.
    pub fn learn_time(&mut self, time: Duration) {
        if self.look == Look::Remaster && self.drawing_size == DrawingSize::Automatic {
            self.measured.learn(time, Duration::from_secs_f32(1.0 / self.remaster_settings.frame_rate));
        }
    }

    /// The size at which to begin a frame for a display of this size: that of the drawing is up to the look.
    pub fn frame_size(&self, display: Extent) -> FrameSize {
        let drawing = match self.look {
            Look::Classic => display,
            Look::Remaster => self.drawing_size.of(display, &self.measured),
        };
        FrameSize { drawing, display }
    }

    /// Adds the passes that draw `shot` into `output`, in a frame of the size that [`frame_size`](Self::frame_size) says.
    ///
    /// What isn't loaded yet is left out. It is there in a later frame.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out or the device was removed.
    pub fn draw<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        shot: &Shot<'_>,
        output: TextureId<'f>,
    ) -> Result<(), RenderError> {
        let choices = self.choices;
        let extras = self.effects.see(&self.scene, shot);
        self.scene.update(shot, &extras)?;
        let size = frame.display();
        self.effects.update(&self.scene, shot, size.width as f32 / size.height as f32);
        let tables = self.scene.send(frame, shot.seconds, Some(self.effects.wind()))?;
        let Self { scene, effects, look, classic, remaster, remaster_settings, video, .. } = self;
        // The blur of a race stays when the player doesn't want that of Force Speed.
        let is_fast = shot.after.follow.is_some_and(|follow| extras.fast.contains(&follow.object));
        let may_blur = choices.frame_buffer_effects && (choices.force_speed_blur || !is_fast);
        let blur = shot.after.blur.filter(|_| may_blur);
        let is_changed = choices.frame_buffer_effects && Video::changes(shot, blur);
        let picture = if is_changed { frame.texture("seen", self.output, frame.size_of(output)) } else { output };
        match (look, remaster) {
            (Look::Remaster, Some(remaster)) => {
                remaster.set_shadows(choices.shadows);
                remaster.add(frame, scene, tables, effects, shot, remaster_settings, picture)?;
            }
            _ => {
                classic.set_shadows(choices.shadows);
                classic.add(frame, scene, tables, effects, shot, picture)?;
            }
        }
        if is_changed {
            video.add(frame, shot, blur, picture, output)?;
        } else {
            video.forget();
        }
        Ok(())
    }

    /// Adds the passes that draw what the screens want over `output`, or over one colour when there is nothing else.
    ///
    /// A picture in the list is a place in `pictures`. What isn't loaded yet is left out.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out or the device was removed.
    pub fn draw_interface<'f>(
        &mut self,
        frame: &mut Frame<'f>,
        list: &DrawList,
        pictures: &[Handle<Texture>],
        output: TextureId<'f>,
        contents: Contents<[f32; 4]>,
    ) -> Result<(), RenderError> {
        let views = list.items.iter().filter_map(|item| match item {
            DrawItem::Stage(view) => Some(&**view),
            DrawItem::Quad(_) => None,
        });
        let views: Vec<&StageView> = views.collect();
        self.scene.update_stages(&views.iter().map(|view| &view.stage).collect::<Vec<_>>())?;
        self.effects.update_stages(&self.scene, views.len());
        let mut stages = Vec::with_capacity(views.len());
        if !views.is_empty() {
            let tables = self.scene.send(frame, 0.0, None)?;
            for (stage, view) in views.into_iter().enumerate() {
                let (_, size) = interface::place_of(view);
                stages.push(self.classic.add_stage(frame, &self.scene, tables, &mut self.effects, stage, size)?);
            }
        }
        let pictures = Pictures { textures: pictures, loaded: self.scene.textures(), stages: &stages };
        self.interface.add(frame, list, &pictures, output, contents)
    }

    /// Where to draw everything that is shown on `output` in the end. [`show`](Self::show) then brings it there.
    pub fn canvas<'f>(&self, frame: &mut Frame<'f>, output: TextureId<'f>) -> TextureId<'f> {
        self.gamma.canvas(frame, output)
    }

    /// Shows what was drawn into a [`canvas`](Self::canvas) as bright as the player wants it.
    pub fn show<'f>(&self, frame: &mut Frame<'f>, canvas: TextureId<'f>, output: TextureId<'f>) {
        self.gamma.add(frame, canvas, output);
    }

    /// Adds the passes that fill `output` with a picture of a movie, as large as it fits, and black around it.
    ///
    /// # Errors
    ///
    /// Fails when memory runs out or the device was removed.
    pub fn draw_movie<'f>(
        &self,
        frame: &mut Frame<'f>,
        picture: &Picture,
        output: TextureId<'f>,
    ) -> Result<(), RenderError> {
        self.interface.add_movie(frame, picture, output)
    }

    /// Where a node of an object's model was in the last frame, or one of what hangs on it, such as its head. `None` as long as
    /// the model isn't loaded.
    pub fn node(&self, object: ObjectId, name: &str) -> Option<Vec3> {
        self.scene.node(object, name)
    }

    /// The middle of the box around an object's model in the last frame. `None` as long as the model isn't loaded.
    pub fn middle(&self, object: ObjectId) -> Option<Vec3> {
        self.scene.middle(object)
    }

    /// The object whose model a line meets first, as the last frame showed them. One of them doesn't count.
    pub fn object_at(&self, line: Segment, except: ObjectId) -> Option<ObjectId> {
        self.scene.object_at(line, except)
    }

    /// Where a line ends at a door or another thing that keeps the camera of the player out, as the last frame showed it.
    /// `None` when nothing is in its way.
    pub fn end(&self, line: Segment) -> Option<Vec3> {
        self.scene.end(line)
    }

    /// Whether everything that the last frame should have shown is loaded, or known to be missing.
    pub fn is_complete(&self) -> bool {
        let remaster = self.remaster.as_ref().filter(|_| self.look == Look::Remaster);
        self.scene.is_complete() && remaster.is_none_or(Remaster::is_complete)
    }
}
