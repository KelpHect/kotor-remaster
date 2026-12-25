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
}

impl Default for RemasterSettings {
    fn default() -> Self {
        Self { exposure: 0.0, bloom: 0.06 }
    }
}
