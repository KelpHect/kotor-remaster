use crate::Power;
use crate::table::{Table, TableError};
use ke_formats::ResRef;
use ke_math::real::ln;
use ke_reflect::Reflect;

/// What the body does while a power is prepared or cast.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Gesture {
    /// What it does when the table says nothing special.
    #[default]
    Plain,
    /// For what works on the caster.
    OnSelf,
    Dark,
    Up,
    Throw,
    /// The power itself moves the body: it jumps.
    Jump,
    /// The power itself moves the body: it is a beast.
    Monster,
    /// K2: a Wookiee or somebody else gets furious.
    Fury,
    /// K2.
    MonsterFury,
    /// K2.
    Crush,
}

impl Gesture {
    /// K1 0x0059ba20, K2 0x006c1490.
    fn read(text: Option<&str>) -> Self {
        match text.unwrap_or_default().to_ascii_lowercase().as_str() {
            "self" => Self::OnSelf,
            "dark" => Self::Dark,
            "up" => Self::Up,
            "throw" => Self::Throw,
            "jump" => Self::Jump,
            "monster" => Self::Monster,
            "fury" => Self::Fury,
            "monsterfury" => Self::MonsterFury,
            "crush" => Self::Crush,
            _ => Self::Plain,
        }
    }
}

/// How something flies to its target.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Reflect)]
pub enum FlightPath {
    /// Straight.
    #[default]
    Straight,
    /// After a target that moves.
    Homing,
    /// In an arc.
    Ballistic,
    /// In a high arc.
    HighBallistic,
    /// Faster and faster.
    Accelerating,
    /// In a spiral.
    Spiral,
    /// Without leaving the hand of the thrower for the eye: a beam.
    Linked,
    /// Along the ground.
    Bounce,
    /// In pieces.
    Burst,
    /// Like a grenade.
    Grenade,
}

impl FlightPath {
    fn read(text: Option<&str>) -> Self {
        match text.unwrap_or_default().to_ascii_lowercase().as_str() {
            "homing" => Self::Homing,
            "ballistic" => Self::Ballistic,
            "highballistic" => Self::HighBallistic,
            "accelerating" => Self::Accelerating,
            "spiral" => Self::Spiral,
            "linked" => Self::Linked,
            "bounce" => Self::Bounce,
            "burst" => Self::Burst,
            "grenade" => Self::Grenade,
            _ => Self::Straight,
        }
    }

    /// The path that a script asks for: `PROJECTILE_PATH_TYPE_*`, or none for the power's own. A number that isn't one of
    /// those is `None`, and then nothing is cast. K1 0x0052ee50.
    pub fn from_script(number: i32) -> Option<Option<Self>> {
        Some(match number {
            0 => None,
            1 => Some(Self::Homing),
            2 => Some(Self::Ballistic),
            3 => Some(Self::HighBallistic),
            4 => Some(Self::Accelerating),
            _ => return None,
        })
    }
}

/// What flies from the caster to the target of a power.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Projectile {
    /// What it looks like. Empty for a lightsaber.
    pub model: ResRef,
    pub path: FlightPath,
}

impl Power {
    /// How long the power takes to get to a target so many metres away, in milliseconds, when it flies on its own path or on
    /// another one. K1 0x004cb9e0.
    pub fn flight_time(&self, distance: f32, path: Option<FlightPath>) -> u32 {
        let Some(projectile) = self.projectile else { return 0 };
        let distance = f64::from(distance);
        let speed = f64::from((ln(distance) * 3.0 + 2.0) as f32);
        let speed = match path.unwrap_or(projectile.path) {
            FlightPath::Homing => speed + speed,
            FlightPath::HighBallistic => return 2000,
            FlightPath::Accelerating => speed * 1.5,
            FlightPath::Linked => distance * 0.5,
            FlightPath::Bounce => speed * f64::from(0.4_f32),
            _ => speed,
        } as f32;
        if speed <= 0.0 {
            return 1;
        }
        let millis = (distance / f64::from(speed) * 1000.0) as u32;
        // Whatever path a script asks for, only the power's own can be longer.
        if projectile.path == FlightPath::Spiral { millis + 2500 } else { millis }
    }
}

