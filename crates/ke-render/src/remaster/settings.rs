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
    /// How much edges are sharpened in the end.
    #[reflect(range = 0.0..=1.0)]
    pub sharpness: f32,
    /// How many pictures a second there should be at least when the player lets us choose how large the world is drawn.
    #[reflect(unit = "1/s", range = 30.0..=240.0)]
    pub frame_rate: f32,
    /// How much of the light of a sun spreads over the picture. 1 is a good lens.
    #[reflect(range = 0.0..=5.0)]
    pub glare: f32,
    /// Holds the time of day of the sky. Nothing leaves it to the area.
    #[reflect(unit = "h", range = 0.0..=24.0)]
    pub hour: Option<f32>,
}

/// How edges and small details become smooth.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub enum Antialiasing {
    /// Not at all.
    Off,
    /// By what the frames before have shown of the same things.
    Temporal,
    /// By AMD's FSR, version 4 on cards that can run it, or else 3.1. Where it can't be had, [`Self::Temporal`] takes its
    /// place.
    Fsr,
    /// By [`Self::Temporal`] when the drawing is as large as the display, where both look alike and FSR costs more, and else
    /// by [`Self::Fsr`].
    #[default]
    Best,
}

impl Default for RemasterSettings {
    fn default() -> Self {
        Self {
            exposure: 0.0,
            bloom: 0.04,
            antialiasing: Antialiasing::default(),
            sharpness: 0.6,
            frame_rate: 60.0,
            glare: 1.0,
            hour: None,
        }
    }
}
