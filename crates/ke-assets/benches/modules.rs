//! Loads modules of the installed games twice: with an empty store, and from what that has left there.
//!
//! `cargo bench -p ke-assets --bench modules -- KOTOR_INSTALL [MODULE ...]`. The first argument is the variable that names
//! the folder of the game. Without modules it takes all. Each start is measured five times, and the fastest counts.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, Instant};
use std::{env, fs};

use ke_assets::{AnyHandle, Assets, Layers, Listing, Options, Priority, Progress, State, TextureFormat, module_assets};
use ke_formats::{Install, ResRef, Resources};
use ke_jobs::Background;

const STARTS: usize = 5;

fn main() {
    let arguments: Vec<String> = env::args().skip(1).filter(|argument| !argument.starts_with('-')).collect();
    let variable = arguments.first().map_or("KOTOR_INSTALL", String::as_str);
    let install = Install::open(env::var_os(variable).expect("the variable names the folder of the game"));
    let install = install.expect("a whole install");
    let modules = if arguments.len() > 1 { arguments[1..].to_vec() } else { all_modules(&install) };
    let store = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("modules {}", std::process::id()));
    let background = Background::for_this_machine().expect("threads start");
    println!("{} threads", background.threads());
    let mut missing: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for module in &modules {
        let mut game = install.resources().clone();
        if let Err(error) = game.mount_module(ResRef::new(module).expect("a short name"), None) {
            println!("{module}: {error}");
            continue;
        }
        let start = || Start::new(&game, &background, &store);
        let cold = (0..STARTS).map(|_| {
            let _ = fs::remove_dir_all(&store);
            start().time
        });
        let cold = cold.min().expect("more than none");
        let warm = (0..STARTS).map(|_| start().time).min().expect("more than none");
        let Start { assets, handles, .. } = start();
        assert_eq!(assets.usage().converted, 0, "all of it is in the store");
        let list = assets.list(&handles);
        let bytes = list.iter().map(|asset| asset.bytes).sum();
        println!(
            "{module}: {} assets, {:.1} MB, converted in {:.0} ms, loaded in {:.0} ms; {}",
            list.len(),
            megabytes(bytes),
            cold.as_secs_f32() * 1000.0,
            warm.as_secs_f32() * 1000.0,
            contents(&assets, &list),
        );
        for problem in assets.problems() {
            missing.entry(format!("{} {}: {}", problem.kind, problem.name, problem.text)).or_default().push(module);
        }
    }
    missing.iter().for_each(|(problem, modules)| println!("{problem} ({})", modules.join(" ")));
    let _ = fs::remove_dir_all(&store);
}

/// A start of the game that ends when the module is loaded.
struct Start {
    assets: Assets,
    handles: Vec<AnyHandle>,
    time: Duration,
}

impl Start {
    fn new(game: &Resources, background: &Background, store: &Path) -> Self {
        let options = Options { store: Some(store.into()), store_budget: 1 << 34, budget: 1 << 34 };
        let start = Instant::now();
        let assets = Assets::new(Layers::new(game.clone()), background, &options);
        let names = module_assets(game).expect("the module is whole");
        let handles = assets.ask_all(&names, Priority::Soon);
        assert!(assets.wait(Duration::from_secs(600)), "{assets:?}");
        Self { time: start.elapsed(), assets, handles }
    }
}

fn all_modules(install: &Install) -> Vec<String> {
    let files = fs::read_dir(install.root().join("modules")).expect("the game has modules");
    let names = files.filter_map(|file| file.ok()?.file_name().into_string().ok()).map(|name| name.to_lowercase());
    let mut modules: Vec<String> = names.filter_map(|name| Some(name.strip_suffix("_s.rim")?.to_owned())).collect();
    modules.sort_unstable();
    modules
}

fn megabytes(bytes: u64) -> f64 {
    bytes as f64 / f64::from(1 << 20)
}

/// What takes the space.
fn contents(assets: &Assets, list: &[Listing]) -> String {
    let mut kinds: BTreeMap<&str, (u32, u64)> = BTreeMap::new();
    let (mut meshlets, mut vertices, mut triangles) = (0, 0, 0);
    for asset in list.iter().filter(|asset| asset.progress == Progress::Ready) {
        let kind = match asset.kind {
            ke_assets::AssetKind::Texture => {
                let State::Ready(texture) = assets.get(assets.handle::<ke_assets::Texture>(&asset.name)) else {
                    continue;
                };
                match texture.format {
                    TextureFormat::Bc1 | TextureFormat::Bc3 | TextureFormat::Bc7 => "compressed textures",
                    _ if texture.settings.is_bump_map => "bump maps",
                    _ => "other textures",
                }
            }
            ke_assets::AssetKind::Model => {
                let State::Ready(model) = assets.get(assets.handle::<ke_assets::Model>(&asset.name)) else { continue };
                for mesh in &model.meshes {
                    meshlets += mesh.levels[0].count;
                    vertices += mesh.geometry.vertices;
                    triangles += mesh.levels[0].triangles;
                }
                "models"
            }
            ke_assets::AssetKind::Rig => "rigs",
            ke_assets::AssetKind::Shape => "shapes",
        };
        let (count, bytes) = kinds.entry(kind).or_default();
        (*count, *bytes) = (*count + 1, *bytes + asset.bytes);
    }
    let kinds: Vec<String> =
        kinds.iter().map(|(kind, (count, bytes))| format!("{count} {kind} {:.1} MB", megabytes(*bytes))).collect();
    format!("{}; {meshlets} meshlets, {vertices} vertices, {triangles} triangles", kinds.join(", "))
}
