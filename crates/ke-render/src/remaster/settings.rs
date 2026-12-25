use ke_reflect::Reflect;

/// How the Remaster looks, apart from what the files of the areas say.
///
/// A change shows in the next frame.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(default)]
pub struct RemasterSettings {
    /// How much brighter the whole picture is. One stop is twice the light.
    #[reflect(unit = "stops", range = -4.0..=4.0)]
    pub exposure: f32,
}
