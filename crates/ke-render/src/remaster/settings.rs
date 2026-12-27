use ke_graph::Extent;
use ke_reflect::Reflect;

/// How the Remaster looks, apart from what the files of the areas say.
///
/// A change shows in the next frame.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(default)]
pub struct RemasterSettings {
    /// How much brighter the whole picture is. One stop is twice the light.
    #[reflect(unit = "stops", range = -4.0..=4.0)]
    pub exposure: f32,
    /// How much of the light of lamps and glints spreads over what is around them.
    #[reflect(range = 0.0..=1.0)]
    pub bloom: f32,
    /// How edges and small details become smooth.
    pub antialiasing: Antialiasing,
    /// How large the world is drawn before it is brought to the size of the display.
    pub drawing: DrawingSize,
    /// How much edges are sharpened in the end.
    #[reflect(range = 0.0..=1.0)]
    pub sharpness: f32,
}

/// How edges and small details become smooth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum Antialiasing {
    /// Not at all.
    Off,
    /// By what the frames before have shown of the same things.
    #[default]
    Temporal,
    /// By AMD's FSR, version 4 on cards that can run it, or else 3.1. Where it can't be had, [`Self::Temporal`] takes its
    /// place.
    Fsr,
}

/// How large the world is drawn, compared with the display.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum DrawingSize {
    /// As large as it is shown.
    #[default]
    Native,
    /// Two thirds of the width and height.
    Quality,
    /// Ten seventeenths of them.
    Balanced,
    /// Half of them.
    Performance,
}

impl DrawingSize {
    /// The size to draw at for a display.
    pub(crate) fn of(self, display: Extent) -> Extent {
        let (parts, all) = match self {
            Self::Native => (1, 1),
            Self::Quality => (2, 3),
            Self::Balanced => (10, 17),
            Self::Performance => (1, 2),
        };
        Extent::new((display.width * parts).div_ceil(all), (display.height * parts).div_ceil(all))
    }
}

impl Default for RemasterSettings {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            bloom: 0.04,
            antialiasing: Antialiasing::default(),
            drawing: DrawingSize::default(),
            sharpness: 0.6,
        }
    }
}
