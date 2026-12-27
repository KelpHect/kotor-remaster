use ke_reflect::Reflect;

/// A world of bare rock. Lengths are in kilometres, colours are the share of light that the ground throws back, linear.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Moon {
    /// Another number gives another moon of the same nature.
    pub seed: u32,
    /// From the middle to the surface.
    #[reflect(unit = "km", range = 100.0..=10_000.0)]
    pub radius: f32,
    /// How high hills and hollows of the first crust are.
    #[reflect(unit = "km", range = 0.0..=10.0)]
    pub crust: f32,
    /// The old rock.
    pub highlands: Ground,
    /// Lava that filled the low places, if it ever came.
    #[reflect(default)]
    pub seas: Option<Seas>,
    /// What fell on it.
    pub craters: Craters,
}

/// The colour of one kind of ground.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Ground {
    /// Red, green and blue.
    pub color: [f32; 3],
    /// The colour of the other kind of rock in it.
    pub other: [f32; 3],
}

/// Plains of lava.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Seas {
    /// Their rock.
    pub ground: Ground,
    /// The basins that they fill.
    pub basins: Vec<Basin>,
    /// How much of the ground between the basins lies low enough for small seas, 0 to 1.
    #[reflect(range = 0.0..=1.0)]
    pub spread: f32,
}

/// The scar of a giant impact.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct Basin {
    /// Degrees north and degrees east of the middle of the near side.
    pub at: [f32; 2],
    /// Across its main ring.
    #[reflect(unit = "km", range = 100.0..=3000.0)]
    pub diameter: f32,
    /// How high the lava stands in it, from 0 for none to 1 for up to the rim.
    #[reflect(range = 0.0..=1.0)]
    pub filled: f32,
}

/// Craters. Twice as large is about a quarter as many.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Craters {
    /// How many are wider than 20 km.
    #[reflect(range = 0..=20_000)]
    pub count: u32,
    /// The widest.
    #[reflect(unit = "km", range = 20.0..=600.0)]
    pub largest: f32,
    /// The share that fell after the seas had set.
    #[reflect(range = 0.0..=1.0)]
    pub young: f32,
    /// How many large ones are fresh enough for rays.
    #[reflect(range = 0..=60)]
    pub rays: u32,
    /// What lies below the weathered surface and shows in rays.
    pub fresh: [f32; 3],
}
