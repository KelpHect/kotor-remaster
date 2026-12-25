//! Repository chores that need more than one command.

use std::io::{Cursor, Read as _};
use std::path::Path;
use std::{env, fs, thread};

use anyhow::{Context as _, Result, bail, ensure};
use sha2::{Digest as _, Sha256};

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

fn main() -> Result<()> {
    match env::args().nth(1).as_deref() {
        Some("sdk") => fetch_sdk(),
        _ => bail!("usage: cargo xtask sdk    fetch the pinned DirectX packages into .cache/directx"),
    }
}

fn fetch_sdk() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().context("xtask lies inside the repository")?;
    let cache = root.join(".cache").join("directx");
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
    let mut bytes = Vec::new();
    ureq::get(&url).call().with_context(|| url.clone())?.into_body().into_reader().read_to_end(&mut bytes)?;
    let hash: String = Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
    ensure!(hash == *sha256, "{url} has hash {hash}, expected {sha256}");
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    // `extract` refuses entries that would land outside the folder.
    zip::ZipArchive::new(Cursor::new(bytes))?.extract(&folder)?;
    fs::write(stamp, version)?;
    println!("{name} {version} fetched");
    Ok(())
}
