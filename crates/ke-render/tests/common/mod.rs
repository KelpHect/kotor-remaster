//! A made-up game, and pictures of it on the software adapter.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ke_assets::{Assets, Hold, Layers, Priority};
use ke_formats::{Install, ResId, ResRef, ResType, StoredName};
use ke_frame::{Camera, DrawList, Snapshot};
use ke_gpu::{AdapterChoice, Device, DeviceDesc, Format, Texture, TextureDesc, TextureUsage, Validation};
use ke_graph::{Contents, Extent, Frame, Graph, Picture, TextureId};
use ke_jobs::{Background, Workers};
use ke_math::Vec3;
use ke_render::{RenderError, Renderer, Shot};

pub mod model;

/// A renderer with everything around it.
pub struct Studio {
    pub device: Device,
    pub renderer: Renderer,
    graph: Graph,
    assets: Assets,
    workers: Workers,
    target: Texture,
    folder: PathBuf,
}

/// The size of the pictures.
pub const SIZE: u32 = 128;

impl Studio {
    /// A game whose archive holds these files.
    pub fn new(test: &str, files: &[(&str, Vec<u8>)]) -> Self {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(test);
        let _ = fs::remove_dir_all(&folder);
        let (key, bif) = key_and_bif(files);
        for (place, bytes) in [("chitin.key", key), ("data/base.bif", bif), ("swkotor.exe", Vec::new())] {
            let path = folder.join(place);
            fs::create_dir_all(path.parent().expect("a folder")).expect("the folder for tests can be written");
            fs::write(path, bytes).expect("the folder for tests can be written");
        }
        let install = Install::open(&folder).expect("the made-up install is complete");
        let background = Background::new(2).expect("threads start");
        let assets = Assets::new(
            Layers::new(install.resources().clone()),
            &background,
            &ke_assets::Options { store: None, budget: 1 << 30 },
        );
        let device = open_device();
        Self {
            renderer: Renderer::new(&device, assets.clone(), Format::Rgba8Unorm).expect("the driver takes the shaders"),
            graph: Graph::new(&device, Renderer::UPLOAD_BYTES).expect("a graph"),
            workers: Workers::new(3).expect("threads start"),
            target: device
                .create_texture(&TextureDesc {
                    name: "target",
                    width: SIZE,
                    height: SIZE,
                    usage: TextureUsage::RENDER_TARGET,
                    ..Default::default()
                })
                .expect("a target"),
            device,
            assets,
            folder,
        }
    }

    /// The picture of a moment, once everything in it is loaded.
    pub fn picture(&mut self, before: &Snapshot, after: &Snapshot, fraction: f32, camera: Camera) -> Picture {
        let shot = Shot { before, after, fraction, camera, seconds: 0.0 };
        // The first frame asks for the models.
        self.frame(&shot);
        assert!(self.assets.wait(Duration::from_secs(30)), "still loading: {:?}", self.assets);
        assert_eq!(self.assets.problems(), []);
        let picture = self.frame(&shot);
        assert!(self.renderer.is_complete());
        picture
    }

    fn frame(&mut self, shot: &Shot<'_>) -> Picture {
        self.draw(|renderer, frame, output| renderer.draw(frame, shot, output))
    }

    /// Another texture of the frame that shows a moment, as its texels are stored.
    pub fn buffer(&mut self, name: &str, snapshot: &Snapshot, camera: Camera) -> Picture {
        let shot = Shot { before: snapshot, after: snapshot, fraction: 1.0, camera, seconds: 0.0 };
        let mut frame = self.graph.begin(Extent::new(SIZE, SIZE)).expect("a frame starts");
        let output = frame.output(&self.target);
        self.renderer.draw(&mut frame, &shot, output).expect("the passes fit together");
        let texture = frame.find_texture(name).expect("the frame has this texture");
        let capture = frame.capture(texture).expect("memory for the picture");
        frame.run(&self.workers).expect("the frame runs");
        capture.wait().expect("the picture comes")
    }

    /// What the screens draw over nothing. `pictures` are the textures for the numbers in the list.
    pub fn interface(&mut self, list: &DrawList, pictures: &[&str]) -> Picture {
        let hold = |name: &&str| self.assets.hold(self.assets.handle(name), Priority::Now);
        let holds: Vec<Hold<ke_assets::Texture>> = pictures.iter().map(hold).collect();
        assert!(self.assets.wait(Duration::from_secs(30)), "still loading: {:?}", self.assets);
        assert_eq!(self.assets.problems(), []);
        let pictures: Vec<_> = holds.iter().map(Hold::handle).collect();
        self.draw(|renderer, frame, output| {
            renderer.draw_interface(frame, list, &pictures, output, Contents::Clear([0.0; 4]))
        })
    }

