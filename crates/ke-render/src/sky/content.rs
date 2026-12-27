use ke_assets::Layers;
use ke_formats::ResRef;
use ke_math::Vec3;
use ke_reflect::Reflect;
use ke_reflect::json::{self, JsonError};

use super::air::Air;

/// What stands in the sky of a planet, and its air: `content/sky/planets/<planet>.json`.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(default)]
pub struct Planet {
    /// Where each number comes from, and what nobody has written about and we chose.
    pub sources: Vec<String>,
    /// The suns, the brightest first. Two at most.
    pub suns: Vec<Star>,
    /// The moons, the brightest first. The first two light the night.
    pub moons: Vec<Moon>,
    /// The air. Nothing in space.
    pub air: Option<Air>,
    /// How much brighter the sky is shown than the air makes it next to a white wall. The light of the original is that of a
    /// picture taken for the shade, not for walls in the sun.
    #[reflect(range = 0.1..=5.0)]
    pub sky: f32,
    /// How far north of the equator the areas lie.
    #[reflect(unit = "°", range = -90.0..=90.0)]
    pub latitude: f32,
    /// How far north of the equator the suns stand at the time of the story.
    #[reflect(unit = "°", range = -45.0..=45.0)]
    pub season: f32,
}

/// A sun.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(default)]
pub struct Star {
    /// What it is called.
    pub name: String,
    /// How hot its surface is, which gives its light the colour. That of a yellow star like ours, 5800 K, counts as white.
    #[reflect(unit = "K", range = 2000.0..=30_000.0)]
    pub temperature: f32,
    /// How wide its disc looks. That of Earth's sun is 0.53 degrees wide.
    #[reflect(unit = "°", range = 0.05..=5.0)]
    pub width: f32,
    /// Its light above the air on a white wall that faces it. 1 is what such a wall shows in Classic in full light.
    #[reflect(range = 0.0..=4.0)]
    pub light: f32,
    /// How far ahead of the middle of all suns it goes on its daily way.
    #[reflect(unit = "°", range = -30.0..=30.0)]
    pub ahead: f32,
    /// How far north of that way it stands.
    #[reflect(unit = "°", range = -30.0..=30.0)]
    pub aside: f32,
}

/// A moon, or a planet that is as near as one.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(default)]
pub struct Moon {
    /// What it is called: its maps have the same name.
    pub name: String,
    /// How wide it looks. That of Earth is 0.52 degrees wide.
    #[reflect(unit = "°", range = 0.05..=120.0)]
    pub width: f32,
    /// Its light above the air on a white wall that faces it when it is full, as a share of the sun's.
    #[reflect(range = 0.0..=0.01)]
    pub light: f32,
    /// The colour of its light.
    pub color: Vec3,
    /// How far ahead of the sun it goes. That also makes its phase: at 180 degrees it is full.
    #[reflect(unit = "°", range = -360.0..=360.0)]
    pub ahead: f32,
    /// How far north of the sun's way it stands.
    #[reflect(unit = "°", range = -90.0..=90.0)]
    pub aside: f32,
}

/// The sky over an area: `content/sky/<area>.json`.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(default)]
pub struct AreaSky {
    /// The file of its planet.
    pub planet: String,
    /// Whether the original shows it before noon. That decides where north is.
    pub is_morning: bool,
    /// Where the sun stands in the original. Without it, where its light in the lightmaps comes from says so.
    pub sun: Option<SunPlace>,
    /// The hour that it always is there. Without it the area stays at the time that the original shows.
    #[reflect(unit = "h", range = 0.0..=24.0)]
    pub hour: Option<f32>,
    /// What stays of the far land that the original has painted on its sky. Nothing takes all of it away.
    pub land: Option<Land>,
}

/// A place in the sky.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct SunPlace {
    /// From the area's X towards its Y.
    #[reflect(unit = "°", range = -360.0..=360.0)]
    pub direction: f32,
    /// Above the horizon.
    #[reflect(unit = "°", range = 0.0..=90.0)]
    pub height: f32,
}

/// Painted land.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Land {
    /// How high above the horizon it reaches.
    #[reflect(unit = "°", range = -20.0..=60.0)]
    pub top: f32,
    /// How gently it goes over into the sky below that height.
    #[reflect(unit = "°", range = 0.01..=20.0)]
    pub fade: f32,
}

impl Default for Planet {
    fn default() -> Self {
        let (sources, suns, moons) = (Vec::new(), Vec::new(), Vec::new());
        Self { sources, suns, moons, air: None, sky: 1.8, latitude: 0.0, season: 0.0 }
    }
}

impl Default for Star {
    fn default() -> Self {
        Self { name: String::new(), temperature: 5800.0, width: 0.53, light: 1.15, ahead: 0.0, aside: 0.0 }
    }
}

impl Default for Moon {
    fn default() -> Self {
        Self { name: String::new(), width: 0.52, light: 2.5e-6, color: Vec3::ONE, ahead: 180.0, aside: 0.0 }
    }
}

impl Planet {
    /// Reads the file of a planet.
    ///
    /// # Errors
    ///
    /// Fails when the text isn't such a file, and says where.
    pub fn from_text(text: &str) -> Result<Self, JsonError> {
        json::from_document(text)
    }

    /// The file of a planet.
    pub fn to_text(&self) -> String {
        json::to_document(self)
    }
}

impl AreaSky {
    /// Reads the file of an area.
    ///
    /// # Errors
    ///
    /// Fails when the text isn't such a file, and says where.
    pub fn from_text(text: &str) -> Result<Self, JsonError> {
        json::from_document(text)
    }

    /// The file of an area.
    pub fn to_text(&self) -> String {
        json::to_document(self)
    }

    /// The sky of an area with its planet, when there are files for both.
    pub(crate) fn read(layers: &Layers, area: ResRef) -> Option<(Self, Planet)> {
        let place = format!("sky/{area}.json");
        let report = |place: &str, error: JsonError| ke_log::error!("{place}: {error}");
        let sky = Self::from_text(&layers.text(&place)?).map_err(|error| report(&place, error)).ok()?;
        let place = format!("sky/planets/{}.json", sky.planet);
        let Some(text) = layers.text(&place) else {
            ke_log::error!("sky/{area}.json: there is no {place}");
            return None;
        };
        let planet = Planet::from_text(&text).map_err(|error| report(&place, error)).ok()?;
        Some((sky, planet))
    }
}
