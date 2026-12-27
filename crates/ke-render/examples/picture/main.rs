//! Draws pictures of modules without a window: `cargo run -p ke-render --example picture -- --help`.

mod png;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ke_assets::{Assets, Layer, Layers};
use ke_formats::gff::Gff;
use ke_formats::ifo::Ifo;
use ke_formats::{CodePage, Install, ResRef, ResType, Resources};
use ke_frame::{Camera, Snapshot, StepInput};
use ke_game::area::Destination;
use ke_game::object::{Creature, Kind, Object};
use ke_game::{Content, Output, World, module};
use ke_gpu::{AdapterChoice, Device, DeviceDesc, Format, Texture, TextureDesc, TextureUsage, Validation};
use ke_graph::{Capture, Extent, Graph, Picture};
use ke_jobs::{Background, Workers};
use ke_math::Vec3;
use ke_reflect::json::Json;
use ke_render::surfaces::SurfaceBook;
use ke_render::{DrawingSize, Look, Renderer, Shot};

const USAGE: &str = "\
Draws pictures of modules without a window.

  --module <name>         the module, such as end_m01aa
  --camera <view>         x,y,z,at_x,at_y,at_z[,degrees], or entry, where the party arrives, as long as the game asks for no
                          camera of its own; entry when left out
  --out <file.png>        where the picture goes
  --list <file>           takes many pictures instead: in every line a module, a camera and a file
  --size <w>x<h>          1280x720 when left out
  --steps <n>             steps of 1/60 s that the game makes before the picture; 0 when left out
  --frames <n>            frames of the full size before the picture, for what needs several; 0 when left out
  --from <view>           the camera comes from this view during those frames; it stands still when left out
  --live                  the game makes a step before each of those frames
  --look <look>           classic or remaster; classic when left out
  --set <field>=<json>    changes a setting of the Remaster, such as exposure=0.5; as often as wanted
  --drawing <size>        how large the Remaster draws: native, quality, balanced or performance; native when left out
  --buffer <name>         shows another texture of the frame, such as depth
  --raw <name>            writes the texels of a texture as they are stored, beside the picture as <file>.<name>.raw
  --without-player        leaves the player's character out
  --install <folder>      the game; KOTOR_INSTALL when left out
  --store <folder>        keeps converted assets there for the next run
  --fsr <folder>          where AMD's libraries are, for the anti-aliasing Fsr
  --card                  use the graphics card instead of the software adapter
  --validate              check everything that Direct3D can check
  --validate-calls        check only the calls, which takes far less time
  --times                 say how long each pass took";

struct Options {
    wanted: Vec<Wanted>,
    size: Extent,
    steps: u32,
    frames: u32,
    from: Option<String>,
    live: bool,
    look: Look,
    settings: Vec<(String, String)>,
    buffer: Option<String>,
    raw: Option<String>,
    without_player: bool,
    install: PathBuf,
    store: Option<PathBuf>,
    drawing: DrawingSize,
    fsr: Option<PathBuf>,
    card: bool,
    validate: Validation,
    times: bool,
}

/// A picture to take.
struct Wanted {
    module: ResRef,
    camera: String,
    out: PathBuf,
}

impl Wanted {
    fn new(module: &str, camera: &str, out: &str) -> Result<Self, Box<dyn Error>> {
        let module = ResRef::new(module).filter(|name| !name.is_empty()).ok_or("not the name of a module")?;
        Ok(Self { module, camera: camera.into(), out: out.into() })
    }
}

