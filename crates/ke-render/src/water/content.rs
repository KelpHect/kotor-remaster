use std::collections::BTreeMap;

use ke_formats::ResRef;
use ke_math::Vec3;
use ke_reflect::json::{self, JsonError};
use ke_reflect::{DecodeError, Decoder, Encoder, Reflect, Type};

/// The water of an area: what `content/water/<area>.json` holds.
///
/// [`survey`](super::survey) makes it from the files of the game, so an area without such a file has its water, too. A
/// file refines what the search can't know.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct AreaWater {
    /// The wind that raises the waves.
    pub wind: Wind,
    /// Waves that come from far away. Only an open sea has them.
    #[reflect(default)]
    pub swell: Option<Swell>,
    /// Everything with a surface, the largest first.
    pub bodies: Vec<Body>,
    /// Water that falls or runs down steeply.
    #[reflect(default)]
    pub falls: Vec<Fall>,
    /// What the original has painted in place of water, such as a sea floor, surf or shadows on the sea. The remaster leaves
    /// it out.
    #[reflect(default)]
    pub painted: Vec<MeshName>,
    /// Set where the whole area lies under water.
    #[reflect(default)]
    pub below: Option<Below>,
}

/// A mesh of a room, or of an object that stands in the area. Files write it as `m26ac_se2/Box01c01`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MeshName {
    /// The model.
    pub model: ResRef,
    /// The node of the model.
    pub node: String,
}

/// The wind over the water.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Wind {
    /// Its speed 10 m above the water.
    #[reflect(unit = "m/s", range = 0.0..=30.0)]
    pub speed: f32,
    /// Where it blows to, counted from the area's X towards its Y.
    #[reflect(unit = "°", range = -360.0..=360.0)]
    pub direction: f32,
    /// How far it has blown over water before it gets here. The farther, the longer and higher the waves.
    #[reflect(unit = "km", range = 0.01..=2000.0)]
    pub fetch: f32,
}

/// Long waves that a distant storm has sent.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Swell {
    /// From trough to crest, for the higher third of the waves.
    #[reflect(unit = "m", range = 0.0..=5.0)]
    pub height: f32,
    /// From crest to crest.
    #[reflect(unit = "m", range = 10.0..=300.0)]
    pub length: f32,
    /// Where it runs to, counted from the area's X towards its Y.
    #[reflect(unit = "°", range = -360.0..=360.0)]
    pub direction: f32,
}

/// Water with a surface that one looks at from above.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Body {
    /// What tools call it. No other body of the area has the same name.
    pub name: String,
    /// What it is.
    pub kind: Kind,
    /// The meshes of the original that show it. They say where it is, and the remaster draws the body in their place. One that
    /// shows basins at several heights belongs to a body for each, and what is nearest to a body's level is that body.
    pub meshes: Vec<MeshName>,
    /// How high it stands when nothing moves it. Streams follow their meshes; this is then their lowest point.
    #[reflect(unit = "m")]
    pub level: f32,
    /// What it consists of: a name in `content/water/liquids.json`.
    pub liquid: String,
    /// How much of the wind reaches it: 1 on the open sea, 0 where not a breath stirs it.
    #[reflect(range = 0.0..=1.0)]
    pub exposure: f32,
    /// How deep it is where the area has no ground under it.
    #[reflect(unit = "m", range = 0.05..=5000.0)]
    pub depth: f32,
    /// The colour of the ground there under white light.
    #[reflect(default = Body::SAND)]
    pub bed: Vec3,
    /// The light from all around in the room that it lies in: what a white surface gives back of it. Nothing under the open
    /// sky, where the light of the area falls on it.
    #[reflect(default)]
    pub room_light: Option<Vec3>,
    /// What it does where it meets the land.
    #[reflect(default)]
    pub shore: Shore,
}

/// What a body of water is.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub enum Kind {
    /// It reaches the horizon.
    Sea,
    /// It lies under the open sky, but land or walls keep swell and most of the wind away: a lake, a harbour, a channel.
    Sheltered,
    /// Still water in a basin or a cave.
    Pool,
    /// It flows along the bed that its meshes show.
    Stream {
        /// Its speed in the middle.
        #[reflect(unit = "m/s", range = 0.0..=10.0)]
        speed: f32,
    },
    /// A film on the floor.
    Puddle,
}

/// Where a body meets the land.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Shore {
    /// How high the waves are that break on a beach.
    #[reflect(unit = "m", range = 0.0..=2.0, default = 0.0)]
    pub surf: f32,
    /// How far above the level the last of a wave runs up.
    #[reflect(unit = "m", range = 0.0..=1.0, default = 0.0)]
    pub run_up: f32,
    /// How far above the level sand and stone are wet.
    #[reflect(unit = "m", range = 0.0..=2.0, default = 0.05)]
    pub wet: f32,
    /// How much the ground falls for every metre out from the shore, where the area has none.
    #[reflect(range = 0.005..=2.0, default = 0.06)]
    pub slope: f32,
}

