//! The areas of a game, for the tools that go through all of them.

use std::collections::BTreeSet;
use std::error::Error;
use std::fs;

use ke_formats::gff::Gff;
use ke_formats::{Install, ResId, ResRef, ResType, Resources};

/// Calls `look` for every area, or for the one that is wanted: with the files of its module, the name of the module and the
/// name of the area.
pub fn visit(
    install: &Install,
    wanted: Option<ResRef>,
    mut look: impl FnMut(&Resources, &str, ResRef) -> Result<(), Box<dyn Error>>,
) -> Result<(), Box<dyn Error>> {
    let mut seen = BTreeSet::new();
    let mut modules: Vec<ResRef> = modules(install)?.into_iter().collect();
    // Most modules are named after their area.
    modules.sort_by_key(|module| wanted.is_some_and(|wanted| !module.as_str().contains(wanted.as_str())));
    for module in modules {
        let mut resources = install.resources().clone();
        resources.mount_module(module, None)?;
        for area in areas(&resources) {
            if wanted.is_none_or(|wanted| wanted == area) && seen.insert(area) {
                look(&resources, module.as_str(), area)?;
            }
        }
        if wanted.is_some() && !seen.is_empty() {
            return Ok(());
        }
    }
    // Some areas belong to no module: they were cut from the game.
    for area in install.resources().names(ResType::LYT) {
        if wanted.is_none_or(|wanted| wanted == area) && seen.insert(area) {
            look(install.resources(), "none", area)?;
        }
    }
    Ok(())
}

/// The names of all modules. Their files can have an ending that says what is in them.
fn modules(install: &Install) -> Result<BTreeSet<ResRef>, Box<dyn Error>> {
    let mut modules = BTreeSet::new();
    for entry in fs::read_dir(install.root().join("modules"))? {
        let path = entry?.path();
        let name = path.file_stem().map(|name| name.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        modules.extend(ResRef::new(name.trim_end_matches("_s").trim_end_matches("_dlg")));
    }
    Ok(modules)
}

/// The areas of the mounted module.
fn areas(resources: &Resources) -> Vec<ResRef> {
    let info = ResRef::new("module").and_then(|name| resources.read(ResId::new(name, ResType::IFO)).ok());
    let info = info.and_then(|file| Gff::read(&file).ok());
    let areas = info.iter().flat_map(|info| info.root.list("Mod_Area_list"));
    areas.filter_map(|area| area.resref("Area_Name")).collect()
}
