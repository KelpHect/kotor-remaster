//! Compiles HLSL: from build scripts, and again while a development build runs.
//!
//! A shader is a file named `<name>.<stage>.hlsl` with an entry point called `main`, where the stage is `as`, `ms`,
//! `ps` or `cs`. [`compile_folder`] turns each into DXIL in `OUT_DIR` and writes `OUT_DIR/shaders.rs`, which holds one
//! `Shader` constant per file: `sky_view.cs.hlsl` becomes `SKY_VIEW_CS`. Those of a folder further down are in a module with
//! its name: `sky/view.cs.hlsl` becomes `sky::VIEW_CS`.
//!
//! A shader is compiled again only when it, a `.hlsli` file or the compiler has changed. So shaders can lie beside the Rust
//! code that uses them, although cargo then runs the build script after every change to that code.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::os::windows::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{LazyLock, Mutex};
use std::{env, fs, thread};

/// Everything it takes to compile a shader again while the program runs.
///
/// Its paths start at the folder of the workspace. So the same shader is described alike in every checkout, and checkouts can
/// share what was compiled with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ShaderSource {
    /// The file. Its name says the stage, as in `sky_view.cs.hlsl`.
    pub file: &'static str,
    /// Folders in which `#include` looks, besides the one of the file.
    pub includes: &'static [&'static str],
    /// The compiler, `dxc.exe`.
    pub compiler: &'static str,
}

/// Shader model of every shader. 6.6 is what the required hardware guarantees.
const MODEL: &str = "6_6";

/// How every shader is compiled.
const FLAGS: &[&str] = &["-HV", "2021", "-enable-16bit-types", "-O3", "-Qstrip_debug"];

/// Version folder names inside the SDK cache, pinned by `cargo xtask sdk`.
const DXC: &str = "microsoft.direct3d.dxc/build/native/bin/x64/dxc.exe";

/// Keeps Windows from opening a console for the compiler, which would lie over the game.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A shader file and what it compiles to.
struct Source {
    path: PathBuf,
    name: String,
    stage: &'static str,
    rust_stage: &'static str,
}

/// The shaders of a folder.
#[derive(Default)]
struct Folder {
    sources: Vec<Source>,
    /// Folders further down with shaders in them, by name.
    folders: BTreeMap<String, Folder>,
}

/// Where `cargo xtask sdk` unpacks the DirectX packages.
///
/// # Panics
///
/// Panics outside a build script.
pub fn sdk_folder() -> PathBuf {
    println!("cargo::rerun-if-env-changed=KE_DIRECTX_SDK");
    env::var_os("KE_DIRECTX_SDK").map_or_else(
        || {
            let [_, workspace] = folders();
            workspace.join(".cache/directx")
        },
        PathBuf::from,
    )
}

/// The folder of the crate that is being built, and that of its workspace.
fn folders() -> [PathBuf; 2] {
    let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
    let workspace = here.ancestors().nth(2).expect("crates lie two folders below the workspace").to_path_buf();
    [here, workspace]
}

/// The folder of the workspace in which the running program was built: the nearest one above it with a `Cargo.lock`.
fn workspace() -> &'static Path {
    static FOLDER: LazyLock<PathBuf> = LazyLock::new(|| {
        let program = env::current_exe().unwrap_or_default();
        let folder = program.ancestors().find(|folder| folder.join("Cargo.lock").is_file());
        folder.map(Path::to_path_buf).unwrap_or_default()
    });
    &FOLDER
}

/// Compiles every shader in `folder` and the folders below it, and writes the module that embeds them.
///
/// A shader may include files from `includes` and from beside itself. `shader_type` is the path of `ke_gpu::Shader` as the
/// including crate sees it.
///
/// # Panics
///
/// Panics with the compiler's messages when a shader doesn't compile, which is how a build script reports an error.
pub fn compile_folder(folder: &Path, includes: &[&Path], shader_type: &str) {
    println!("cargo::rerun-if-changed={}", folder.display());
    let mut headers = Vec::new();
    for include in includes {
        println!("cargo::rerun-if-changed={}", include.display());
        list_headers(include, &mut headers);
    }
    list_headers(folder, &mut headers);
    headers.sort();
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let tree = Folder::list(folder);
    let compiler = Compiler::new(includes, &headers);

    let mut waiting = Vec::new();
    tree.for_each(&out, &mut |source, target| waiting.push((source, target)));
    let (waiting, failures) = (Mutex::new(waiting), Mutex::new(Vec::new()));
    let threads = env::var("NUM_JOBS").ok().and_then(|jobs| jobs.parse().ok()).unwrap_or(4_usize);
    thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let next = || waiting.lock().expect("no thread panics with the list").pop();
                while let Some((source, target)) = next() {
                    if let Err(failure) = compiler.compile(source, &target) {
                        failures.lock().expect("no thread panics with the list").push(failure);
                    }
                }
            });
        }
    });
    let mut failures = failures.into_inner().expect("the threads are done");
    failures.sort();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));

    // The paths of this machine have no place in a program that others get.
    let remembers = env::var("PROFILE").is_ok_and(|profile| profile == "debug");
    let mut module = String::new();
    tree.write_module(shader_type, "", remembers.then_some(&compiler), &mut module);
    fs::write(out.join("shaders.rs"), module).expect("OUT_DIR is writable");
}