    /// The picture that some passes make.
    pub fn draw(
        &mut self,
        passes: impl for<'f> FnOnce(&mut Renderer, &mut Frame<'f>, TextureId<'f>) -> Result<(), RenderError>,
    ) -> Picture {
        let mut frame = self.graph.begin(Extent::new(SIZE, SIZE)).expect("a frame starts");
        let output = frame.output(&self.target);
        passes(&mut self.renderer, &mut frame, output).expect("the passes fit together");
        let capture = frame.capture(output).expect("memory for the picture");
        frame.run(&self.workers).expect("the frame runs");
        capture.wait().expect("the picture comes")
    }

    /// Checks that Direct3D had nothing to complain about.
    pub fn assert_clean(&self) {
        let problems: Vec<_> =
            self.device.take_messages().into_iter().filter(|message| message.is_problem).map(|m| m.text).collect();
        assert!(problems.is_empty(), "the debug layer complained:\n{}", problems.join("\n"));
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// The software adapter with every check that Direct3D has.
fn open_device() -> Device {
    let sdk = PathBuf::from(env!("KE_DIRECTX_SDK"));
    Device::new(&DeviceDesc {
        adapter: AdapterChoice::Software(Some(sdk.join("microsoft.direct3d.warp/build/native/bin/x64/d3d10warp.dll"))),
        validation: Validation::CallsAndShaders,
        agility: Some(sdk.join("microsoft.direct3d.d3d12/build/native/bin/x64")),
        ..Default::default()
    })
    .expect("the software adapter meets the requirements")
}

/// A camera at `eye` that looks at `at`, with an opening angle of 90 degrees.
pub fn camera(eye: Vec3, at: Vec3) -> Camera {
    let forward = (at - eye).normalize();
    let up = if forward.z.abs() > 0.99 { Vec3::Y } else { Vec3::Z };
    Camera { eye, forward, up, field_of_view: 90.0, ..Camera::default() }
}

/// Red, green and blue of a pixel, counted from the top left.
pub fn color(picture: &Picture, x: u32, y: u32) -> [u8; 3] {
    let texel = picture.texel(x, y);
    [texel[0], texel[1], texel[2]]
}

/// A TGA picture without compression: red, green, blue and alpha of every pixel, in rows from V = 0.
pub fn tga(width: u8, height: u8, pixel: impl Fn(u8, u8) -> [u8; 4]) -> Vec<u8> {
    let mut file = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, width, 0, height, 0, 32, 8];
    for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
        let [red, green, blue, alpha] = pixel(x, y);
        file.extend([blue, green, red, alpha]);
    }
    file
}

/// A key file that lists these files, and the archive that holds them.
fn key_and_bif(files: &[(&str, Vec<u8>)]) -> (Vec<u8>, Vec<u8>) {
    let words = |values: &[u32]| values.iter().flat_map(|value| value.to_le_bytes()).collect::<Vec<u8>>();
    let count = files.len() as u32;
    let mut bif = b"BIFFV1  ".to_vec();
    bif.extend(words(&[count, 0, 20]));
    let mut offset = 20 + count * 16;
    for (number, (_, content)) in (0..).zip(files) {
        bif.extend(words(&[number, offset, content.len() as u32, 0]));
        offset += content.len() as u32;
    }
    files.iter().for_each(|(_, content)| bif.extend(content));

    let path = b"data\\base.bif\0";
    let mut key = b"KEY V1  ".to_vec();
    key.extend(words(&[1, count, 64, 76 + path.len() as u32]));
    key.resize(64, 0);
    key.extend(words(&[bif.len() as u32, 76]));
    key.extend((path.len() as u16).to_le_bytes());
    key.extend(1_u16.to_le_bytes());
    key.extend(path);
    for (number, (name, _)) in (0_u32..).zip(files) {
        let (name, extension) = name.split_once('.').expect("a name with an extension");
        let id =
            ResId::new(ResRef::new(name).expect("short"), ResType::from_extension(extension).expect("a known type"));
        key.extend(StoredName::from(id.name).to_bytes());
        key.extend(id.kind.0.to_le_bytes());
        key.extend(number.to_le_bytes());
    }
    (key, bif)
}
