//! Builds our own models, moons and planets from their sources. See docs/adr/0008-own-models.md.

use std::path::{Path, PathBuf};
use std::{env, fs, thread};

use ke_formats::{Sha256, png};
use ke_jobs::Workers;
use ke_reflect::json;
use ke_worlds::Moon;

use crate::{Result, root};

/// How many rows the maps of a moon have. The largest one fills some 600 pixels of a picture.
const MOON_ROWS: usize = 1024;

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
    Ok(())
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
    let mut found = Vec::new();
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.extension().is_some_and(|extension| extension == kind) {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}