/// Compiles the root signature that `macro_name` defines in `file` to `OUT_DIR/<stem>.rootsig`.
///
/// # Panics
///
/// Panics with the compiler's messages when it doesn't compile.
pub fn compile_root_signature(file: &Path, macro_name: &str) {
    println!("cargo::rerun-if-changed={}", file.display());
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let target = out.join(file.with_extension("rootsig").file_name().expect("the file has a name"));
    if let Err(message) = Compiler::new(&[], &[]).run(file, "rootsig_1_1", macro_name, &target) {
        panic!("\n{message}");
    }
}

impl ShaderSource {
    /// Where the file lies.
    #[must_use]
    pub fn path(&self) -> PathBuf {
        workspace().join(self.file)
    }

    /// The folders in `includes`.
    pub fn include_folders(&self) -> impl Iterator<Item = PathBuf> {
        self.includes.iter().map(|folder| workspace().join(folder))
    }

    /// Compiles the file as it is now, and returns the DXIL.
    ///
    /// # Errors
    ///
    /// Returns the compiler's messages.
    pub fn compile(&self) -> Result<Vec<u8>, String> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let file = self.path();
        let stage = file.file_stem().and_then(|name| Path::new(name).extension()).and_then(OsStr::to_str);
        let profile = format!("{}_{MODEL}", stage.ok_or_else(|| format!("{}: the name has no stage", self.file))?);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let target = env::temp_dir().join(format!("ke-shader-{}-{number}.dxil", std::process::id()));
        let includes: Vec<PathBuf> = self.include_folders().collect();
        let includes: Vec<&Path> = includes.iter().map(PathBuf::as_path).collect();
        let compiler = Compiler { program: self.compiler.into(), includes: &includes, surroundings: 0 };
        compiler.run(&file, &profile, "main", &target)?;
        let dxil = fs::read(&target).map_err(|error| format!("{}: {error}", target.display()));
        // If this fails, a small file stays in the folder for such things.
        let _ = fs::remove_file(&target);
        dxil
    }
}

/// The files in a folder and the folders in it, each in the order of their names.
fn entries(folder: &Path) -> [Vec<PathBuf>; 2] {
    let list = fs::read_dir(folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
    let mut paths: Vec<PathBuf> = list.map(|entry| entry.expect("a readable folder entry").path()).collect();
    paths.sort();
    let (folders, files) = paths.into_iter().partition(|path| path.is_dir());
    [files, folders]
}

/// All files that shaders can include, in a folder and those below it.
fn list_headers(folder: &Path, headers: &mut Vec<PathBuf>) {
    let [files, folders] = entries(folder);
    headers.extend(files.into_iter().filter(|file| file.extension().is_some_and(|extension| extension == "hlsli")));
    folders.iter().for_each(|folder| list_headers(folder, headers));
}

impl Folder {
    fn list(folder: &Path) -> Self {
        let [files, folders] = entries(folder);
        let below = folders.iter().filter_map(|folder| {
            let name = folder.file_name()?.to_str()?.to_owned();
            Some((name, Self::list(folder))).filter(|(_, below)| !below.is_empty())
        });
        Self { sources: files.into_iter().filter_map(Source::of).collect(), folders: below.collect() }
    }

    fn is_empty(&self) -> bool {
        self.sources.is_empty() && self.folders.is_empty()
    }

    /// Hands out every shader with the file it compiles to.
    fn for_each<'a>(&'a self, out: &Path, visit: &mut impl FnMut(&'a Source, PathBuf)) {
        for source in &self.sources {
            visit(source, out.join(source.compiled_name()));
        }
        for (name, folder) in &self.folders {
            let out = out.join(name);
            fs::create_dir_all(&out).expect("OUT_DIR is writable");
            folder.for_each(&out, visit);
        }
    }

    /// With a compiler, every shader remembers how to compile it again.
    fn write_module(&self, shader_type: &str, place: &str, compiler: Option<&Compiler<'_>>, module: &mut String) {
        for source in &self.sources {
            let Source { name, stage, rust_stage, path } = source;
            let origin = compiler.map_or_else(|| "None".into(), |compiler| compiler.origin(path, shader_type));
            let constant = format!("{name}_{stage}").to_uppercase();
            write!(
                module,
                "/// `{place}{name}.{stage}.hlsl`\n\
                 #[allow(dead_code, reason = \"a program doesn't use every shader of the folder\")]\n\
                 pub static {constant}: {shader_type} = {shader_type} {{\n    \
                 name: \"{place}{name}.{stage}\",\n    stage: {shader_type}Stage::{rust_stage},\n    \
                 dxil: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{place}{}\")),\n    \
                 source: {origin},\n}};\n",
                source.compiled_name()
            )
            .expect("writing to a string");
        }
        for (name, folder) in &self.folders {
            let place = format!("{place}{name}/");
            writeln!(module, "/// The shaders in `{place}`.\npub mod {name} {{").expect("writing to a string");
            folder.write_module(shader_type, &place, compiler, module);
            module.push_str("}\n");
        }
    }
}

impl Source {
    fn of(path: PathBuf) -> Option<Self> {
        let file = path.file_name()?.to_str()?;
        let (name, stage) = file.strip_suffix(".hlsl")?.rsplit_once('.')?;
        let (stage, rust_stage) = match stage {
            "as" => ("as", "Amplification"),
            "ms" => ("ms", "Mesh"),
            "ps" => ("ps", "Pixel"),
            "cs" => ("cs", "Compute"),
            other => panic!("{file}: unknown shader stage `{other}`"),
        };
        Some(Self { name: name.to_owned(), stage, rust_stage, path })
    }

    fn compiled_name(&self) -> String {
        format!("{}.{}.dxil", self.name, self.stage)
    }
}

/// The compiler with what all shaders of a crate have in common.
struct Compiler<'a> {
    program: PathBuf,
    includes: &'a [&'a Path],
    /// Stands for the compiler and everything that a shader can include.
    surroundings: u64,
}

