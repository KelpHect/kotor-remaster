use std::collections::BTreeMap;
use std::error::Error;
use std::fmt;

use ke_formats::ResRef;
use ke_math::{Vec2, Vec3};
use ke_reflect::Reflect;
use ke_reflect::json::{self, JsonError};

use crate::MeshName;

/// What the remaster adds to an area, and what of the original it covers: what `content/scenes/<area>.json` holds. An area is
/// called like its layout.
///
/// Every entry has a name that stays. It is made of small letters, digits and `_`, and no two entries of a file share one,
/// whatever they are. Light, water, sky and surfaces have files of their own.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(default)]
pub struct AreaScene {
    /// Single things, each at its place.
    pub things: BTreeMap<String, PlacedThing>,
    /// Lamps.
    pub lamps: BTreeMap<String, PlacedLamp>,
    /// Many things, spread by a rule.
    pub scatters: BTreeMap<String, Scatter>,
    /// What isn't seen of the original, and what is there instead.
    pub covers: BTreeMap<String, Cover>,
}

/// A thing at its place.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct PlacedThing {
    /// Why it is there.
    pub why: String,
    /// The model: the name of a file in `content/models`, without its ending.
    pub model: String,
    /// Where the origin of the model is.
    #[reflect(unit = "m")]
    pub position: Vec3,
    /// How far it is turned to the left, seen from above. At 0 the model looks as it was made, with its front to Y.
    #[reflect(unit = "°", range = -360.0..=360.0, default = 0.0)]
    pub heading: f32,
    /// How far its front is lifted.
    #[reflect(unit = "°", range = -180.0..=180.0, default = 0.0)]
    pub pitch: f32,
    /// How far it leans to its right.
    #[reflect(unit = "°", range = -180.0..=180.0, default = 0.0)]
    pub roll: f32,
    /// How many times as large as made.
    #[reflect(range = 0.01..=100.0, default = 1.0)]
    pub size: f32,
    /// Another number gives it slightly other colours, so that things with the same model aren't all alike.
    #[reflect(default = 0)]
    pub seed: u32,
    /// Whether people may walk through it, as through tall grass or under a cloth. Everything else has to stay away from
    /// where they walk.
    #[reflect(default = false)]
    pub passable: bool,
}

/// A lamp.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct PlacedLamp {
    /// Why it is there.
    pub why: String,
    /// The thing of this file that shines. The lamp goes and turns with it, and its glowing parts go off with the lamp.
    #[reflect(default)]
    pub fixture: Option<String>,
    /// Where the light comes from. With a fixture it is counted from there, in the space of its model.
    #[reflect(unit = "m")]
    pub position: Vec3,
    /// The colour of the light, as linear light. Its brightest part is 1.
    #[reflect(default = Vec3::ONE)]
    pub color: Vec3,
    /// How bright a white wall is that faces the lamp from near by. 1 is what it shows in full daylight.
    #[reflect(range = 0.0..=100.0)]
    pub strength: f32,
    /// Its light ends here.
    #[reflect(unit = "m", range = 0.1..=200.0)]
    pub reach: f32,
    /// How large the part is that shines. Shadows of a large one have soft edges.
    #[reflect(unit = "m", range = 0.0..=5.0, default = 0.05)]
    pub radius: f32,
    /// Whether things throw shadows in its light.
    #[reflect(default = true)]
    pub shadows: bool,
    /// Set when it shines only one way.
    #[reflect(default)]
    pub beam: Option<Beam>,
    /// When it is lit. Without hours it always is.
    #[reflect(default)]
    pub hours: Option<Hours>,
}

/// The way in which a lamp shines.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Beam {
    /// Where to, counted to the left from Y, seen from above.
    #[reflect(unit = "°", range = -360.0..=360.0)]
    pub heading: f32,
    /// How far above the horizon. Below 0 it shines down.
    #[reflect(unit = "°", range = -90.0..=90.0)]
    pub pitch: f32,
    /// How far from its middle it is as bright as there.
    #[reflect(unit = "°", range = 0.0..=89.0)]
    pub inner: f32,
    /// How far from its middle it ends.
    #[reflect(unit = "°", range = 1.0..=89.0)]
    pub outer: f32,
}