impl Options {
    fn parse() -> Result<Self, Box<dyn Error>> {
        let mut options = Self {
            wanted: Vec::new(),
            size: Extent::new(1280, 720),
            steps: 0,
            frames: 0,
            from: None,
            live: false,
            look: Look::Classic,
            settings: Vec::new(),
            buffer: None,
            raw: None,
            without_player: false,
            install: std::env::var_os("KOTOR_INSTALL").unwrap_or_default().into(),
            store: None,
            drawing: DrawingSize::Native,
            fsr: None,
            card: false,
            validate: Validation::Off,
            times: false,
        };
        let (mut module, mut camera, mut out) = (String::new(), String::from("entry"), String::new());
        let mut arguments = std::env::args().skip(1);
        while let Some(name) = arguments.next() {
            let mut value = || arguments.next().ok_or(format!("{name} needs a value"));
            match name.as_str() {
                "--module" => module = value()?,
                "--camera" => camera = value()?,
                "--out" => out = value()?,
                "--list" => {
                    for line in std::fs::read_to_string(value()?)?.lines().filter(|line| !line.trim().is_empty()) {
                        let mut words = line.splitn(3, ' ');
                        let (Some(module), Some(camera), Some(out)) = (words.next(), words.next(), words.next()) else {
                            return Err(format!("not a module, a camera and a file: {line}").into());
                        };
                        options.wanted.push(Wanted::new(module, camera, out)?);
                    }
                }
                "--size" => {
                    let size = value()?;
                    let (width, height) = size.split_once('x').ok_or("the size is <width>x<height>")?;
                    options.size = Extent::new(width.parse()?, height.parse()?);
                }
                "--steps" => options.steps = value()?.parse()?,
                "--frames" => options.frames = value()?.parse()?,
                "--from" => options.from = Some(value()?),
                "--live" => options.live = true,
                "--look" => {
                    options.look = match value()?.as_str() {
                        "classic" => Look::Classic,
                        "remaster" => Look::Remaster,
                        other => return Err(format!("there is no look {other}").into()),
                    }
                }
                "--set" => {
                    let setting = value()?;
                    let (field, json) = setting.split_once('=').ok_or("a setting is <field>=<json>")?;
                    options.settings.push((field.into(), json.into()));
                }
                "--buffer" => options.buffer = Some(value()?),
                "--raw" => options.raw = Some(value()?),
                "--without-player" => options.without_player = true,
                "--install" => options.install = value()?.into(),
                "--store" => options.store = Some(value()?.into()),
                "--drawing" => {
                    options.drawing = match value()?.as_str() {
                        "native" => DrawingSize::Native,
                        "quality" => DrawingSize::Quality,
                        "balanced" => DrawingSize::Balanced,
                        "performance" => DrawingSize::Performance,
                        other => return Err(format!("there is no size {other}").into()),
                    }
                }
                "--fsr" => options.fsr = Some(value()?.into()),
                "--card" => options.card = true,
                "--validate" => options.validate = Validation::CallsAndShaders,
                "--validate-calls" => options.validate = Validation::Calls,
                "--times" => options.times = true,
                "--help" => return Err(USAGE.into()),
                _ => return Err(format!("there is no option {name}\n\n{USAGE}").into()),
            }
        }
        if !out.is_empty() {
            options.wanted.push(Wanted::new(&module, &camera, &out)?);
        }
        if options.wanted.is_empty() { Err(USAGE.into()) } else { Ok(options) }
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), Box<dyn Error>> {
    let options = Options::parse()?;
    ke_log::start(&ke_log::Settings { level: ke_log::Level::Info, file: None, console: true })?;
    let install = Install::open(&options.install)?;
    let mut studio = Studio::open(&options, install.resources())?;
    let mut failed = 0;
    for wanted in &options.wanted {
        let pictures = studio.take(wanted, &options, &install);
        match pictures.and_then(|(picture, raw)| {
            if let Some(raw) = raw {
                let name = options.raw.as_deref().unwrap_or_default();
                std::fs::write(wanted.out.with_added_extension(format!("{name}.raw")), &raw.texels)?;
            }
            let size = [picture.size.width, picture.size.height];
            Ok(png::save(&wanted.out, size, &picture.texels)?)
        }) {
            Ok(()) => println!("{} {}", wanted.module, wanted.out.display()),
            Err(error) => {
                eprintln!("{}: {error}", wanted.module);
                failed += 1;
            }
        }
    }
    studio.device.wait_idle()?;
    let mistakes: Vec<_> = studio.device.take_messages().into_iter().filter(|message| message.is_problem).collect();
    mistakes.iter().for_each(|mistake| println!("{}", mistake.text));
    match (mistakes.len(), failed) {
        (0, 0) => Ok(()),
        (mistakes, failed) => Err(format!("{mistakes} validation messages, {failed} pictures missing").into()),
    }
}

/// Everything that one picture leaves to the next.
struct Studio {
    device: Device,
    workers: Workers,
    assets: Assets,
    graph: Graph,
    renderer: Renderer,
    /// What the picture is drawn into.
    target: Texture,
    /// A small one for the steps before it.
    preview: Texture,
}

impl Studio {
    fn open(options: &Options, resources: &Resources) -> Result<Self, Box<dyn Error>> {
        let device = open_device(options)?;
        let assets = Assets::new(
            layers(options, resources)?,
            &Background::for_this_machine()?,
            &ke_assets::Options { store: options.store.clone(), store_budget: 4 << 30, budget: 4 << 30 },
        );
        let target = |name, size: Extent| {
            device.create_texture(&TextureDesc {
                name,
                width: size.width,
                height: size.height,
                usage: TextureUsage::RENDER_TARGET,
                ..Default::default()
            })
        };
        let mut renderer = Renderer::new(&device, assets.clone(), Format::Rgba8Unorm)?;
        renderer.set_look(options.look)?;
        renderer.set_drawing_size(options.drawing);
        if let Some(folder) = &options.fsr {
            renderer.set_fsr(folder.clone());
        }
        renderer.set_surfaces(SurfaceBook::read(&content()?.join("surfaces"))?);
        for (field, json) in &options.settings {
            ke_reflect::write_part(renderer.remaster_settings_mut(), field, &Json::parse(json)?)?;
        }
        Ok(Self {
            workers: Workers::for_this_machine()?,
            graph: Graph::new(&device, Renderer::UPLOAD_BYTES)?,
            renderer,
            target: target("target", options.size)?,
            preview: target("preview", Extent::new(64, 36))?,
            assets,
            device,
        })
    }

