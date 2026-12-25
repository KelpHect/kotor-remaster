//! The actions that only calculate: their answer depends on nothing but their arguments and the random numbers.
//!
//! The games differ in rounding. K1 keeps what it is calculating in 64 bits, because its C library sets the processor to
//! that (0x007017a8), and rounds the result to 32. K2 was built by another compiler, which rounds each step.

use ke_formats::Game;
use ke_math::{Vec3, real};

use crate::{Action, Answer, Args, Fault, Location, Random, Talent, Text};

/// Radians in a degree.
const RADIANS: f64 = 0.017_453_292_519_943_295;
/// The same in 32 bits.
const RADIANS_32: f32 = 0.017_453_292;

/// The actions that [`calculate`] answers.
pub const CALCULATED: [Action; 56] = [
    Action::abs,
    Action::fabs,
    Action::sin,
    Action::cos,
    Action::tan,
    Action::asin,
    Action::acos,
    Action::atan,
    Action::log,
    Action::sqrt,
    Action::pow,
    Action::Random,
    Action::d2,
    Action::d3,
    Action::d4,
    Action::d6,
    Action::d8,
    Action::d10,
    Action::d12,
    Action::d20,
    Action::d100,
    Action::GetStringLength,
    Action::GetStringUpperCase,
    Action::GetStringLowerCase,
    Action::GetStringLeft,
    Action::GetStringRight,
    Action::GetSubString,
    Action::InsertString,
    Action::FindSubString,
    Action::IntToFloat,
    Action::FloatToInt,
    Action::IntToString,
    Action::IntToHexString,
    Action::StringToInt,
    Action::StringToFloat,
    Action::FloatToString,
    Action::FeetToMeters,
    Action::YardsToMeters,
    Action::RoundsToSeconds,
    Action::TurnsToSeconds,
    Action::Vector,
    Action::VectorMagnitude,
    Action::VectorNormalize,
    Action::AngleToVector,
    Action::VectorToAngle,
    Action::Location,
    Action::GetPositionFromLocation,
    Action::GetFacingFromLocation,
    Action::GetDistanceBetweenLocations,
    Action::GetDistanceBetweenLocations2D,
    Action::TalentSpell,
    Action::TalentFeat,
    Action::TalentSkill,
    Action::GetTypeFromTalent,
    Action::GetIdFromTalent,
    Action::GetIsTalentValid,
];

