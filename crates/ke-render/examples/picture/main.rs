//! Draws a picture of a module without a window: `cargo run -p ke-render --example picture -- --help`.

mod png;

use std::error::Error;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use ke_assets::{Assets, Layers};
use ke_formats::gff::Gff;
use ke_formats::ifo::Ifo;
use ke_formats::{CodePage, Install, ResRef, ResType};
use ke_frame::{Camera, DrawList, StepInput};
use ke_game::area::Destination;
use ke_game::object::{Creature, Kind, Object};
use ke_game::{Content, Output, World, module};
use ke_gpu::{AdapterChoice, Device, DeviceDesc, Format, TextureDesc, TextureUsage, Validation};
use ke_graph::{Extent, Graph};
use ke_jobs::{Background, Workers};
use ke_math::Vec3;
use ke_render::{Renderer, Shot};

const USAGE: &str = "\
Draws a picture of a module without a window.

  --module <name>         the module, such as end_m01aa
  --out <file.png>        where the picture goes
  --camera <view>         entry, or x,y,z,at_x,at_y,at_z[,degrees]; entry when left out
  --size <w>x<h>          1280x720 when left out
  --steps <n>             steps of 1/60 s that the game makes before the picture; 0 when left out
  --install <folder>      the game; KOTOR_INSTALL when left out
  --card                  use the graphics card instead of the software adapter
  --validate              check everything that Direct3D can check
  --times                 say how long each pass took";

struct Options {
    module: ResRef,
    out: PathBuf,
    camera: String,
    size: Extent,
    steps: u32,
    install: PathBuf,
    card: bool,
    validate: bool,
    times: bool,
}