/// A part of the day. It may go over midnight.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Hours {
    /// When it starts.
    #[reflect(unit = "h", range = 0.0..=24.0)]
    pub from: f32,
    /// When it ends.
    #[reflect(unit = "h", range = 0.0..=24.0)]
    pub to: f32,
}

/// Many things that are spread over the ground by a rule.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Scatter {
    /// Why they are there.
    pub why: String,
    /// The models, each as often as the others.
    pub models: Vec<String>,
    /// The corners of the land on which they stand, seen from above.
    pub outline: Vec<Vec2>,
    /// The ground on which they stand, by the names of its textures. Without any they stand on all of it.
    #[reflect(default)]
    pub ground: Vec<String>,
    /// How many there are on ten by ten metres.
    #[reflect(unit = "1/100 m²", range = 0.0..=10_000.0)]
    pub density: f32,
    /// How much they gather in groups: 0 is evenly, and at 1 half of the land is empty.
    #[reflect(range = 0.0..=1.0, default = 0.0)]
    pub clumps: f32,
    /// How large the smallest and the largest are, as a multiple of the model.
    #[reflect(default = [0.8, 1.2])]
    pub sizes: [f32; 2],
    /// How much they lean with the ground: 0 stands upright, 1 at a right angle to it.
    #[reflect(range = 0.0..=1.0, default = 0.0)]
    pub lean: f32,
    /// None stands on ground that is steeper.
    #[reflect(unit = "°", range = 0.0..=90.0, default = 35.0)]
    pub steepest: f32,
    /// How far away from doors, triggers and everything that can be used they stay.
    #[reflect(unit = "m", range = 0.0..=50.0, default = 1.0)]
    pub space: f32,
    /// Another number spreads them another way.
    #[reflect(default = 0)]
    pub seed: u32,
    /// Whether people may walk through them. Otherwise none stands where they walk.
    #[reflect(default = true)]
    pub passable: bool,
}

/// Something of the original that isn't seen. It is still there for the game: people stand on its ground and stop at its walls.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Cover {
    /// Why.
    pub why: String,
    /// All that isn't seen.
    pub hidden: Vec<Covered>,
    /// The model of ours that stands in place of each of them, at its origin. Whatever needs more than one model is made of
    /// `things`.
    #[reflect(default)]
    pub model: Option<String>,
}

/// A part of the original.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub enum Covered {
    /// A whole room with everything that belongs to its model, by the name in the layout: a building, a piece of land, or the
    /// land far away.
    Room(ResRef),
    /// One mesh of a room.
    Mesh(MeshName),
    /// Everything in the area that the game shows with this model. It moves with it, but doesn't play its clips.
    Model(ResRef),
}

/// Why a file with a scene can't be used.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum SceneError {
    /// The text isn't such a file.
    Text(JsonError),
    /// Some entries aren't what they should be. Each has its name and what is wrong.
    Entries(Vec<(String, String)>),
}

impl AreaScene {
    /// Where the file of an area lies in the folder with our content.
    pub fn place(area: ResRef) -> String {
        format!("scenes/{area}.json")
    }

    /// Reads the file of an area.
    ///
    /// # Errors
    ///
    /// Fails when the text isn't such a file, or an entry can't be as it says, and says where.
    pub fn from_text(text: &str) -> Result<Self, SceneError> {
        let scene: Self = json::from_document(text).map_err(SceneError::Text)?;
        let problems = scene.problems();
        if problems.is_empty() { Ok(scene) } else { Err(SceneError::Entries(problems)) }
    }

    /// The file of an area, always in the same order.
    pub fn to_text(&self) -> String {
        json::to_document(self)
    }

