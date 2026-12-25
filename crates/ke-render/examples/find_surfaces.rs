//! Lists the textures of a game that are in none of the lists in `content/surfaces/textures`, with the kind that the rule
//! gives them, or adds them there.
//!
//! `cargo run -p ke-render --example find_surfaces -- <folder of the game> [write=yes]`
//!
//! Writing also gives every file its usual form. What is in a list already stays as it is.

use std::collections::BTreeMap;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::{env, fs};

use ke_formats::Install;
use ke_reflect::json;
use ke_render::surfaces::{SurfaceBook, SurfaceList, SurfaceLooks, shown_textures};

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = env::args().skip(1);
    let install = Install::open(arguments.next().ok_or("which game?")?)?;
    let writes = match arguments.next().as_deref() {
        None => false,
        Some("write=yes") => true,
        Some(other) => return Err(format!("`{other}` isn't write=yes").into()),
    };
    let folder = Path::new("content/surfaces");
    let book = SurfaceBook::read(folder)?;
    let mut lists = BTreeMap::new();
    for entry in fs::read_dir(folder.join("textures"))? {
        let path = entry?.path();
        let list =
            SurfaceList::from_text(&fs::read_to_string(&path)?).map_err(|e| format!("{}: {e}", path.display()))?;
        lists.insert(path, list);
    }
    for (name, settings) in shown_textures(&install)? {
        if book.listed().contains_key(&name) {
            continue;
        }
        let kind = book.kind_of(&name, &settings);
        println!("{name}: {kind:?}");
        let path = list_for(&name, &lists).unwrap_or_else(|| folder.join("textures/others.json"));
        lists.entry(path).or_default().kinds.insert(name, kind);
    }
    if writes {
        let looks = folder.join("looks.json");
        let text = json::to_document(&SurfaceLooks::from_text(&fs::read_to_string(&looks)?)?);
        fs::write(looks, text)?;
        for (path, list) in &lists {
            fs::write(path, list.to_text())?;
        }
    }
    Ok(())
}

/// The list with the most textures of the same set, which is what their names start with.
fn list_for(name: &str, lists: &BTreeMap<PathBuf, SurfaceList>) -> Option<PathBuf> {
    let set = name.split_inclusive('_').next().unwrap_or(name);
    let counts =
        lists.iter().map(|(path, list)| (path, list.kinds.keys().filter(|name| name.starts_with(set)).count()));
    counts.filter(|(_, count)| *count > 0).max_by_key(|(_, count)| *count).map(|(path, _)| path.clone())
}
