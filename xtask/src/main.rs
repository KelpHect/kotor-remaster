//! Repository chores that need more than one command.

mod models;

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::{env, fs, thread};

use ke_formats::Sha256;

type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;

/// A NuGet package, pinned by version and by the hash of its file.
struct Package {
    name: &'static str,
    version: &'static str,
    sha256: &'static str,
}

const PACKAGES: [Package; 4] = [
    Package {
        name: "microsoft.direct3d.d3d12",
        version: "1.621.0",
        sha256: "560fb6b1904812529fb505a71840674ec1f34bbe48fba47729170370cdaf0141",
    },
    Package {
        name: "microsoft.direct3d.dxc",
        version: "1.10.2611.19",
        sha256: "df55c8830e00dbda9b43331bc9fded0c48f9429f5ca1a5349d8b5aac4bb22a9d",
    },
    Package {
        name: "microsoft.direct3d.warp",
        version: "1.0.23",
        sha256: "700769c2beeea43561f0a0e4337532fbd712be37db8a005ab72f17823f34f3f5",
    },
    Package {
        name: "microsoft.direct3d.directstorage",
        version: "1.4.0",
        sha256: "0838e7f71b14acfbd1ac7ecc5e943f6c95e4f4e679e8a67f8ff6e7c102414321",
    },
];

/// Files of AMD's FidelityFX SDK 2.4.0 with their hashes. crates/fsr-sys/README.md has their licence.
const FSR: [(&str, &str); 3] = [
    ("signedbin/amd_fidelityfx_loader_dx12.dll", "e2191d3c0828be45eb8affd4e3ec0378f2293adc345b772a7170edcf3b021ecb"),
    ("signedbin/amd_fidelityfx_upscaler_dx12.dll", "aad4fccccb29084a655f9a4f9f613bd22c8c03fb4a0f8840148cc6543b4ccace"),
    ("docs/license.md", "32357259b965d6a8001e9e508ba60eda6034027c5923a7d226ffbaff813c2bfb"),
];
/// The commit of the tag `v2.4.0`.
const FSR_COMMIT: &str = "7539ae8b6568ad29ed78a753404351daf3b5cca7";

const USAGE: &str = "\
usage: cargo xtask sdk              fetch the pinned DirectX packages into .cache/directx
       cargo xtask fsr              fetch the pinned libraries of AMD's upscaler into .cache/fsr
       cargo xtask models [WORD]    build our own models and worlds, or those with WORD in the name, into KE_MODELS or .cache/models";

fn main() -> ExitCode {
    let done = match env::args().nth(1).as_deref() {
        Some("sdk") => fetch_sdk(),
        Some("models") => models::build(env::args().nth(2).as_deref()),
        Some("fsr") => fetch_fsr(),
        _ => Err(USAGE.into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().expect("xtask lies inside the repository")
}

fn fetch_sdk() -> Result<()> {
    let cache = root().join(".cache").join("directx");
    fs::create_dir_all(&cache)?;
    thread::scope(|scope| {
        let jobs: Vec<_> = PACKAGES.iter().map(|package| scope.spawn(|| fetch(package, &cache))).collect();
        jobs.into_iter().try_for_each(|job| job.join().expect("a download thread doesn't panic"))
    })
}

fn fetch(package: &Package, cache: &Path) -> Result<()> {
    let Package { name, version, sha256 } = package;
    let folder = cache.join(name);
    let stamp = folder.join("version.txt");
    if fs::read_to_string(&stamp).is_ok_and(|have| have == *version) {
        println!("{name} {version} is up to date");
        return Ok(());
    }
    let url = format!("https://api.nuget.org/v3-flatcontainer/{name}/{version}/{name}.{version}.nupkg");
    let archive = cache.join(format!("{name}.{version}.nupkg"));
    download(&url, &archive, sha256)?;
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    fs::create_dir(&folder)?;
    // Only a package with the known hash gets this far, and tar refuses paths that lead out of the folder.
    run(system("tar.exe").arg("-xf").arg(&archive).arg("-C").arg(&folder))?;
    fs::remove_file(&archive)?;
    fs::write(stamp, version)?;
    println!("{name} {version} fetched");
    Ok(())
}

fn fetch_fsr() -> Result<()> {
    let cache = root().join(".cache").join("fsr");
    fs::create_dir_all(&cache)?;
    for (place, sha256) in FSR {
        let name = place.rsplit('/').next().unwrap_or(place);
        let file = cache.join(name);
        if fs::read(&file).is_ok_and(|bytes| Sha256::of(&bytes).to_string() == sha256) {
            println!("{name} is up to date");
            continue;
        }
        let from = "https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK";
        // It gets its name only once its hash is right.
        let new = cache.join(format!("{name}.new"));
        download(&format!("{from}/{FSR_COMMIT}/Kits/FidelityFX/{place}"), &new, sha256)?;
        fs::rename(&new, &file)?;
        println!("{name} fetched");
    }
    Ok(())
}

/// Fetches a file and throws it away again unless it has this hash.
fn download(url: &str, to: &Path, sha256: &str) -> Result<()> {
    let curl = ["--fail", "--silent", "--show-error", "--proto", "=https", "--retry", "3", "--output"];
    run(system("curl.exe").args(curl).arg(to).arg(url))?;
    let hash = Sha256::of(&fs::read(to)?).to_string();
    if hash != sha256 {
        fs::remove_file(to)?;
        return Err(format!("{url} has hash {hash}, expected {sha256}").into());
    }
    Ok(())
}

/// A program that comes with Windows, whatever else is on the path.
fn system(program: &str) -> Command {
    let windows = env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
    Command::new(windows.join("System32").join(program))
}

fn run(command: &mut Command) -> Result<()> {
    let output = command.output()?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!("{command:?}: {}\n{}", output.status, String::from_utf8_lossy(&output.stderr)).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lock_file_names_no_package_from_outside() {
        let lock = fs::read_to_string(root().join("Cargo.lock")).expect("the lock file is committed");
        let outside: Vec<&str> = lock
            .split("[[package]]")
            .filter(|package| package.contains("\nsource = "))
            .filter_map(|package| package.split('"').nth(1))
            .collect();
        assert!(
            outside.is_empty(),
            "write these ourselves or fork them, see docs/adr/0007-dependencies.md: {outside:?}"
        );
    }
}
