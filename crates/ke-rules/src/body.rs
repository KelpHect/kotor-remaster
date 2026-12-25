use ke_formats::TwoDa;
use ke_reflect::Reflect;

use crate::table::{Source, TableError};

/// How large the bodies of a game are and how fast they move: `appearance.2da` and `creaturespeed.2da`.
#[derive(Clone, Debug, Default)]
pub struct Bodies {
    bodies: Vec<Body>,
    speeds: Vec<Speed>,
}

/// What an appearance says about a body. Lengths are in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// How near its middle comes to walls and things.
    pub radius: f32,
    /// How near its middle comes to another creature: as near as both spaces together.
    pub space: f32,
    /// How far it strikes beyond its middle.
    pub reach: f32,
    /// How much room it needs above the ground.
    pub height: f32,
    /// How large it counts in fights: from 1, tiny, to 5, huge. A human is 3.
    pub size: u8,
    /// How it moves when a player steers it.
    pub drive: Drive,
    /// The row of its speeds.
    pub speed: u16,
}

/// How a creature moves that a player steers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Drive {
    /// How it gains speed, in metres per second squared.
    pub acceleration: f32,
    /// How fast it gets.
    pub top_speed: f32,
    /// How fast it gets when it sneaks. The clip for walking is made for this speed.
    pub sneaking_speed: f32,
}

/// How fast a creature moves by itself, in metres per second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Speed {
    walk: f32,
    run: f32,
}

/// By how much effects change the speed of a creature. It never leaves the range from 0.125 to 1.5 (K1 0x004ec3b0).
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
pub struct SpeedFactor(f32);

/// The number in a template that leaves the speed to the appearance.
const BY_APPEARANCE: i32 = 7;

/// The size of a human.
const HUMAN: u8 = 3;

impl Bodies {
    /// Reads the tables that `find` gives by their names, which are in lower case and have no extension.
    ///
    /// # Errors
    ///
    /// Fails when a table or a column is missing.
    pub fn load(find: impl FnMut(&str) -> Option<TwoDa>) -> Result<Self, TableError> {
        let mut source = Source::new(find);
        let speeds = source.table("creaturespeed")?;
        let (names, walk, run) = (speeds.column("2daname")?, speeds.column("walkrate")?, speeds.column("runrate")?);
        let appearances = source.table("appearance")?;
        let [radius, space, reach, height, acceleration, top_speed, sneaking_speed] =
            ["perspace", "creperspace", "hitradius", "height", "driveaccl", "drivemaxspeed", "driveanimwalk"]
                .map(|name| appearances.column(name));
        let (radius, space, reach, height) = (radius?, space?, reach?, height?);
        let (acceleration, top_speed, sneaking_speed) = (acceleration?, top_speed?, sneaking_speed?);
        let rate = appearances.column("moverate")?;
        let size = appearances.column("sizecategory").ok();
        let body = |row: usize| {
            // An empty cell of the space takes the radius (K1 0x004ed6e0).
            let radius = radius.find_float(row).unwrap_or(Body::default().radius);
            Body {
                radius,
                space: space.find_float(row).unwrap_or(radius),
                reach: reach.float(row),
                height: height.find_float(row).unwrap_or(1.0),
                size: size.and_then(|size| u8::try_from(size.find(row)?).ok()).unwrap_or(HUMAN),
                drive: Drive {
                    acceleration: acceleration.float(row),
                    top_speed: top_speed.float(row),
                    sneaking_speed: sneaking_speed.float(row),
                },
                // A name that no row has counts as the first row, which is the player's (K1 0x005a5680).
                speed: rate
                    .text(row)
                    .and_then(|rate| {
                        (0..speeds.rows())
                            .find(|row| names.text(*row).is_some_and(|name| name.eq_ignore_ascii_case(rate)))
                    })
                    .unwrap_or(0) as u16,
            }
        };
        Ok(Self {
            bodies: (0..appearances.rows()).map(body).collect(),
            speeds: (0..speeds.rows()).map(|row| Speed { walk: walk.float(row), run: run.float(row) }).collect(),
        })
    }

    /// The body of a row of `appearance.2da`. A row that doesn't exist has the original's own numbers.
    pub fn body(&self, appearance: i32) -> Body {
        usize::try_from(appearance).ok().and_then(|row| self.bodies.get(row)).copied().unwrap_or_default()
    }

    /// The row of `creaturespeed.2da` that a creature uses, from the number in its template (K1 0x005a5680). Scripts can
    /// ask for this row.
    pub fn speed_row(&self, number: i32, appearance: i32) -> i32 {
        if number == BY_APPEARANCE { self.body(appearance).speed.into() } else { number }
    }

