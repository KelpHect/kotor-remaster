//! Compiles HLSL from build scripts.
//!
//! A shader is a file named `<name>.<stage>.hlsl` with an entry point called `main`, where the stage is `as`, `ms`,
//! `ps` or `cs`. [`compile_folder`] turns each into DXIL in `OUT_DIR` and writes `OUT_DIR/shaders.rs`, which holds one
//! `Shader` constant per file: `sky_view.cs.hlsl` becomes `SKY_VIEW_CS`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, thread};

/// Shader model of every shader. 6.6 is what the required hardware guarantees.
const MODEL: &str = "6_6";

/// Version folder names inside the SDK cache, pinned by `cargo xtask sdk`.
const DXC: &str = "microsoft.direct3d.dxc/build/native/bin/x64/dxc.exe";

/// A shader file and what it compiles to.
struct Source {
    path: PathBuf,
    name: String,
    stage: &'static str,
    rust_stage: &'static str,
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
            let here = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"));
            here.ancestors().nth(2).expect("crates lie two folders below the workspace").join(".cache/directx")
        },
        PathBuf::from,
    )
}

/// Compiles every shader in `folder` and writes the module that embeds them.
///
/// `shader_type` is the path of `ke_gpu::Shader` as the including crate sees it.
///
/// # Panics
///
/// Panics with the compiler's messages when a shader doesn't compile, which is how a build script reports an error.
pub fn compile_folder(folder: &Path, includes: &[&Path], shader_type: &str) {
    println!("cargo::rerun-if-changed={}", folder.display());
    for include in includes {
        println!("cargo::rerun-if-changed={}", include.display());
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let sources = list(folder);
    let failures: Vec<String> = thread::scope(|scope| {
        let jobs: Vec<_> = sources
            .iter()
            .map(|source| {
                let target = out.join(format!("{}.{}.dxil", source.name, source.stage));
                let profile = format!("{}_{MODEL}", source.stage);
                scope.spawn(move || run_dxc(&source.path, &profile, "main", &target, includes))
            })
            .collect();
        jobs.into_iter().filter_map(|job| job.join().expect("a compile thread doesn't panic").err()).collect()
    });
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    let mut module = String::new();
    for Source { name, stage, rust_stage, .. } in &sources {
        let constant = format!("{name}_{stage}").to_uppercase();
        write!(
            module,
            "/// `{name}.{stage}.hlsl`\n\
             #[allow(dead_code, reason = \"a program doesn't use every shader of the folder\")]\n\
             pub static {constant}: {shader_type} = {shader_type} {{\n    \
             name: \"{name}.{stage}\",\n    stage: {shader_type}Stage::{rust_stage},\n    \
             dxil: include_bytes!(concat!(env!(\"OUT_DIR\"), \"/{name}.{stage}.dxil\")),\n}};\n",
        )
        .expect("writing to a string");
    }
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
    if let Err(message) = run_dxc(file, "rootsig_1_1", macro_name, &target, &[]) {
        panic!("\n{message}");
    }
}

fn list(folder: &Path) -> Vec<Source> {
    let mut sources: Vec<Source> = fs::read_dir(folder)
        .unwrap_or_else(|error| panic!("{}: {error}", folder.display()))
        .filter_map(|entry| {
            let path = entry.expect("a readable folder entry").path();
            let file = path.file_name()?.to_str()?;
            let (name, stage) = file.strip_suffix(".hlsl")?.rsplit_once('.')?;
            let (stage, rust_stage) = match stage {
                "as" => ("as", "Amplification"),
                "ms" => ("ms", "Mesh"),
                "ps" => ("ps", "Pixel"),
                "cs" => ("cs", "Compute"),
                other => panic!("{file}: unknown shader stage `{other}`"),
            };
            Some(Source { name: name.to_owned(), stage, rust_stage, path })
        })
        .collect();
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    sources
}

fn run_dxc(file: &Path, profile: &str, entry: &str, target: &Path, includes: &[&Path]) -> Result<(), String> {
    let dxc = sdk_folder().join(DXC);
    let mut command = Command::new(&dxc);
    command.args(["-nologo", "-WX", "-T", profile]);
    if !profile.starts_with("rootsig") {
        command.args(["-HV", "2021", "-enable-16bit-types", "-O3", "-Qstrip_debug"]);
    }
    command.args(["-E", entry, "-Fo"]).arg(target);
    for include in includes {
        command.arg("-I").arg(include);
    }
    let output = command
        .arg(file)
        .output()
        .map_err(|error| format!("{}: {error}. Run `cargo xtask sdk` to fetch the DirectX packages.", dxc.display()))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(format!("{}\n{}", file.display(), String::from_utf8_lossy(&output.stderr)))
    }
}