/// Water that falls, or runs down a slope too steep for a [`Body`].
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Fall {
    /// What tools call it.
    pub name: String,
    /// The meshes of the original whose steep parts show it.
    pub meshes: Vec<MeshName>,
    /// What it consists of: a name in `content/water/liquids.json`.
    pub liquid: String,
    /// How much water there is: 1 hides what is behind it, near 0 are a few threads.
    #[reflect(range = 0.0..=1.0)]
    pub density: f32,
    /// How much spray rises where it lands.
    #[reflect(range = 0.0..=1.0)]
    pub mist: f32,
}

/// An area under water.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Below {
    /// How high the surface stands. Nobody in the area sees it, but its light comes from there.
    #[reflect(unit = "m")]
    pub level: f32,
    /// What it consists of: a name in `content/water/liquids.json`.
    pub liquid: String,
    /// Where the water drifts to, for what floats in it.
    #[reflect(unit = "m/s")]
    pub drift: Vec3,
}

/// The liquids that bodies of water name: what `content/water/liquids.json` holds.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Liquids {
    /// Each by its name.
    pub liquids: BTreeMap<String, Liquid>,
}

/// What water does to light. Its colour follows from this and from how deep it is.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Liquid {
    /// The part of the light that is gone after a metre, for red, green and blue. Clear water takes red first.
    #[reflect(unit = "1/m")]
    pub absorption: Vec3,
    /// The part that a metre throws into other directions. It gives deep water its own colour, and makes it cloudy.
    #[reflect(unit = "1/m")]
    pub scattering: Vec3,
    /// How much of the thrown light goes on forwards: 0 all ways alike, near 1 nearly straight on.
    #[reflect(range = 0.0..=0.95, default = 0.5)]
    pub forwards: f32,
    /// The colour of its foam under white light.
    #[reflect(default = Vec3::splat(0.85))]
    pub foam: Vec3,
    /// The light that a metre gives off by itself, as acid does.
    #[reflect(default = Vec3::ZERO)]
    pub glow: Vec3,
}

impl Body {
    /// The colour of light sand.
    pub const SAND: Vec3 = Vec3::new(0.41, 0.36, 0.29);
}

impl Kind {
    /// What tools call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Sea => "sea",
            Self::Sheltered => "sheltered",
            Self::Pool => "pool",
            Self::Stream { .. } => "stream",
            Self::Puddle => "puddle",
        }
    }
}

impl AreaWater {
    /// The liquids that it names.
    pub fn liquids(&self) -> impl Iterator<Item = &str> {
        let bodies = self.bodies.iter().map(|body| &body.liquid);
        let falls = self.falls.iter().map(|fall| &fall.liquid);
        bodies.chain(falls).chain(self.below.iter().map(|below| &below.liquid)).map(String::as_str)
    }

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
}

impl Liquids {
    /// The liquids that come with the engine.
    pub fn shipped() -> Self {
        json::from_document(include_str!("../../../../content/water/liquids.json")).expect("a test reads this file")
    }

    /// The liquid with this name.
    pub fn find(&self, name: &str) -> Option<&Liquid> {
        self.liquids.get(name)
    }
}

/// Clear water.
impl Default for Liquid {
    fn default() -> Self {
        Self {
            absorption: Vec3::new(0.32, 0.06, 0.02),
            scattering: Vec3::new(0.01, 0.012, 0.015),
            forwards: 0.5,
            foam: Vec3::splat(0.85),
            glow: Vec3::ZERO,
        }
    }
}

impl Default for Wind {
    fn default() -> Self {
        Self { speed: 3.0, direction: 0.0, fetch: 20.0 }
    }
}

impl Default for Shore {
    fn default() -> Self {
        Self { surf: 0.0, run_up: 0.0, wet: 0.05, slope: 0.06 }
    }
}

impl MeshName {
    /// From the names of a model and a node.
    pub fn new(model: ResRef, node: &str) -> Self {
        Self { model, node: node.to_owned() }
    }

    /// Whether it names this node of this model, without regard to case.
    pub fn is(&self, model: ResRef, node: &str) -> bool {
        self.model == model && self.node.eq_ignore_ascii_case(node)
    }
}

impl Reflect for MeshName {
    fn describe() -> &'static Type {
        const {
            &Type {
                name: "MeshName",
                docs: "A mesh of a room, or of an object that stands in the area: `model/node`.",
                ..Type::unnamed(ke_reflect::Kind::Text)
            }
        }
    }

    fn encode(&self, out: &mut Encoder) {
        out.text(&self.to_string());
    }

    fn decode(input: &mut Decoder<'_>) -> Result<Self, DecodeError> {
        let start = input.offset();
        let name = input.text()?.split_once('/');
        let name = name.and_then(|(model, node)| Some(Self::new(ResRef::new(model)?, node)));
        name.ok_or_else(|| input.error(start, "a mesh is written as `model/node`"))
    }
}

impl std::fmt::Display for MeshName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}/{}", self.model, self.node)
    }
}
