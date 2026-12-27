//! Builds our own models, moons and planets from their sources. See docs/adr/0008-own-models.md.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs, thread};

use ke_formats::{Sha256, png};
use ke_jobs::Workers;
use ke_reflect::json;
use ke_worlds::Moon;

use crate::{Result, root};

/// How many rows the maps of a moon have. The largest one fills some 600 pixels of a picture.
const MOON_ROWS: usize = 1024;

/// The version whose results we know. Another one may give other models from the same source.
const BLENDER: (&str, &str) = ("Blender 5.3.1", r"C:\Program Files\Blender Foundation\Blender 5.3\blender.exe");

/// Builds everything whose source has changed since the last time. With a word, only what has it in its name.
pub fn build(word: Option<&str>) -> Result<()> {
    let out = env::var_os("KE_MODELS").map_or_else(|| root().join(".cache").join("models"), PathBuf::from);
    // The machine has other work to do.
    let workers = Workers::new(thread::available_parallelism()?.get() / 3)?;
    let tool = files(&root().join("crates/ke-worlds/src"), "rs")?;
    for source in files(&root().join("content/worlds"), "json")? {
        let name = source.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if word.is_some_and(|word| !name.contains(word)) {
            continue;
        }
        let folder = out.join("worlds");
        make(&folder, &name, tool.iter().chain([&source]), || {
            let moon: Moon = json::from_document(&fs::read_to_string(&source)?)?;
            let maps = moon.build(&workers, MOON_ROWS);
            let size = [maps.rows as u32 * 2, maps.rows as u32];
            png::write(&folder.join(format!("{name}_color.png")), size, maps.color.as_flattened())?;
            png::write_gray16(&folder.join(format!("{name}_height.png")), size, &maps.height)?;
            let about = format!(
                "{{\"radius_km\": {}, \"lowest_m\": {:.0}, \"highest_m\": {:.0}}}\n",
                moon.radius, maps.lowest, maps.highest
            );
            Ok(fs::write(folder.join(format!("{name}.json")), about)?)
        })?;
    }
    let sources = root().join("models");
    let kit = files(&sources.join("kit"), "py")?;
    for place in folders(&sources)? {
        for source in files(&place, "py")? {
            let name = source.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            if place.ends_with("kit") || word.is_some_and(|word| !name.contains(word)) {
                continue;
            }
            let folder = out.join(place.file_name().unwrap_or_default());
            let built = files(&place, "sculta")?;
            make(&folder, &name, kit.iter().chain(&built).chain([&source]), || blender(&source, &folder))?;
        }
    }
    Ok(())
}

/// Lets a script make models. Never on the graphics card: other programs need it, and results would depend on it.
fn blender(script: &Path, out: &Path) -> Result<()> {
    let (version, usual) = BLENDER;
    let program = env::var_os("KE_BLENDER").map_or_else(|| PathBuf::from(usual), PathBuf::from);
    let have = Command::new(&program).arg("--version").output().map_err(|error| format!("{version}: {error}"))?;
    if !String::from_utf8_lossy(&have.stdout).starts_with(version) {
        return Err(format!("{} isn't {version}", program.display()).into());
    }
    // Without the factory settings the user's own would have a say.
    let done = Command::new(program)
        .args(["--background", "--factory-startup", "-t", "6", "--python-exit-code", "3", "--python"])
        .arg(script)
        .arg("--")
        .arg(out)
        .output()?;
    let said = String::from_utf8_lossy(&done.stdout);
    for line in said.lines().filter(|line| line.starts_with("MODEL ")) {
        println!("{line}");
    }
    if done.status.success() {
        return Ok(());
    }
    Err(format!("{}\n{said}{}", done.status, String::from_utf8_lossy(&done.stderr)).into())
}

/// Runs `work` unless the result in `folder` was made from exactly these files.
fn make<'a>(
    folder: &Path,
    name: &str,
    from: impl Iterator<Item = &'a PathBuf>,
    work: impl FnOnce() -> Result<()>,
) -> Result<()> {
    let mut bytes = Vec::new();
    for path in from {
        bytes.extend(fs::read(path)?);
    }
    let hash = Sha256::of(&bytes).to_string();
    let stamp = folder.join(format!("{name}.stamp"));
    if fs::read_to_string(&stamp).is_ok_and(|have| have == hash) {
        return Ok(());
    }
    fs::create_dir_all(folder)?;
    work().map_err(|error| format!("{name}: {error}"))?;
    fs::write(stamp, hash)?;
    println!("{name} built");
    Ok(())
}

/// The files of a kind in a folder, in the order of their names.
fn files(folder: &Path, kind: &str) -> Result<Vec<PathBuf>> {
    entries(folder, |path| path.extension().is_some_and(|extension| extension == kind))
}

fn folders(folder: &Path) -> Result<Vec<PathBuf>> {
    entries(folder, Path::is_dir)
}

fn entries(folder: &Path, wanted: impl Fn(&Path) -> bool) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if wanted(&path) {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}