/// The part of a power that says how it reaches its target.
pub(crate) struct Delivery {
    pub range: f32,
    pub min_range: f32,
    pub gestures: [Gesture; 2],
    pub is_caught: bool,
    pub projectile: Option<Projectile>,
}

/// Reads the columns of `spells.2da`. The ranges are rows of `ranges.2da`. K1 0x0059ba20, 0x004eb3a0.
pub(crate) fn read_deliveries(powers: &Table, ranges: &Table) -> Result<impl Fn(usize) -> Delivery, TableError> {
    let column = |name| -> Result<Vec<f32>, TableError> {
        let metres = ranges.column(name)?;
        Ok((0..ranges.rows()).map(|row| metres.float(row)).collect())
    };
    let (most, least) = (column("primaryrange")?, column("secondaryrange")?);
    let (range, projectile) = (powers.column("range")?, powers.column("proj")?);
    let [conjuring, casting] = [powers.column("conjanim")?, powers.column("castanim")?];
    let (catching, model, path) =
        (powers.column("catchanim")?, powers.column("projmodel")?, powers.column("projtype")?);
    Ok(move |row| {
        let range = match range.text(row) {
            // Even what works on the caster himself reaches as far as his hand.
            Some("P" | "T") => 1,
            Some("S") => 2,
            Some("M") => 3,
            Some("L") => 4,
            Some("W") => 19,
            _ => 0,
        };
        let metres = |column: &[f32]| if range == 0 { 0.0 } else { column.get(range).copied().unwrap_or(0.0) };
        Delivery {
            range: metres(&most),
            min_range: metres(&least),
            gestures: [conjuring, casting].map(|column| Gesture::read(column.text(row))),
            is_caught: catching.text(row).is_some_and(|text| text.eq_ignore_ascii_case("catch")),
            projectile: (projectile.int(row) != 0).then(|| Projectile {
                model: model.text(row).and_then(ResRef::new).unwrap_or_default(),
                path: FlightPath::read(path.text(row)),
            }),
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PowerId;
    use crate::testing::rules;

    #[test]
    fn a_power_reaches_its_target_after_its_flight() {
        let rules = rules();
        let push = rules.power(PowerId(3)).expect("a made-up power");
        assert_eq!((push.flight_time(20.0, None), push.projectile), (0, None), "nothing flies");
        let bang = rules.power(PowerId(5)).expect("a made-up power");
        assert_eq!(bang.projectile.map(|projectile| projectile.path), Some(FlightPath::Ballistic));
        // At 10 metres it flies 3 times the logarithm of 10 and 2 more: 8.9 metres a second.
        assert_eq!([1.0, 10.0, 20.0].map(|distance| bang.flight_time(distance, None)), [500, 1122, 1820]);
        let along = |path| bang.flight_time(10.0, Some(path));
        assert_eq!(along(FlightPath::Homing), 561);
        assert_eq!([along(FlightPath::HighBallistic), along(FlightPath::Linked)], [2000, 2000], "at any distance");
        assert_eq!([along(FlightPath::Accelerating), along(FlightPath::Bounce)], [748, 2806]);
        assert_eq!([0.0, 0.5].map(|distance| bang.flight_time(distance, None)), [1, 1], "too near to have a speed");
    }

    #[test]
    fn the_ranges_come_from_their_own_table() {
        let rules = rules();
        let range = |power| rules.power(PowerId(power)).expect("a made-up power").range;
        assert_eq!([1, 2, 3, 4, 5].map(range), [2.0, 2.0, 16.0, 0.0, 10.0]);
    }
}