    /// Opens a module, lets the game make its steps and draws the picture after the last one.
    fn take(
        &mut self,
        wanted: &Wanted,
        options: &Options,
        install: &Install,
    ) -> Result<(Picture, Option<Picture>), Box<dyn Error>> {
        let mut resources = install.resources().clone();
        resources.mount_module(wanted.module, None)?;
        self.assets.mount(layers(options, &resources)?);
        let content = Content::read(install.game(), Arc::new(install.talk_table()?), &resources)?;
        let mut world = World::new(1);
        module::begin(&mut world, &content);
        let player = module::add_player(&mut world, Object::new(Kind::Creature(Box::<Creature>::default()), "player"));
        module::open(&mut world, &content, &Destination::entry(wanted.module))?;
        let camera = camera(&wanted.camera, &self.assets)?;
        let look = |world: &World| {
            let mut snapshot = ke_game::snapshot(world, &content);
            snapshot.instances.retain(|instance| !options.without_player || instance.object != player);
            // A wanted camera goes first, but it sees as far as that of the game.
            if wanted.camera != "entry" {
                snapshot.camera = snapshot.camera.map(|own| Camera { range: own.range, ..camera });
            }
            snapshot
        };
        let mut output = Output::default();
        let mut step = |world: &mut World| ke_game::step(world, &content, &StepInput::default(), &mut output);
        // The first step puts the player into the area.
        if options.steps > 0 {
            step(&mut world);
        }
        let mut before = look(&world);
        // The first frames ask for what they need, until everything is there.
        loop {
            self.draw(&before, &before, -2.0, camera, None)?;
            if self.renderer.is_complete() {
                break;
            }
            if !self.assets.wait(Duration::from_secs(120)) {
                return Err("loading takes too long".into());
            }
        }
        // Lamps need up to a second until they shine with all their light.
        for seconds in [-1.0, 0.0] {
            self.draw(&before, &before, seconds, camera, None)?;
        }
        for _ in 1..options.steps {
            step(&mut world);
            let after = look(&world);
            self.draw(&before, &after, seconds(&after), camera, None)?;
            before = after;
        }
        let from = options.from.as_ref().map(|view| self::camera(view, &self.assets)).transpose()?.unwrap_or(camera);
        for frame in 0..options.frames {
            let share = frame as f32 / options.frames as f32;
            let moved = Camera {
                eye: from.eye.lerp(camera.eye, share),
                forward: from.forward.lerp(camera.forward, share).normalize(),
                ..camera
            };
            let mut after = before.clone();
            if options.live {
                step(&mut world);
                after = look(&world);
            }
            if options.from.is_some() {
                after.camera = after.camera.map(|own| Camera { range: own.range, ..moved });
            }
            self.draw(&before, &after, seconds(&after), moved, Some(options))?;
            before = after;
        }
        if options.from.is_some() {
            before.camera = before.camera.map(|own| Camera { range: own.range, ..camera });
        }
        let [picture, raw] = self.draw(&before, &before, seconds(&before), camera, Some(options))?;
        let picture = picture.ok_or("there is no picture")?;
        if options.times {
            // The graph knows the times of a frame when the third one after it starts.
            for _ in 0..3 {
                self.draw(&before, &before, seconds(&before), camera, Some(options))?;
            }
            for time in self.graph.times() {
                println!("{:>8.3} ms GPU {:>8.3} ms CPU  {}", ms(time.gpu), ms(time.cpu), time.name);
            }
        }
        for problem in self.assets.problems() {
            println!("{} {}: {}", problem.kind, problem.name, problem.text);
        }
        Ok((picture, raw))
    }

