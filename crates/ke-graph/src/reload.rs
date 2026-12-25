use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use ke_gpu::{Device, RemadePipelines, ShaderSource};
use ke_jobs::{Background, Requests};

use crate::Graph;

/// Looks for changed shaders in the background, one look after the other.
#[derive(Debug)]
pub(crate) struct Reload {
    looks: Requests<(Watch, RemadePipelines)>,
    /// Here between two looks, and with the thread that looks meanwhile.
    watch: Option<Watch>,
    last_look: Instant,
}

/// The files as they were at the last look.
#[derive(Debug)]
struct Watch {
    /// When the program was built. Files that changed after that are newer than the shaders in it.
    built: SystemTime,
    changed: HashMap<ShaderSource, SystemTime>,
}

/// Time between two looks. Short enough to seem immediate to whoever saves a file.
const PAUSE: Duration = Duration::from_millis(200);

/// Compilers that run at the same time. Few enough to leave the frame its cores.
const COMPILERS: usize = 4;

impl Graph {
    /// From now on compiles a shader anew when its file changes, on the `background` threads, and draws with it as soon as
    /// it is ready. The pipelines change between two frames. When a file has mistakes, the log gets the compiler's messages
    /// and everything stays as it is.
    ///
    /// Only for development builds: the shaders of a release build don't know their files, so nothing ever changes there.
    pub fn watch_shaders(&mut self, background: &Background) {
        let program = std::env::current_exe().and_then(|program| program.metadata()?.modified());
        let watch = Watch { built: program.unwrap_or_else(|_| SystemTime::now()), changed: HashMap::new() };
        self.reload = Some(Reload { looks: background.requests(), watch: Some(watch), last_look: Instant::now() });
    }
}

impl Reload {
    /// Uses what is ready, and starts the next look when it is time. Called between two frames.
    pub(crate) fn step(&mut self, device: &Device) {
        if let Some((watch, remade)) = self.looks.take_ready() {
            if remade.count() > 0 {
                ke_log::info!("{} pipelines have new shaders", remade.count());
            }
            for (pipeline, error) in &remade.refused {
                ke_log::error!("the pipeline {pipeline:?} keeps its old shaders: {error}");
            }
            remade.apply();
            self.watch = Some(watch);
            self.last_look = Instant::now();
        }
        if self.last_look.elapsed() >= PAUSE
            && let Some(watch) = self.watch.take()
        {
            let device = device.clone();
            self.looks.ask(move || watch.look(&device));
        }
    }
}

impl Watch {
    /// Compiles what has changed since the last look, and makes the pipelines anew that use it.
    fn look(mut self, device: &Device) -> (Self, RemadePipelines) {
        let mut folders = HashMap::new();
        let mut changed = Vec::new();
        for source in device.watch_list() {
            // A file may be gone for a moment while an editor replaces it. The next look finds it again.
            let Some(time) = last_change(&source, &mut folders) else { continue };
            let known = self.changed.insert(source, time);
            if known.map_or(time > self.built, |known| time != known) {
                changed.push(source);
            }
        }
        let mut compiled = Vec::new();
        for some in changed.chunks(COMPILERS) {
            thread::scope(|scope| {
                let running: Vec<_> = some.iter().map(|source| scope.spawn(|| source.compile())).collect();
                for (source, running) in some.iter().zip(running) {
                    match running.join().expect("starting the compiler doesn't panic") {
                        Ok(dxil) => compiled.push((*source, dxil)),
                        Err(messages) => ke_log::error!("a shader keeps its old version: {messages}"),
                    }
                }
            });
        }
        let remade = device.remake_pipelines(compiled);
        (self, remade)
    }
}

/// When a shader changed last: its own file, or any file it could include. `folders` remembers what was found in each
/// folder during this look.
fn last_change(source: &ShaderSource, folders: &mut HashMap<PathBuf, Option<SystemTime>>) -> Option<SystemTime> {
    let file = Path::new(source.file);
    let own = file.metadata().ok()?.modified().ok()?;
    let could_include = file.parent().into_iter().chain(source.includes.iter().map(Path::new));
    let included =
        could_include.filter_map(|folder| *folders.entry(folder.into()).or_insert_with_key(|folder| newest(folder)));
    Some(included.fold(own, SystemTime::max))
}

/// The last change of any `.hlsli` file in a folder and those below it.
fn newest(folder: &Path) -> Option<SystemTime> {
    let changes = fs::read_dir(folder).ok()?.filter_map(|entry| {
        let entry = entry.ok()?;
        let path = entry.path();
        if entry.file_type().ok()?.is_dir() {
            newest(&path)
        } else {
            let included = path.extension().is_some_and(|extension| extension == "hlsli");
            included.then(|| entry.metadata().ok()?.modified().ok()).flatten()
        }
    });
    changes.max()
}