impl Options {
    fn parse() -> Result<Self, Box<dyn Error>> {
        let mut options = Self {
            module: ResRef::default(),
            out: PathBuf::new(),
            camera: "entry".into(),
            size: Extent::new(1280, 720),
            steps: 0,
            install: std::env::var_os("KOTOR_INSTALL").unwrap_or_default().into(),
            card: false,
            validate: false,
            times: false,
        };
        let mut arguments = std::env::args().skip(1);
        while let Some(name) = arguments.next() {
            let mut value = || arguments.next().ok_or(format!("{name} needs a value"));
            match name.as_str() {
                "--module" => options.module = ResRef::new(&value()?).ok_or("not the name of a module")?,
                "--out" => options.out = value()?.into(),
                "--camera" => options.camera = value()?,
                "--size" => {
                    let size = value()?;
                    let (width, height) = size.split_once('x').ok_or("the size is <width>x<height>")?;
                    options.size = Extent::new(width.parse()?, height.parse()?);
                }
                "--steps" => options.steps = value()?.parse()?,
                "--install" => options.install = value()?.into(),
                "--card" => options.card = true,
                "--validate" => options.validate = true,
                "--times" => options.times = true,
                "--help" => return Err(USAGE.into()),
                _ => return Err(format!("there is no option {name}\n\n{USAGE}").into()),
            }
        }
        if options.module.is_empty() || options.out.as_os_str().is_empty() {
            return Err(USAGE.into());
        }
        Ok(options)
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
    let mut resources = install.resources().clone();
    resources.mount_module(options.module, None)?;
    let content = Content::read(install.game(), Arc::new(install.talk_table()?), &resources)?;
    let mut world = World::new(1);
    module::begin(&mut world, &content);
    module::add_player(&mut world, Object::new(Kind::Creature(Box::<Creature>::default()), "player"));
    module::open(&mut world, &content, &Destination::entry(options.module))?;
    let mut output = Output::default();
    for _ in 0..options.steps {
        ke_game::step(&mut world, &content, &StepInput::default(), &mut output);
    }
    let snapshot = ke_game::snapshot(&world, &content);

    let device = open_device(&options)?;
    let workers = Workers::for_this_machine()?;
    let assets = Assets::new(
        Layers::new(resources),
        &Background::for_this_machine()?,
        &ke_assets::Options { store: None, budget: 4 << 30 },
    );
    let mut graph = Graph::new(&device, Renderer::UPLOAD_BYTES)?;
    let mut renderer = Renderer::new(&device, assets.clone(), Format::Rgba8Unorm)?;
    let target = device.create_texture(&TextureDesc {
        name: "target",
        width: options.size.width,
        height: options.size.height,
        usage: TextureUsage::RENDER_TARGET,
        ..Default::default()
    })?;
    let shot = Shot {
        before: &snapshot,
        after: &snapshot,
        fraction: 1.0,
        camera: camera(&options, &assets)?,
        interface: &DrawList::default(),
        seconds: options.steps as f32 / 60.0,
    };
    // The first frames ask for what they need. The picture is that of the first one with everything in it, and one more to
    // measure when nothing is brought to the card.
    let mut complete = 0;
    let picture = loop {
        let mut frame = graph.begin(options.size)?;
        let output = frame.output(&target);
        renderer.draw(&mut frame, &shot, output)?;
        complete += u32::from(renderer.is_complete());
        let capture = (complete == 5).then(|| frame.capture(output)).transpose()?;
        frame.run(&workers)?;
        if let Some(capture) = capture {
            break capture.wait()?;
        }
        if !assets.wait(Duration::from_secs(120)) {
            return Err("loading takes too long".into());
        }
    };
    if options.times {
        for time in graph.times() {
            println!("{:>8.3} ms GPU {:>8.3} ms CPU  {}", ms(time.gpu), ms(time.cpu), time.name);
        }
    }
    for problem in assets.problems() {
        println!("{} {}: {}", problem.kind, problem.name, problem.text);
    }
    png::save(&options.out, [options.size.width, options.size.height], &picture.texels)?;
    device.wait_idle()?;
    let mistakes: Vec<_> = device.take_messages().into_iter().filter(|message| message.is_problem).collect();
    mistakes.iter().for_each(|mistake| println!("{}", mistake.text));
    if mistakes.is_empty() { Ok(()) } else { Err(format!("{} validation messages", mistakes.len()).into()) }
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

fn open_device(options: &Options) -> Result<Device, Box<dyn Error>> {
    let sdk = PathBuf::from(env!("KE_DIRECTX_SDK"));
    let warp = sdk.join("microsoft.direct3d.warp/build/native/bin/x64/d3d10warp.dll");
    Ok(Device::new(&DeviceDesc {
        adapter: if options.card { AdapterChoice::Fastest } else { AdapterChoice::Software(Some(warp)) },
        validation: if options.validate { Validation::CallsAndShaders } else { Validation::Off },
        agility: Some(sdk.join("microsoft.direct3d.d3d12/build/native/bin/x64")),
        ..Default::default()
    })?)
}

/// The same views that the C++ engine has for `--capture-camera`.
fn camera(options: &Options, assets: &Assets) -> Result<Camera, Box<dyn Error>> {
    let look = |eye: Vec3, at: Vec3, field_of_view| Camera {
        eye,
        forward: (at - eye).normalize(),
        up: Vec3::Z,
        field_of_view,
    };
    if options.camera == "entry" {
        let file = assets.layers().find("module", ResType::IFO).ok_or("the module has no IFO")?;
        let ifo = Ifo::read(&Gff::read(&file.read()?)?.root, CodePage::Western);
        let (at, way) = (ifo.entry_position, ifo.entry_direction.extend(0.0).normalize());
        return Ok(look(at - way * 0.5 + Vec3::Z * 1.7, at + way * 6.0 + Vec3::Z * 1.2, 55.0));
    }
    let numbers = options.camera.split(',').map(str::parse).collect::<Result<Vec<f32>, _>>()?;
    match numbers[..] {
        [a, b, c, d, e, f] => Ok(look(Vec3::new(a, b, c), Vec3::new(d, e, f), 55.0)),
        [a, b, c, d, e, f, degrees] => Ok(look(Vec3::new(a, b, c), Vec3::new(d, e, f), degrees)),
        _ => Err("a camera has six or seven numbers".into()),
    }
}