    /// Draws a frame. Returns it when it is the one with the options, and the texture that is wanted as it is.
    fn draw(
        &mut self,
        before: &Snapshot,
        after: &Snapshot,
        seconds: f32,
        camera: Camera,
        last: Option<&Options>,
    ) -> Result<[Option<Picture>; 2], Box<dyn Error>> {
        let target = if last.is_some() { &self.target } else { &self.preview };
        let size = last.map_or(Extent::new(64, 36), |options| options.size);
        let mut frame = self.graph.begin(self.renderer.frame_size(size))?;
        let output = frame.output(target);
        let shot = Shot { before, after, fraction: 1.0, camera, seconds };
        self.renderer.draw(&mut frame, &shot, output)?;
        if let Some(name) = last.and_then(|options| options.buffer.as_deref()) {
            let texture = frame.find_texture(name).ok_or(format!("the frame has no texture {name}"))?;
            frame.show(texture, output)?;
        }
        let picture = last.map(|_| frame.capture(output)).transpose()?;
        let raw = match last.and_then(|options| options.raw.as_deref()) {
            Some(name) => {
                let texture = frame.find_texture(name).ok_or(format!("the frame has no texture {name}"))?;
                Some(frame.capture(texture)?)
            }
            None => None,
        };
        frame.run(&self.workers)?;
        let wait = |capture: Option<Capture>| capture.map(Capture::wait).transpose();
        Ok([wait(picture)?, wait(raw)?])
    }
}

/// The time of the effects in a step.
fn seconds(snapshot: &Snapshot) -> f32 {
    snapshot.step as f32 / 60.0
}

/// The game, and for the Remaster our own content over it.
fn layers(options: &Options, resources: &Resources) -> Result<Layers, Box<dyn Error>> {
    let layers = Layers::new(resources.clone());
    Ok(if options.look == Look::Remaster { layers.with_folder(Layer::Remaster, content()?)? } else { layers })
}

/// The folder of our own content.
fn content() -> Result<PathBuf, Box<dyn Error>> {
    let here = std::env::var_os("CARGO_MANIFEST_DIR").ok_or("only `cargo run` knows where our own content is")?;
    Ok(Path::new(&here).join("../../content"))
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

fn open_device(options: &Options) -> Result<Device, Box<dyn Error>> {
    let sdk = Path::new(env!("KE_DIRECTX_SDK"));
    let warp = sdk.join("microsoft.direct3d.warp/build/native/bin/x64/d3d10warp.dll");
    Ok(Device::new(&DeviceDesc {
        adapter: if options.card { AdapterChoice::Fastest } else { AdapterChoice::Software(Some(warp)) },
        validation: options.validate,
        agility: Some(sdk.join("microsoft.direct3d.d3d12/build/native/bin/x64")),
        ..Default::default()
    })?)
}

/// The same views that the C++ engine has for `--capture-camera`.
fn camera(view: &str, assets: &Assets) -> Result<Camera, Box<dyn Error>> {
    let look = |eye: Vec3, at: Vec3, field_of_view| Camera {
        eye,
        forward: (at - eye).normalize(),
        up: Vec3::Z,
        field_of_view,
        ..Camera::default()
    };
    if view == "entry" {
        let file = assets.layers().find("module", ResType::IFO).ok_or("the module has no IFO")?;
        let ifo = Ifo::read(&Gff::read(&file.read()?)?.root, CodePage::Western);
        let (at, way) = (ifo.entry_position, ifo.entry_direction.extend(0.0).normalize());
        return Ok(look(at - way * 0.5 + Vec3::Z * 1.7, at + way * 6.0 + Vec3::Z * 1.2, 55.0));
    }
    let numbers = view.split(',').map(str::parse).collect::<Result<Vec<f32>, _>>()?;
    match numbers[..] {
        [a, b, c, d, e, f] => Ok(look(Vec3::new(a, b, c), Vec3::new(d, e, f), 55.0)),
        [a, b, c, d, e, f, degrees] => Ok(look(Vec3::new(a, b, c), Vec3::new(d, e, f), degrees)),
        _ => Err("a camera has six or seven numbers".into()),
    }
}