/// Answers an action if it only calculates. `None` means that the game has to.
///
/// `HoursToSeconds` isn't among them: it depends on the module, see [`hours_to_seconds`].
///
/// # Errors
///
/// Fails when the arguments aren't those of the action.
pub fn calculate(game: Game, action: Action, args: &Args, random: &mut Random) -> Result<Option<Answer>, Fault> {
    let float = |index| args.float(index);
    let int = |index| args.int(index);
    let maths = Maths(game);
    Ok(Some(match action {
        Action::abs => int(0)?.wrapping_abs().into(),
        Action::fabs => float(0)?.abs().into(),
        Action::sin => maths.turn(float(0)?, real::sin).into(),
        Action::cos => maths.turn(float(0)?, real::cos).into(),
        Action::tan => maths.turn(float(0)?, real::tan).into(),
        Action::asin => maths.angle_within_one(float(0)?, real::asin).into(),
        Action::acos => maths.angle_within_one(float(0)?, real::acos).into(),
        Action::atan => maths.degrees(real::atan(float(0)?.into())).into(),
        Action::log => maths.above_zero(float(0)?, real::ln).into(),
        Action::sqrt => maths.above_zero(float(0)?, f64::sqrt).into(),
        Action::pow => power(float(0)?, float(1)?).into(),

        Action::Random => random.below(int(0)?).into(),
        Action::d2 => random.dice(int(0)?, 2).into(),
        Action::d3 => random.dice(int(0)?, 3).into(),
        Action::d4 => random.dice(int(0)?, 4).into(),
        Action::d6 => random.dice(int(0)?, 6).into(),
        Action::d8 => random.dice(int(0)?, 8).into(),
        Action::d10 => random.dice(int(0)?, 10).into(),
        Action::d12 => random.dice(int(0)?, 12).into(),
        Action::d20 => random.dice(int(0)?, 20).into(),
        Action::d100 => random.dice(int(0)?, 100).into(),

        Action::GetStringLength => (args.string(0)?.len() as i32).into(),
        Action::GetStringUpperCase => Text::new(&args.string(0)?.as_bytes().to_ascii_uppercase()).into(),
        Action::GetStringLowerCase => Text::new(&args.string(0)?.as_bytes().to_ascii_lowercase()).into(),
        Action::GetStringLeft => left(args.string(0)?, int(1)?).into(),
        Action::GetStringRight => right(args.string(0)?, int(1)?).into(),
        Action::GetSubString => part(args.string(0)?, int(1)?, int(2)?).into(),
        Action::InsertString => insert(args.string(0)?, args.string(1)?, int(2)?).into(),
        Action::FindSubString => find(args.string(0)?, args.string(1)?).into(),

        Action::IntToFloat => (int(0)? as f32).into(),
        Action::FloatToInt => float_to_int(float(0)?).into(),
        Action::IntToString => Text::from(&*int(0)?.to_string()).into(),
        Action::IntToHexString => Text::from(&*format!("0x{:08x}", int(0)?)).into(),
        Action::StringToInt => string_to_int(args.string(0)?, game).into(),
        Action::StringToFloat => string_to_float(args.string(0)?).into(),
        Action::FloatToString => float_to_string(float(0)?, int(1)?, int(2)?, game).into(),
        Action::FeetToMeters => (float(0)? * 0.3048).into(),
        Action::YardsToMeters => (float(0)? * 0.9144).into(),
        // K1 0x00544e50.
        Action::RoundsToSeconds => ((f64::from(int(0)?) * 3.0) as f32).into(),
        Action::TurnsToSeconds => ((f64::from(int(0)?) * 30.0) as f32).into(),

        Action::Vector => Vec3::new(float(0)?, float(1)?, float(2)?).into(),
        Action::VectorMagnitude => maths.length(args.vector(0)?).0.into(),
        Action::VectorNormalize if args.vector(0)? == Vec3::ZERO => Vec3::ZERO.into(),
        Action::VectorNormalize => maths.normalize(args.vector(0)?).into(),
        Action::AngleToVector => {
            let degrees = float(0)?;
            direction(match game {
                Game::K1 => f64::from(degrees) * f64::from(RADIANS_32),
                Game::K2 => (degrees * RADIANS_32).into(),
            })
            .into()
        }
        Action::VectorToAngle => maths.vector_to_angle(args.vector(0)?).into(),
        Action::Location => {
            let orientation = maths.normalize(direction(maths.radians(float(1)?)));
            Location { position: args.vector(0)?, orientation }.into()
        }
        Action::GetPositionFromLocation => args.location(0)?.position.into(),
        Action::GetFacingFromLocation => {
            let orientation = args.location(0)?.orientation;
            maths.degrees(real::atan2(orientation.y.into(), orientation.x.into())).into()
        }
        Action::GetDistanceBetweenLocations => {
            maths.length(args.location(0)?.position - args.location(1)?.position).0.into()
        }
        Action::GetDistanceBetweenLocations2D => {
            let way = args.location(0)?.position - args.location(1)?.position;
            maths.length(Vec3 { z: 0.0, ..way }).0.into()
        }

        // K1 0x00544c70, 0x00544d70 and 0x00539f90.
        Action::TalentSpell => Talent { kind: 0, id: int(0)?, ..Talent::default() }.into(),
        Action::TalentFeat => Talent { kind: 1, id: int(0)?, ..Talent::default() }.into(),
        Action::TalentSkill => Talent { kind: 2, id: int(0)?, ..Talent::default() }.into(),
        Action::GetTypeFromTalent => args.talent(0)?.kind.into(),
        Action::GetIdFromTalent => args.talent(0)?.id.into(),
        Action::GetIsTalentValid => (args.talent(0)?.kind != -1).into(),
        _ => return Ok(None),
    }))
}

/// How many seconds a number of the game's hours takes, in a module whose hours have this many minutes (K1 0x00544e50).
pub fn hours_to_seconds(hours: i32, minutes_per_hour: u8) -> f32 {
    (f64::from(minutes_per_hour) * f64::from(hours) * 60.0) as f32
}

/// Maths with the rounding of a game. K1 0x0053f5c0, K2 0x0068c4a0.
struct Maths(Game);

impl Maths {
    fn radians(&self, degrees: f32) -> f64 {
        let factor = match self.0 {
            Game::K1 => RADIANS,
            Game::K2 => RADIANS_32.into(),
        };
        f64::from(degrees) * factor
    }

    fn degrees(&self, radians: f64) -> f32 {
        match self.0 {
            Game::K1 => (radians * f64::from(57.295_78_f32)) as f32,
            // One step of 32 bits less.
            Game::K2 => radians as f32 * 57.295_776,
        }
    }

    /// A function of an angle that is given in degrees.
    fn turn(&self, degrees: f32, function: fn(f64) -> f64) -> f32 {
        function(self.radians(degrees)) as f32
    }

