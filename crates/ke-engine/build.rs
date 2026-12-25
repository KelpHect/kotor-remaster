//! Puts the Direct3D runtime into the folder `D3D12` beside the program, so that every player has the same one.

use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    let sdk = ke_hlsl::sdk_folder();
    let runtime = sdk.join("microsoft.direct3d.d3d12/build/native/bin/x64");
    let mut files = vec![runtime.join("D3D12Core.dll")];
    if env::var("PROFILE").is_ok_and(|profile| profile == "debug") {
        // The debug layer and the software adapter are for developers and tests.
        files.push(runtime.join("d3d12SDKLayers.dll"));
        files.push(sdk.join("microsoft.direct3d.warp/build/native/bin/x64/d3d10warp.dll"));
    }
    let folder = program_folder().join("D3D12");
    fs::create_dir_all(&folder).unwrap_or_else(|error| panic!("{}: {error}", folder.display()));
    // For tests, whose program lies elsewhere.
    println!("cargo::rustc-env=KE_RUNTIME={}", folder.display());
    for file in files {
        let copy = folder.join(file.file_name().expect("each path names a file"));
        // Runs again when the SDK changes and when somebody deletes the copy.
        println!("cargo::rerun-if-changed={}", file.display());
        println!("cargo::rerun-if-changed={}", copy.display());
        // A running program holds its copy open. Leaving an equal one alone lets others build meanwhile.
        if !same(&file, &copy) {
            fs::copy(&file, &copy).unwrap_or_else(|error| {
                panic!("{} to {}: {error}. Run `cargo xtask sdk` to fetch it.", file.display(), copy.display())
            });
        }
    }
}

/// The folder cargo puts the finished program into: the one that holds `build`, where this script's own output goes.
fn program_folder() -> PathBuf {
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let build = out.ancestors().find(|folder| folder.ends_with("build")).expect("OUT_DIR lies in the folder `build`");
    build.parent().expect("`build` lies in a folder").to_path_buf()
}

fn same(a: &Path, b: &Path) -> bool {
    fs::read(b).is_ok_and(|have| fs::read(a).is_ok_and(|want| want == have))
}
