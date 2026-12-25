use std::fmt::Display;
use std::fs;

use ke_assets::Assets;
use ke_formats::ResRef;
use ke_math::Vec3;
use ke_reflect::json::{self, AnyJson, JsonError};
use ke_reflect::{Change, CommandError, Reflect, commands, write_part};

use super::{AreaWater, LIQUIDS, Liquids, MeshName, Scenery, file_of, survey};

/// Lets tools list the water of the open area, and change it while the Remaster draws it, by
/// [commands](ke_reflect::Commands).
#[derive(Debug, Default)]
pub struct WaterDesk {
    open: Option<(Assets, ResRef)>,
}

/// The water of an area.
#[derive(Reflect)]
struct WaterList {
    area: ResRef,
    /// The file that describes it. Without one it is what the files of the game show.
    file: Option<String>,
    water: Vec<Shown>,
}

/// A body of water, or a fall.
#[derive(Reflect)]
struct Shown {
    /// Where it is in the file, for `change_water`.
    path: String,
    name: String,
    /// `sea`, `sheltered`, `pool`, `stream`, `puddle` or `fall`.
    kind: String,
    /// What it consists of. `water/liquids.json` has them all.
    liquid: String,
    /// The middle of its surface.
    #[reflect(unit = "m")]
    middle: Vec3,
    /// How large its surface is.
    #[reflect(unit = "m²")]
    size: f32,
}

/// What a change did.
#[derive(Reflect)]
struct Changed {
    /// The file with the new value.
    file: String,
    /// What was there: `null` for an item that is new.
    before: AnyJson,
    after: AnyJson,
}

const CLOSED: &str = "no area is open";

#[commands]
impl WaterDesk {
    /// Lists every body of water and every fall of the open area, with its place and size.
    fn water(&self) -> Result<WaterList, CommandError> {
        let (assets, area) = self.open.as_ref().ok_or(CLOSED)?;
        let (layers, place) = (assets.layers(), file_of(*area));
        let scenery = Scenery::read(&layers, *area).map_err(refused)?;
        let content = match layers.text(&place) {
            Some(text) => AreaWater::from_text(&text).map_err(|error| damaged(&place, &error))?,
            None => survey(&scenery),
        };
        let shown = |path: String, name: &str, kind: &str, liquid: &str, meshes: &[MeshName]| {
            let (middle, size) = scenery.middle_and_size(meshes);
            Shown { path, name: name.into(), kind: kind.into(), liquid: liquid.into(), middle, size }
        };
        let bodies = content.bodies.iter().enumerate().map(|(number, body)| {
            shown(format!("bodies[{number}]"), &body.name, body.kind.name(), &body.liquid, &body.meshes)
        });
        let falls = content.falls.iter().enumerate();
        let falls = falls
            .map(|(number, fall)| shown(format!("falls[{number}]"), &fall.name, "fall", &fall.liquid, &fall.meshes));
        let file = layers.file(&place).map(|file| file.display().to_string());
        Ok(WaterList { area: *area, file, water: bodies.chain(falls).collect() })
    }

    /// Gives a part of the open area's water a new value, in the file that describes it. The Remaster draws it so from the next
    /// picture on.
    fn change_water(
        &mut self,
        /// The way to the part: in the file of the area, such as `bodies[0].exposure` or `wind.speed`, or in that of the
        /// liquids, such as `liquids[manaan_sea].absorption`.
        path: String,
        /// The new value.
        value: AnyJson,
    ) -> Result<Changed, CommandError> {
        let (assets, area) = self.open.as_ref().ok_or(CLOSED)?;
        let layers = assets.layers();
        let is_liquid = path.starts_with("liquids");
        let place = if is_liquid { LIQUIDS.to_owned() } else { file_of(*area) };
        let file = layers.file(&place).ok_or_else(|| format!("no folder with our own content has {place}"))?;
        let text = fs::read_to_string(&file).map_err(refused)?;
        let (text, change) = if is_liquid {
            let (liquids, change) = edit::<Liquids>(&place, &text, &path, &value)?;
            (json::to_document(&liquids), change)
        } else {
            let (water, change) = edit::<AreaWater>(&place, &text, &path, &value)?;
            let known = match layers.text(LIQUIDS) {
                Some(text) => json::from_document(&text).map_err(|error| damaged(LIQUIDS, &error))?,
                None => Liquids::shipped(),
            };
            if let Some(unknown) = water.liquids().find(|name| known.find(name).is_none()) {
                let names: Vec<&str> = known.liquids.keys().map(String::as_str).collect();
                return Err(format!("there is no liquid `{unknown}`; there are {}", names.join(", ")).into());
            }
            (water.to_text(), change)
        };
        fs::write(&file, text).map_err(refused)?;
        assets.refresh().map_err(refused)?;
        let as_json = |value: ke_reflect::Value| AnyJson::new(value.to_string()).expect("a value is written as JSON");
        let [before, after] = [change.before, change.after].map(|value| value.map(as_json).unwrap_or_default());
        Ok(Changed { file: file.display().to_string(), before, after })
    }
}

impl WaterDesk {
    /// Turns to the area that is open now, if there is one. It is called like its layout.
    pub fn show(&mut self, assets: Assets, area: Option<ResRef>) {
        self.open = area.map(|area| (assets, area));
    }
}

/// Reads a file, and changes a part of what is in it.
fn edit<T: Reflect>(place: &str, text: &str, path: &str, value: &AnyJson) -> Result<(T, Change), CommandError> {
    let mut content: T = json::from_document(text).map_err(|error| damaged(place, &error))?;
    let change = write_part(&mut content, path, &value.parse())?;
    Ok((content, change))
}

fn damaged(place: &str, error: &JsonError) -> CommandError {
    CommandError::Refused(format!("{place}: {error}"))
}

fn refused(error: impl Display) -> CommandError {
    CommandError::Refused(error.to_string())
}
