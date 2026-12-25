use std::collections::BTreeMap;

use ke_reflect::Reflect;
use ke_reflect::json::{self, JsonError};

/// Lists the kinds once for the type and for the file with their looks.
macro_rules! kinds {
    ($($(#[$doc:meta])* $kind:ident $field:ident,)*) => {
        /// What a surface is made of, or what it shows.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Reflect)]
        pub enum SurfaceKind { $($(#[$doc])* $kind,)* }

        /// How each kind of surface looks: what `content/surfaces/looks.json` holds.
        #[derive(Clone, Debug, PartialEq, Reflect)]
        pub struct SurfaceLooks { $($(#[$doc])* pub $field: SurfaceLook,)* }

        impl SurfaceKind {
            /// All kinds, in the order of their numbers in shaders.
            pub const ALL: &'static [Self] = &[$(Self::$kind,)*];
        }

        impl SurfaceLooks {
            /// The look of a kind.
            pub fn of(&self, kind: SurfaceKind) -> &SurfaceLook {
                match kind { $(SurfaceKind::$kind => &self.$field,)* }
            }
        }
    };
}

kinds! {
    /// Bare metal: plates, pipes, grates, machines, weapons.
    Metal metal,
    /// Metal under paint: hulls, doors, furniture, armour. Where it mirrors something, the paint is off.
    PaintedMetal painted_metal,
    /// Rock, masonry, concrete and plaster.
    Stone stone,
    /// Stone that somebody polishes, such as the floors of halls.
    PolishedStone polished_stone,
    /// Soil, mud, gravel and rubble.
    Earth earth,
    /// Sand and snow.
    Sand sand,
    /// Planks, bark and wickerwork.
    Wood wood,
    /// Clothes, carpets, banners, tents and nets.
    Cloth cloth,
    /// Leather and rubber: boots, light armour, seats.
    Leather leather,
    /// People: faces with their hair, and bodies.
    Skin skin,
    /// The skin, scales, shells and bones of animals.
    Hide hide,
    /// Fur.
    Hair hair,
    /// Leaves, grass and moss.
    Leaves leaves,
    /// Glass, crystal and ice.
    Glass glass,
    /// Water. The water system draws what it finds; this is for the rest, such as puddles in a model.
    Water water,
    /// Monitors, signs and the lights of consoles. Their coloured parts glow.
    Screen screen,
    /// Lamps, tubes and windows with a light behind them. Their bright parts glow.
    LightPanel light_panel,
    /// Light in the air: projections, force fields, beams and flares.
    Hologram hologram,
    /// A shadow, a burn or dirt that is painted over another surface.
    Shade shade,
    /// The sky, planets and backdrops, which have their light painted in.
    Sky sky,
}

/// How a surface looks under light.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct SurfaceLook {
    /// How rough it is: 0 is a mirror, and 1 throws light everywhere.
    #[reflect(range = 0.0..=1.0)]
    pub roughness: f32,
    /// How rough its shiny parts are. The original lets them mirror an environment map, as much as alpha is below 1.
    #[reflect(range = 0.0..=1.0)]
    pub shiny_roughness: f32,
    /// 1 for bare metal, which mirrors light in its own colour, and 0 for what isn't metal.
    #[reflect(range = 0.0..=1.0)]
    pub metalness: f32,
    /// The same for its shiny parts.
    #[reflect(range = 0.0..=1.0)]
    pub shiny_metalness: f32,
    /// The share of the light that it mirrors when one looks straight at it, unless it is metal.
    #[reflect(range = 0.0..=0.2)]
    pub mirrored: f32,
    /// What it shines with by itself.
    #[reflect(default)]
    pub glow: Option<Glow>,
}

/// The light that a surface gives off where its texture is bright.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Glow {
    /// How much brighter than the texture under full light.
    #[reflect(range = 0.0..=100.0)]
    pub strength: f32,
    /// How bright a pixel of the texture has to be to glow, from 0 for black to 1 for white.
    #[reflect(range = 0.0..=1.0)]
    pub from: f32,
    /// Whether only coloured pixels glow, and not the grey frame around them.
    pub colored: bool,
}

/// What is different about one texture. The rest is as the look of its kind says.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(default)]
pub struct SurfaceDetail {
    /// How rough it is.
    #[reflect(range = 0.0..=1.0)]
    pub roughness: Option<f32>,
    /// How rough its shiny parts are.
    #[reflect(range = 0.0..=1.0)]
    pub shiny_roughness: Option<f32>,
    /// How much of a metal it is.
    #[reflect(range = 0.0..=1.0)]
    pub metalness: Option<f32>,
    /// How much of a metal its shiny parts are.
    #[reflect(range = 0.0..=1.0)]
    pub shiny_metalness: Option<f32>,
    /// What it shines with by itself. A strength of 0 turns it off.
    pub glow: Option<Glow>,
}

/// What textures show: what a file in `content/surfaces/textures` holds. Together the files are one list.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(default)]
pub struct SurfaceList {
    /// The kind of surface, by the name of the texture in small letters.
    pub kinds: BTreeMap<String, SurfaceKind>,
    /// What is different about a texture, for those that need it.
    pub details: BTreeMap<String, SurfaceDetail>,
}

impl SurfaceLooks {
    /// The looks that come with the engine.
    pub fn shipped() -> Self {
        json::from_document(include_str!("../../../../content/surfaces/looks.json")).expect("a test reads this file")
    }

    /// Reads a file with looks.
    ///
    /// # Errors
    ///
    /// Fails when the text isn't such a file, and says where.
    pub fn from_text(text: &str) -> Result<Self, JsonError> {
        json::from_document(text)
    }
}

impl SurfaceList {
    /// Reads a list.
    ///
    /// # Errors
    ///
    /// Fails when the text isn't such a file, and says where.
    pub fn from_text(text: &str) -> Result<Self, JsonError> {
        json::from_document(text)
    }

    /// The file of a list.
    pub fn to_text(&self) -> String {
        json::to_document(self)
    }
}

impl SurfaceLook {
    /// The look of a texture for which something is different.
    pub(super) fn with(&self, detail: &SurfaceDetail) -> Self {
        Self {
            roughness: detail.roughness.unwrap_or(self.roughness),
            shiny_roughness: detail.shiny_roughness.unwrap_or(self.shiny_roughness),
            metalness: detail.metalness.unwrap_or(self.metalness),
            shiny_metalness: detail.shiny_metalness.unwrap_or(self.shiny_metalness),
            glow: detail.glow.or(self.glow),
            ..*self
        }
    }
}
