use ke_formats::model::Property;
use ke_math::Vec3;

/// The numbers of an emitter at one moment. A clip can change each of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EmitterValues {
    /// How many particles are born in a second, along a metre of the emitter's way, or in one burst.
    pub birth_rate: f32,
    /// By how much the birth rate differs at random.
    pub random_birth_rate: f32,
    /// How many seconds a particle lives. Below 0 it lives forever and always looks as at its start.
    pub life: f32,
    /// The speed of a new particle, in metres per second.
    pub velocity: f32,
    /// By how much the speed differs at random.
    pub random_velocity: f32,
    /// The width and depth of the area where particles are born, in centimetres.
    pub area: [f32; 2],
    /// The angle in which particles leave, in radians from one side to the other.
    pub spread: f32,
    /// How fast they spin, in radians per second.
    pub rotation: f32,
    /// How quickly they fall: 1 is as quickly as things do. Smoke has less than 0.
    pub mass: f32,
    /// How much of its vertical speed a particle keeps when it bounces. Those that fly to a target keep it of all speed.
    pub bounce: f32,
    /// How many seconds the end of a streak is behind.
    pub blur_length: f32,
    /// How quickly the pictures of the texture follow each other.
    pub pictures_per_second: f32,
    /// The first picture that is shown.
    pub first_picture: f32,
    /// The last picture that is shown.
    pub last_picture: f32,
    /// How far particles aim beside their target, from one side to the other.
    pub target_size: f32,
    /// How near its target a pulled particle dies.
    pub threshold: f32,
    /// The part of its speed that a pulled particle keeps in a second.
    pub drag: f32,
    /// How strongly the target pulls.
    pub pull: f32,
    /// How far the curve to the target goes on straight from the emitter, and comes in straight at the target.
    pub curve: [f32; 2],
    /// How soon particles keep to the curve: the smaller, the sooner.
    pub combine_time: f32,
    /// Width and height at the three points of a particle's life. Without any height they are square.
    pub size: Phases<[f32; 2]>,
    /// The colour at these points.
    pub color: Phases<Vec3>,
    /// The opacity at these points.
    pub alpha: Phases<f32>,
    /// The shares of a life at which the three points lie. When the first is 255, there is no middle.
    pub phases: [f32; 3],
    /// What only bolts have.
    pub lightning: Lightning,
}

/// The numbers of a bolt.
///
/// It is a line of points along a curve through a few control points, and each point strays from the curve.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Lightning {
    /// How many seconds it keeps its shape.
    pub delay: f32,
    /// How far a point strays across the bolt, in its middle.
    pub radius: f32,
    /// How far a point strays along the bolt: 1 is half the way to the next one.
    pub scale: f32,
    /// How many points it has for each metre.
    pub subdivision: f32,
    /// By how many degrees the direction in which points stray turns from one to the next.
    pub zigzag: f32,
    /// How many control points it has for each metre, besides its ends.
    pub control_points: f32,
    /// How far a control point strays.
    pub control_radius: f32,
    /// How many seconds the control points stay.
    pub control_delay: f32,
    /// By how many degrees the curve bends at them.
    pub tangent_spread: f32,
    /// How far it goes straight on there.
    pub tangent_length: f32,
}

/// A number at the start, in the middle and at the end of a life.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Phases<T> {
    /// At the start.
    pub start: T,
    /// In the middle.
    pub middle: T,
    /// At the end.
    pub end: T,
}

impl EmitterValues {
    /// Stands for a life without a middle.
    pub(crate) const NO_MIDDLE: f32 = 255.0;

    /// Asks for every number of an emitter, with the value it has when its file doesn't say it (K1 0x0049b380).
    pub fn read(mut number: impl FnMut(Property, f32) -> f32, mut color: impl FnMut(Property, Vec3) -> Vec3) -> Self {
        let mut number_or = |property, default| number(property, default);
        let mut n = |property| number_or(property, 0.0);
        let values = Self {
            birth_rate: n(Property::EMITTER_BIRTH_RATE),
            random_birth_rate: n(Property::EMITTER_RANDOM_BIRTH_RATE),
            life: n(Property::EMITTER_LIFE_EXPECTANCY),
            velocity: n(Property::EMITTER_VELOCITY),
            random_velocity: n(Property::EMITTER_RANDOM_VELOCITY),
            area: [n(Property::EMITTER_X_SIZE), n(Property::EMITTER_Y_SIZE)],
            spread: n(Property::EMITTER_SPREAD),
            rotation: n(Property::EMITTER_ROTATION),
            mass: n(Property::EMITTER_MASS),
            bounce: n(Property::EMITTER_BOUNCE),
            blur_length: 1.0,
            pictures_per_second: n(Property::EMITTER_FPS),
            first_picture: n(Property::EMITTER_FRAME_START),
            last_picture: n(Property::EMITTER_FRAME_END),
            target_size: n(Property::EMITTER_TARGET_SIZE),
            threshold: n(Property::EMITTER_THRESHOLD),
            drag: n(Property::EMITTER_DRAG),
            pull: n(Property::EMITTER_GRAVITY),
            curve: [n(Property::EMITTER_BEZIER_2), n(Property::EMITTER_BEZIER_3)],
            combine_time: n(Property::EMITTER_COMBINE_TIME),
            size: Phases {
                start: [n(Property::EMITTER_SIZE_START), n(Property::EMITTER_SIZE_START_Y)],
                middle: [n(Property::EMITTER_SIZE_MID), n(Property::EMITTER_SIZE_MID_Y)],
                end: [n(Property::EMITTER_SIZE_END), n(Property::EMITTER_SIZE_END_Y)],
            },
            color: Phases {
                start: color(Property::EMITTER_COLOR_START, Vec3::ZERO),
                middle: color(Property::EMITTER_COLOR_MID, Vec3::ZERO),
                end: color(Property::EMITTER_COLOR_END, Vec3::ZERO),
            },
            alpha: Phases {
                start: n(Property::EMITTER_ALPHA_START),
                middle: n(Property::EMITTER_ALPHA_MID),
                end: n(Property::EMITTER_ALPHA_END),
            },
            phases: [Self::NO_MIDDLE; 3],
            lightning: Lightning {
                delay: n(Property::EMITTER_LIGHTNING_DELAY),
                radius: n(Property::EMITTER_LIGHTNING_RADIUS),
                scale: n(Property::EMITTER_LIGHTNING_SCALE),
                subdivision: n(Property::EMITTER_LIGHTNING_SUBDIVISION),
                zigzag: n(Property::EMITTER_LIGHTNING_ZIGZAG),
                control_points: n(Property::EMITTER_CONTROL_POINT_COUNT),
                control_radius: n(Property::EMITTER_CONTROL_POINT_RADIUS),
                control_delay: n(Property::EMITTER_CONTROL_POINT_DELAY),
                tangent_spread: n(Property::EMITTER_TANGENT_SPREAD),
                tangent_length: n(Property::EMITTER_TANGENT_LENGTH),
            },
        };
        Self {
            blur_length: number_or(Property::EMITTER_BLUR_LENGTH, values.blur_length),
            phases: [
                number_or(Property::EMITTER_PERCENT_START, Self::NO_MIDDLE),
                number_or(Property::EMITTER_PERCENT_MID, Self::NO_MIDDLE),
                number_or(Property::EMITTER_PERCENT_END, Self::NO_MIDDLE),
            ],
            ..values
        }
    }
}
