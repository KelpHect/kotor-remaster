use ke_math::{Vec2, Vec3};

/// The way that suns and moons take over an area in a day.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Course {
    /// How far north the area lies on its planet, in degrees.
    pub(crate) latitude: f32,
    /// How far north of the equator the sun stands, in degrees: 0 in spring, most in summer.
    pub(crate) season: f32,
    /// Where north is in the area, in degrees from its X towards its Y.
    pub(crate) north: f32,
}

/// An hour turns the sky by this many degrees. A day of the game has 24 hours.
const DEGREES_PER_HOUR: f32 = 15.0;

impl Course {
    /// The course on which the sun stands in this direction and at this height, in degrees, at some hour before or after
    /// noon. Also returns the hour. A sun that is higher than it gets there stands at noon.
    pub(crate) fn through(latitude: f32, season: f32, direction: f32, height: f32, is_morning: bool) -> (Self, f32) {
        let (sine, cosine) = latitude.to_radians().sin_cos();
        let (up, along) = season.to_radians().sin_cos();
        let turned = ((height.to_radians().sin() - sine * up) / (cosine * along)).clamp(-1.0, 1.0).acos().to_degrees();
        let hour = 12.0 + if is_morning { -turned } else { turned } / DEGREES_PER_HOUR;
        let level = Self { latitude, season, north: 0.0 };
        let there = level.way(hour, Vec2::ZERO).truncate().to_angle().to_degrees();
        (Self { north: (direction - there).rem_euclid(360.0), ..level }, hour)
    }

    /// The way to something in the sky at an hour, of length 1. `apart` is how far it stands from the sun, in degrees: ahead
    /// of it on its daily way, and north of that way.
    pub(crate) fn way(&self, hour: f32, apart: Vec2) -> Vec3 {
        let (sine, cosine) = self.latitude.to_radians().sin_cos();
        let (up, along) = (self.season + apart.y).to_radians().sin_cos();
        let (west, noon) = ((hour - 12.0) * DEGREES_PER_HOUR + apart.x).to_radians().sin_cos();
        let north = cosine * up - sine * along * noon;
        let turned = Vec2::from_angle(self.north.to_radians());
        // West is a quarter turn to the left of north.
        let level = turned * north + turned.perp() * (along * west);
        level.extend(sine * up + cosine * along * noon).normalize()
    }

    /// The axis around which the sky turns.
    pub(crate) fn pole(&self) -> Vec3 {
        let (up, north) = self.latitude.to_radians().sin_cos();
        (Vec2::from_angle(self.north.to_radians()) * north).extend(up)
    }

    /// How far the sky has turned at an hour, in radians.
    pub(crate) fn turned(hour: f32) -> f32 {
        (hour * DEGREES_PER_HOUR).to_radians()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn height(way: Vec3) -> f32 {
        way.z.asin().to_degrees()
    }

    #[test]
    fn a_course_goes_through_the_place_where_the_sun_was_seen() {
        for (direction, up, is_morning) in [(255.0, 44.0, false), (67.0, 46.0, true), (345.0, 5.0, false)] {
            let (course, hour) = Course::through(35.0, 20.0, direction, up, is_morning);
            let way = course.way(hour, Vec2::ZERO);
            assert_eq!(hour < 12.0, is_morning);
            assert!((height(way) - up).abs() < 0.01, "{way:?}");
            let seen = way.truncate().to_angle().to_degrees().rem_euclid(360.0);
            assert!((seen - direction).abs() < 0.05, "{seen} isn't {direction}");
        }
    }

    #[test]
    fn the_sun_rises_in_the_east_stands_in_the_south_at_noon_and_moves_evenly() {
        // North is Y, so east is X.
        let course = Course { latitude: 35.0, season: 0.0, north: 90.0 };
        let [rise, noon, set] = [6.0, 12.0, 18.0].map(|hour| course.way(hour, Vec2::ZERO));
        assert!((rise - Vec3::X).length() < 1e-3 && (set + Vec3::X).length() < 1e-3, "{rise:?} {set:?}");
        assert!(noon.y < 0.0 && (height(noon) - 55.0).abs() < 0.01, "{noon:?}");
        let minute = course.way(9.0, Vec2::ZERO).angle_between(course.way(9.0 + 1.0 / 60.0, Vec2::ZERO));
        assert!((minute.to_degrees() - 0.25).abs() < 0.01, "{}", minute.to_degrees());
    }
}