impl<'a> Compiler<'a> {
    fn new(includes: &'a [&'a Path], headers: &[PathBuf]) -> Self {
        let program = sdk_folder().join(DXC);
        let mut hasher = DefaultHasher::new();
        fs::metadata(&program).and_then(|file| file.modified()).ok().hash(&mut hasher);
        (MODEL, FLAGS).hash(&mut hasher);
        for header in headers {
            header.hash(&mut hasher);
            fs::read(header).unwrap_or_default().hash(&mut hasher);
        }
        Self { program, includes, surroundings: hasher.finish() }
    }

    /// Compiles a shader, unless the result of an earlier run is still right.
    fn compile(&self, source: &Source, target: &Path) -> Result<(), String> {
        let mut hasher = DefaultHasher::new();
        self.surroundings.hash(&mut hasher);
        fs::read(&source.path).map_err(|error| format!("{}: {error}", source.path.display()))?.hash(&mut hasher);
        let made_from = format!("{:016x}", hasher.finish());
        let note = target.with_extension("made_from");
        if target.exists() && fs::read_to_string(&note).is_ok_and(|before| before == made_from) {
            return Ok(());
        }
        let _ = fs::remove_file(&note);
        self.run(&source.path, &format!("{}_{MODEL}", source.stage), "main", target)?;
        fs::write(&note, made_from).map_err(|error| format!("{}: {error}", note.display()))
    }

    /// The Rust code of a shader's `source`.
    fn origin(&self, file: &Path, shader_type: &str) -> String {
        let [here, workspace] = folders();
        let from_workspace = |path: &Path| {
            let path = here.join(path);
            path.strip_prefix(&workspace).unwrap_or(&path).to_string_lossy().replace('\\', "/")
        };
        let includes: Vec<String> = self.includes.iter().map(|include| from_workspace(include)).collect();
        let (file, compiler) = (from_workspace(file), &self.program);
        format!("Some({shader_type}Source {{ file: {file:?}, includes: &{includes:?}, compiler: {compiler:?} }})")
    }

    fn run(&self, file: &Path, profile: &str, entry: &str, target: &Path) -> Result<(), String> {
        let mut command = Command::new(&self.program);
        command.creation_flags(CREATE_NO_WINDOW).args(["-nologo", "-WX", "-T", profile]);
        if !profile.starts_with("rootsig") {
            command.args(FLAGS);
        }
        command.args(["-E", entry, "-Fo"]).arg(target);
        for include in self.includes {
            command.arg("-I").arg(include);
        }
        let output = command.arg(file).output().map_err(|error| {
            let program = self.program.display();
            format!("{program}: {error}. Run `cargo xtask sdk` to fetch the DirectX packages.")
        })?;
        if output.status.success() {
            Ok(())
        } else {
            Err(format!("{}\n{}", file.display(), String::from_utf8_lossy(&output.stderr)))
        }
    }
}
