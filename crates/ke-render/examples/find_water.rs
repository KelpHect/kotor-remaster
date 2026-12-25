//! Lists the water of a game, or writes the file of every area that has none yet.
//!
//! `cargo run -p ke-render --example find_water -- <folder of the game> [area=m26ac] [write=yes]`
//!
//! It takes the files in `content/water` where there are any, and searches the files of the game for the other areas.

#[path = "shared/areas.rs"]
mod areas;

use std::collections::BTreeSet;
use std::error::Error;
use std::path::Path;
use std::{env, fs};

use ke_assets::Layers;
use ke_formats::{Install, ResRef, Resources};
use ke_render::water::{AreaWater, MeshName, Scenery, survey};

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
    areas::visit(&install, wanted, |resources: &Resources, module: &str, area: ResRef| {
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
    })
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
    let size = |meshes: &[MeshName]| scenery.middle_and_size(meshes).1;
    for body in &water.bodies {
        line(&body.name, body.kind.name(), body.level, size(&body.meshes), Some(body.depth), &body.meshes);
    }
    for fall in &water.falls {
        let corners = scenery.parts_of(&fall.meshes).flat_map(|part| part.triangles.iter().flatten());
        let top = corners.map(|corner| corner.z).fold(f32::MIN, f32::max);
        line(&fall.name, "fall", top, size(&fall.meshes), None, &fall.meshes);
    }
    if let Some(below) = &water.below {
        println!("| {area} | {module} | the whole area | under water | {:.2} | - | - | a dome and fog |", below.level);
    }
}

/// What the original draws in these meshes: textures, the picture they mirror, and whether their bumps move.
fn drawn(scenery: &Scenery, meshes: &[MeshName]) -> String {
    let mut lines = BTreeSet::new();
    for part in scenery.parts_of(meshes) {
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