    /// The angle in degrees that a sine or cosine belongs to, 0 for impossible ones.
    fn angle_within_one(&self, value: f32, function: fn(f64) -> f64) -> f32 {
        if value.abs() <= 1.0 { self.degrees(function(value.into())) } else { 0.0 }
    }

    /// 0 for 0 and below.
    fn above_zero(&self, value: f32, function: fn(f64) -> f64) -> f32 {
        if value > 0.0 { function(value.into()) as f32 } else { 0.0 }
    }

    /// The length, rounded and as the game goes on calculating with it. K1 0x004ab100.
    fn length(&self, vector: Vec3) -> (f32, f64) {
        let [x, y, z] = vector.to_array().map(f64::from);
        let square = z * z + y * y + x * x;
        let length = match self.0 {
            Game::K1 => square.sqrt(),
            Game::K2 => f64::from(square as f32).sqrt(),
        };
        (length as f32, if self.0 == Game::K1 { length } else { (length as f32).into() })
    }

    /// A vector that is nearly 0 becomes the X axis. K1 0x004ab180.
    fn normalize(&self, vector: Vec3) -> Vec3 {
        let (_, length) = self.length(vector);
        if length < SHORTEST { Vec3::X } else { vector * (1.0 / length) as f32 }
    }

    /// Radians from 0 to π for a vector to the left of X, and 360 less the radians for one to the right. The original
    /// mixes the two units. K1 0x005451c0.
    fn vector_to_angle(&self, vector: Vec3) -> f32 {
        let vector = self.normalize(vector);
        let angle = real::acos(vector.x.into()) as f32;
        if vector.y < 0.0 { 360.0 - angle } else { angle }
    }
}

/// Vectors below this length have no direction of their own (K1 0x007440f0, K2 0x005143c0).
const SHORTEST: f64 = 1e-9;

/// The unit vector at an angle in radians, counted from X towards Y.
fn direction(angle: f64) -> Vec3 {
    let (sin, cos) = real::sin_cos(angle);
    Vec3::new(cos as f32, sin as f32, 0.0)
}

fn power(base: f32, exponent: f32) -> f32 {
    if base.is_nan() {
        // C's own function gives 1 for an exponent of 0.
        base
    } else if base == 0.0 && (exponent < 0.0 || exponent.is_nan()) {
        0.0
    } else {
        real::pow(base.into(), exponent.into()) as f32
    }
}

fn left(text: &Text, count: i32) -> Text {
    let bytes = text.as_bytes();
    Text::new(&bytes[..bytes.len().min(count.max(0) as usize)])
}

fn right(text: &Text, count: i32) -> Text {
    let bytes = text.as_bytes();
    Text::new(&bytes[bytes.len() - bytes.len().min(count.max(0) as usize)..])
}

/// Everything from `start` on for a negative `count`, and nothing for a `start` outside of the text.
fn part(text: &Text, start: i32, count: i32) -> Text {
    let bytes = usize::try_from(start).ok().and_then(|start| text.as_bytes().get(start..)).unwrap_or_default();
    Text::new(&bytes[..bytes.len().min(usize::try_from(count).unwrap_or(usize::MAX))])
}

/// Changes nothing when `place` isn't before a letter of the text. So nothing can be added at the end.
fn insert(text: &Text, new: &Text, place: i32) -> Text {
    match usize::try_from(place) {
        Ok(place) if place < text.len() => {
            let (start, end) = text.as_bytes().split_at(place);
            Text::new(&[start, new.as_bytes(), end].concat())
        }
        _ => text.clone(),
    }
}

/// The place of the first match, or -1. Nothing is found nowhere.
fn find(text: &Text, wanted: &Text) -> i32 {
    if wanted.is_empty() {
        return -1;
    }
    let mut places = text.as_bytes().windows(wanted.len());
    places.position(|place| place == wanted.as_bytes()).map_or(-1, |place| place as i32)
}

/// Cuts off the fraction and keeps the lowest 32 of 64 bits (K1 0x006fae8c). What doesn't fit into 64 bits becomes 0.
fn float_to_int(value: f32) -> i32 {
    const TOO_LARGE: f32 = 9_223_372_036_854_775_808.0;
    if value.abs() < TOO_LARGE { value as i64 as i32 } else { 0 }
}

/// Drops spaces, tabs and line ends at the start, as C's `isspace` knows them.
fn trim(text: &Text) -> &[u8] {
    let bytes = text.as_bytes();
    &bytes[bytes.iter().take_while(|byte| matches!(byte, b' ' | b'\t'..=b'\r')).count()..]
}

