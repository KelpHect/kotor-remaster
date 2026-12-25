//! Lists the water of a game, or writes the file of every area that has none yet.
//!
//! `cargo run -p ke-render --example find_water -- <folder of the game> [area=m26ac] [write=yes]`
//!
//! It takes the files in `content/water` where there are any, and searches the files of the game for the other areas.

use std::collections::BTreeSet;
use std::error::Error;
use std::path::Path;
use std::{env, fs};

use ke_assets::Layers;
use ke_formats::gff::Gff;
use ke_formats::{Install, ResId, ResRef, ResType, Resources};
use ke_math::Vec3;
use ke_render::water::{AreaWater, Kind, MeshName, Part, Scenery, survey};

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = env::args().skip(1);
    let install = Install::open(arguments.next().ok_or("which game?")?)?;
    let folder = Path::new("content/water");
    let (mut wanted, mut writes) = (None, false);
    for argument in arguments {
        match argument.split_once('=') {
            Some(("area", area)) => wanted = Some(ResRef::new(area).ok_or("not the name of an area")?),
            Some(("write", "yes")) => writes = true,
            _ => return Err(format!("`{argument}` is neither area=... nor write=yes").into()),
        }
    }
    let mut seen = BTreeSet::new();
    let mut visit = |resources: &Resources, module: &str, area: ResRef| -> Result<(), Box<dyn Error>> {
        if !seen.insert(area) || wanted.is_some_and(|wanted| wanted != area) {
            return Ok(());
        }
        let scenery = Scenery::read(&Layers::new(resources.clone()), area)?;
        let file = folder.join(format!("{area}.json"));
        if !writes {
            let water =
                if file.exists() { AreaWater::from_text(&fs::read_to_string(file)?)? } else { survey(&scenery) };
            list(&scenery, &water, module, area);
        } else if file.exists() {
            // It keeps what is in it and gets the usual form.
            let water =
                AreaWater::from_text(&fs::read_to_string(&file)?).map_err(|error| format!("{area}: {error}"))?;
            fs::write(&file, water.to_text())?;
        } else {
            let water = survey(&scenery);
            if water != nothing(&water) {
                fs::write(&file, water.to_text())?;
                println!("{}", file.display());
            }
        }
        Ok(())
    };
    for module in modules(&install)? {
        let mut resources = install.resources().clone();
        resources.mount_module(module, None)?;
        for area in areas(&resources) {
            visit(&resources, module.as_str(), area)?;
        }
    }
    // Some areas belong to no module: they were cut from the game.
    for area in install.resources().names(ResType::LYT) {
        visit(install.resources(), "none", area)?;
    }
    Ok(())
}

/// The same area without any water.
fn nothing(water: &AreaWater) -> AreaWater {
    AreaWater { wind: water.wind, ..AreaWater::default() }
}

/// Prints a line of a Markdown table for each body and fall.
fn list(scenery: &Scenery, water: &AreaWater, module: &str, area: ResRef) {
    let line = |name: &str, kind: &str, level: f32, size: f32, depth: Option<f32>, meshes: &[MeshName]| {
        let depth = depth.map_or("-".to_owned(), |depth| format!("{depth:.1}"));
        let drawn = drawn(scenery, meshes);
        println!("| {area} | {module} | {name} | {kind} | {level:.2} | {size:.0} | {depth} | {drawn} |");
    };
    for body in &water.bodies {
        let kind = match body.kind {
            Kind::Sea => "sea",
            Kind::Sheltered => "sheltered",
            Kind::Pool => "pool",
            Kind::Stream { .. } => "stream",
            Kind::Puddle => "puddle",
        };
        line(&body.name, kind, body.level, size(scenery, &body.meshes), Some(body.depth), &body.meshes);
    }
    for fall in &water.falls {
        let parts = parts(scenery, &fall.meshes);
        let top = parts
            .iter()
            .flat_map(|part| part.triangles.iter().flatten())
            .map(|corner| corner.z)
            .fold(f32::MIN, f32::max);
        line(&fall.name, "fall", top, size(scenery, &fall.meshes), None, &fall.meshes);
    }
    if let Some(below) = &water.below {
        println!("| {area} | {module} | the whole area | under water | {:.2} | - | - | a dome and fog |", below.level);
    }
}

fn parts<'a>(scenery: &'a Scenery, meshes: &[MeshName]) -> Vec<&'a Part> {
    scenery.parts.iter().filter(|part| meshes.iter().any(|name| name.is(part.name.model, &part.name.node))).collect()
}

/// Square metres.
fn size(scenery: &Scenery, meshes: &[MeshName]) -> f32 {
    let area = |[a, b, c]: &[Vec3; 3]| (*b - *a).cross(*c - *a).length() * 0.5;
    parts(scenery, meshes).iter().flat_map(|part| &part.triangles).map(area).sum()
}

/// What the original draws in these meshes: textures, the picture they mirror, and whether their bumps move.
fn drawn(scenery: &Scenery, meshes: &[MeshName]) -> String {
    let mut lines = BTreeSet::new();
    for part in parts(scenery, meshes) {
        let mut line = format!("`{}`", part.texture);
        if let Some(mirror) = part.settings.bumpy_shiny.or(part.settings.environment) {
            line += &format!(" mirrors `{mirror}`");
        }
        let moves = part.bump.as_ref().is_some_and(|bump| bump.procedure.is_some());
        line += if moves { ", moving bumps" } else { "" };
        line += if part.scroll.length() > 0.0 { ", the texture runs" } else { "" };
        if part.alpha < 1.0 {
            line += &format!(", {:.0} % solid", part.alpha * 100.0);
        }
        lines.insert(line);
    }
    lines.into_iter().collect::<Vec<_>>().join("; ")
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