    /// The speeds in a row of `creaturespeed.2da`. A row that doesn't exist is that of a creature that can't walk.
    pub fn speed(&self, row: i32) -> Speed {
        usize::try_from(row).ok().and_then(|row| self.speeds.get(row)).copied().unwrap_or_default()
    }
}

impl Speed {
    /// How fast it walks. What is left of a tenth of a metre a second or less is nothing (K1 0x004f1b20).
    pub fn walk(self, factor: SpeedFactor) -> f32 {
        let speed = self.walk * factor.0;
        if speed <= 0.1 { 0.0 } else { speed }
    }

    /// How fast it runs: a metre a second at least, also for a creature that can't walk (K1 0x004f1be0).
    pub fn run(self, factor: SpeedFactor) -> f32 {
        (self.run * factor.0).max(1.0)
    }
}

impl SpeedFactor {
    /// This factor, as far as it is in range.
    pub fn new(factor: f32) -> Self {
        Self(factor.clamp(0.125, 1.5))
    }

    /// The number.
    pub fn value(self) -> f32 {
        self.0
    }
}

impl Default for SpeedFactor {
    fn default() -> Self {
        Self(1.0)
    }
}

impl Default for Body {
    /// The numbers of a creature whose appearance says nothing (K1 0x004ed6e0, 0x00679510, 0x00679870).
    fn default() -> Self {
        let drive = Drive { acceleration: 25.0, top_speed: 6.0, sneaking_speed: 0.0 };
        Self { radius: 0.6, space: 0.6, reach: 0.0, height: 1.0, size: HUMAN, drive, speed: 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::table;

    fn bodies() -> Bodies {
        let find = |name: &str| {
            Some(table(match name {
                "creaturespeed" => "2daname walkrate runrate\n0 PLAYER 3.2 5.4\n1 NOMOVE 0 0\n2 Wee_Folk 0.7 1.4",
                "appearance" => {
                    "
moverate perspace creperspace hitradius height driveaccl drivemaxspeed driveanimwalk sizecategory
0 WEE_FOLK 0.35 0.4 0.25 1.6 50 5.4 1.7 2
1 sidewise 0.7 **** 1 **** 5 1.5 0.75 5
2 NOMOVE **** **** **** 1 0 0 0 ****"
                }
                _ => return None,
            }))
        };
        Bodies::load(find).expect("the made-up tables are whole")
    }

    #[test]
    fn a_body_has_the_size_of_its_appearance() {
        let bodies = bodies();
        let size = |row| {
            let body = bodies.body(row);
            (body.radius, body.space, body.height)
        };
        assert_eq!(size(0), (0.35, 0.4, 1.6));
        assert_eq!(size(1), (0.7, 0.7, 1.0), "the space is the radius when nothing else is said");
        assert_eq!(size(2), (0.6, 0.6, 1.0));
        assert_eq!([0, 1, 2].map(|row| bodies.body(row).reach), [0.25, 1.0, 0.0]);
        assert_eq!([0, 1, 2].map(|row| bodies.body(row).size), [2, 5, 3]);
        assert_eq!((bodies.body(3), bodies.body(-1)), (Body::default(), Body::default()), "there are no such rows");
        let drive = Drive { acceleration: 5.0, top_speed: 1.5, sneaking_speed: 0.75 };
        assert_eq!(bodies.body(1).drive, drive);
    }

    #[test]
    fn a_template_names_the_speed_or_leaves_it_to_the_appearance() {
        let bodies = bodies();
        assert_eq!(bodies.speed_row(1, 0), 1);
        assert_eq!(bodies.speed_row(7, 0), 2, "the case of the name doesn't matter");
        assert_eq!(bodies.speed_row(7, 1), 0, "nobody knows that name");
        assert_eq!(bodies.speed(2), Speed { walk: 0.7, run: 1.4 });
        assert_eq!(bodies.speed(40), Speed::default());
    }

    #[test]
    fn effects_change_the_speed_within_limits() {
        let speed = Speed { walk: 0.8, run: 5.4 };
        let factors = [0.0, 0.125, 0.5, 1.5, 9.0].map(SpeedFactor::new);
        assert_eq!(factors.map(SpeedFactor::value), [0.125, 0.125, 0.5, 1.5, 1.5]);
        assert_eq!(factors.map(|factor| speed.walk(factor)), [0.0, 0.0, 0.4, 1.2, 1.2], "a tenth is nothing");
        assert_eq!(factors.map(|factor| speed.run(factor)), [1.0, 1.0, 2.7, 5.4 * 1.5, 5.4 * 1.5]);
    }
}