fn split_sign(text: &[u8]) -> (bool, &[u8]) {
    match text {
        [b'-', rest @ ..] => (true, rest),
        [b'+', rest @ ..] => (false, rest),
        _ => (false, text),
    }
}

fn digits(text: &[u8]) -> usize {
    text.iter().take_while(|byte| byte.is_ascii_digit()).count()
}

/// The whole number at the start of a text. One that is too large wraps in K1 and becomes the largest in K2.
fn string_to_int(text: &Text, game: Game) -> i32 {
    let (negative, text) = split_sign(trim(text));
    let digits = text[..digits(text)].iter().map(|digit| u32::from(digit - b'0'));
    let wrapped = || {
        let size = digits.clone().fold(0u32, |sum, digit| sum.wrapping_mul(10).wrapping_add(digit));
        (if negative { size.wrapping_neg() } else { size }) as i32
    };
    let clamped = || {
        let size = digits.clone().fold(0i64, |sum, digit| (sum * 10 + i64::from(digit)).min(1 << 32));
        (if negative { -size } else { size }).clamp(i32::MIN.into(), i32::MAX.into()) as i32
    };
    match game {
        Game::K1 => wrapped(),
        Game::K2 => clamped(),
    }
}

/// The decimal number at the start of a text, 0 without one. The exponent may follow an `e` or a `d`.
fn string_to_float(text: &Text) -> f32 {
    let (negative, text) = split_sign(trim(text));
    let whole = digits(text);
    let fraction = if text.get(whole) == Some(&b'.') { digits(&text[whole + 1..]) } else { 0 };
    if whole + fraction == 0 {
        return 0.0;
    }
    let mut number = [&text[..whole], b".", if fraction > 0 { &text[whole + 1..][..fraction] } else { b"0" }].concat();
    let point = usize::from(text.get(whole) == Some(&b'.'));
    if let [b'e' | b'E' | b'd' | b'D', rest @ ..] = &text[whole + point + fraction..] {
        let (negative, exponent) = split_sign(rest);
        number.extend_from_slice(if negative { b"e-" } else { b"e" });
        number.extend_from_slice(&exponent[..digits(exponent)]);
        if digits(exponent) == 0 {
            number.push(b'0');
        }
    }
    let size: f64 = std::str::from_utf8(&number).ok().and_then(|number| number.parse().ok()).unwrap_or(0.0);
    (if negative { -size } else { size }) as f32
}

/// `width` letters at least, up to 18, with up to 9 decimals and always with a line end (K1 0x00536000).
fn float_to_string(value: f32, width: i32, decimals: i32, game: Game) -> Text {
    // Only K2 shows the sign of a negative zero.
    let value = if value == 0.0 && game == Game::K1 { 0.0 } else { value };
    let number = decimal(value.into(), decimals.clamp(0, 9) as usize);
    Text::from(&*format!("{number:>width$}\n", width = width.clamp(0, 18) as usize))
}

/// Prints like the original's C library: from 17 digits, a half is rounded up.
fn decimal(value: f64, decimals: usize) -> String {
    // What isn't a number is printed as if its name were digits, so rounding turns "1.#INF" into "1.#J".
    let (digits, point) = if value.is_infinite() {
        (b"1#INF".to_vec(), 1)
    } else if value.is_nan() {
        (if value.is_sign_negative() { b"1#IND".to_vec() } else { b"1#QNAN".to_vec() }, 1)
    } else {
        let text = format!("{:.16e}", value.abs());
        let (digits, exponent) = text.split_once('e').unwrap_or((&text, "0"));
        let digits = digits.bytes().filter(u8::is_ascii_digit).collect();
        (digits, exponent.parse::<i32>().unwrap_or(0) + 1)
    };
    // The number starts with a 0 that rounding may turn into a 1.
    let leading = (1 - point).max(0) as usize;
    let digit = |place: usize| match place.checked_sub(1 + leading) {
        Some(place) => digits.get(place).copied().unwrap_or(b'0'),
        None => b'0',
    };
    let whole = point.max(1) as usize;
    let mut printed: Vec<u8> = (0..=whole + decimals).map(digit).collect();
    if digit(whole + decimals + 1) >= b'5' {
        let last = printed.iter().rposition(|digit| *digit != b'9').unwrap_or(0);
        printed[last] += 1;
        printed[last + 1..].fill(b'0');
    }
    if printed[0] == b'0' {
        printed.remove(0);
    }
    if decimals > 0 {
        printed.insert(printed.len() - decimals, b'.');
    }
    if value.is_sign_negative() {
        printed.insert(0, b'-');
    }
    printed.into_iter().map(char::from).collect()
}

#[cfg(test)]
mod tests;