    /// Whether nothing is in it.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// The names of all entries: things, lamps, scatters, covers.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        let (things, lamps) = (self.things.keys(), self.lamps.keys());
        things.chain(lamps).chain(self.scatters.keys()).chain(self.covers.keys()).map(String::as_str)
    }

    /// The names of all models that it shows. Some come more than once.
    pub fn models(&self) -> impl Iterator<Item = &str> {
        let things = self.things.values().map(|thing| &thing.model);
        let scattered = self.scatters.values().flat_map(|scatter| &scatter.models);
        things.chain(scattered).chain(self.covers.values().filter_map(|cover| cover.model.as_ref())).map(String::as_str)
    }

    /// What is wrong with it by itself, whatever the area looks like: the name of the entry, and why.
    pub fn problems(&self) -> Vec<(String, String)> {
        let mut problems = Vec::new();
        let mut names: Vec<&str> = self.names().collect();
        names.sort_unstable();
        for name in names.iter().filter(|name| !is_name(name)) {
            problems.push(((*name).to_owned(), "a name is made of small letters, digits and `_`".to_owned()));
        }
        for pair in names.windows(2).filter(|pair| pair[0] == pair[1]) {
            problems.push((pair[0].to_owned(), "two entries have this name".to_owned()));
        }
        let mut wrong = |name: &str, what: &str| problems.push((name.to_owned(), what.to_owned()));
        let whys = (self.things.iter().map(|(name, it)| (name, &it.why)))
            .chain(self.lamps.iter().map(|(name, it)| (name, &it.why)))
            .chain(self.scatters.iter().map(|(name, it)| (name, &it.why)))
            .chain(self.covers.iter().map(|(name, it)| (name, &it.why)));
        for (name, _) in whys.filter(|(_, why)| why.trim().is_empty()) {
            wrong(name, "`why` has to say why it is there");
        }
        for (name, lamp) in &self.lamps {
            if let Some(fixture) = lamp.fixture.as_ref().filter(|fixture| !self.things.contains_key(*fixture)) {
                wrong(name, &format!("its fixture `{fixture}` isn't among the things"));
            }
            if lamp.color.min_element() < 0.0 || lamp.color.max_element() > 1.0 {
                wrong(name, "the parts of a colour go from 0 to 1; `strength` makes it brighter");
            }
            if lamp.beam.is_some_and(|beam| beam.inner > beam.outer) {
                wrong(name, "`inner` of its beam is wider than `outer`");
            }
        }
        for (name, scatter) in &self.scatters {
            if scatter.outline.len() < 3 {
                wrong(name, "an outline has three corners or more");
            }
            if scatter.models.is_empty() {
                wrong(name, "it has no models");
            }
            let [least, most] = scatter.sizes;
            if !(0.01..=100.0).contains(&least) || !(least..=100.0).contains(&most) {
                wrong(name, "`sizes` goes from the smallest to the largest, within 0.01 and 100");
            }
        }
        for (name, _) in self.covers.iter().filter(|(_, cover)| cover.hidden.is_empty()) {
            wrong(name, "it hides nothing");
        }
        problems
    }
}

/// Whether an entry may be called like this.
fn is_name(name: &str) -> bool {
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

impl fmt::Display for SceneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Text(error) => error.fmt(f),
            Self::Entries(problems) => {
                let lines: Vec<String> = problems.iter().map(|(name, what)| format!("`{name}`: {what}")).collect();
                f.write_str(&lines.join("; "))
            }
        }
    }
}

impl Error for SceneError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Text(error) => Some(error),
            Self::Entries(_) => None,
        }
    }
}

impl Hours {
    /// How much of it there is at an hour, from 0 to 1. It comes and goes within a quarter of an hour.
    pub fn share(&self, hour: f32) -> f32 {
        /// How long it takes to come or go.
        const SOFT: f32 = 0.25;
        let long = (self.to - self.from).rem_euclid(24.0);
        // From 0 to 24 is the whole day.
        if long == 0.0 {
            return if self.from == self.to { 0.0 } else { 1.0 };
        }
        let since = (hour - self.from).rem_euclid(24.0);
        if since <= long { ((since.min(long - since)) / SOFT).min(1.0) } else { 0.0 }
    }
}
