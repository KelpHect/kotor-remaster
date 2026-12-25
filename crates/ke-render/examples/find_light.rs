//! Lists the sun and the sky of the areas of a game, or writes the file of every area that has none yet.
//!
//! `cargo run -p ke-render --example find_light -- <folder of the game> [area=m41aa] [write=yes]`
//!
//! It takes the files in `content/light` where there are any, and looks into the lightmaps of the other areas.

#[path = "shared/areas.rs"]
mod areas;

use std::error::Error;
use std::path::Path;
use std::{env, fs};

use ke_assets::Layers;
use ke_formats::{Install, ResRef};
use ke_render::AreaLight;

fn main() -> Result<(), Box<dyn Error>> {
    ke_log::start(&ke_log::Settings { level: ke_log::Level::Debug, file: None, console: true })?;
    let mut arguments = env::args().skip(1);
    let install = Install::open(arguments.next().ok_or("which game?")?)?;
    let folder = Path::new("content/light");
    let (mut wanted, mut writes) = (None, false);
    for argument in arguments {
        match argument.split_once('=') {
            Some(("area", area)) => wanted = Some(ResRef::new(area).ok_or("not the name of an area")?),
            Some(("write", "yes")) => writes = true,
            _ => return Err(format!("`{argument}` is neither area=... nor write=yes").into()),
        }
    }
    areas::visit(&install, wanted, |resources, module, area| {
        let file = folder.join(format!("{area}.json"));
        let light = if file.exists() {
            AreaLight::from_text(&fs::read_to_string(&file)?).map_err(|error| format!("{area}: {error}"))?
        } else {
            AreaLight::find(&Layers::new(resources.clone()), area)
        };
        let [red, green, blue] = light.sky.to_array();
        let sun = light.sun.map_or("no sun".to_owned(), |sun| {
            let [red, green, blue] = sun.light.to_array();
            format!("sun at {:.0}°, {:.0}° high: {red:.2} {green:.2} {blue:.2}", sun.direction, sun.height)
        });
        println!("| {area} | {module} | {sun} | {red:.2} {green:.2} {blue:.2} |");
        if writes {
            fs::create_dir_all(folder)?;
            fs::write(file, light.to_text())?;
        }
        Ok(())
    })
}
