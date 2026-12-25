use ke_math::Vec3;

use super::EmitterValues;

/// How a particle looks at a moment of its life.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Look {
    /// Half its width and height.
    pub(crate) half: [f32; 2],
    pub(crate) color: Vec3,
    pub(crate) alpha: f32,
}

/// What is drawn: streaks and strips are twice as large before the first and after the last point of their life.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Sprite,
    /// A streak or a strip.
    Band,
}

impl EmitterValues {
    /// The share of its life that is over at an age in seconds. Those that live forever, or not at all, get a hundredth of
    /// it in a second.
    pub(crate) fn share_of_life(&self, age: f32) -> f32 {
        if self.life > 0.0 { age / self.life } else { age * 0.01 }
    }

    /// How a particle looks after a share of its life (K1 0x0048f040, 0x00490820 and 0x00495b20).
    ///
    /// Without a middle, the colours and sizes go on changing after the end of the life. Single particles get there.
    pub(crate) fn look(&self, share: f32, kind: Kind) -> Look {
        let Self { size, color, alpha, phases: [first, middle, last], .. } = self;
        let at = |size: [f32; 2], color: Vec3, alpha: f32| {
            let height = if size[1] != 0.0 { size[1] } else { size[0] };
            let half = if kind == Kind::Band { 1.0 } else { 0.5 };
            Look { half: [size[0] * half, height * half], color, alpha }
        };
        let between = |a: ([f32; 2], Vec3, f32), b: ([f32; 2], Vec3, f32), share: f32| {
            let mix = |a: f32, b: f32| a * (1.0 - share) + b * share;
            let width = mix(a.0[0], b.0[0]) * 0.5;
            let height = if a.0[1] != 0.0 || b.0[1] != 0.0 { mix(a.0[1], b.0[1]) * 0.5 } else { width };
            Look { half: [width, height], color: a.1 * (1.0 - share) + b.1 * share, alpha: mix(a.2, b.2) }
        };
        let start = (size.start, color.start, alpha.start);
        let half_way = (size.middle, color.middle, alpha.middle);
        let end = (size.end, color.end, alpha.end);
        let look = if self.life < 0.0 {
            let heights = [size.start[1], size.middle[1], size.end[1]];
            let height = if heights == [0.0; 3] { size.start[0] } else { size.start[1] };
            Look { half: [size.start[0] * 0.5, height * 0.5], color: color.start, alpha: alpha.start }
        } else if *first == Self::NO_MIDDLE {
            between(start, end, share)
        } else if share >= *last {
            at(end.0, end.1, end.2)
        } else if share >= *middle {
            between(half_way, end, (share - middle) / (last - middle))
        } else if share >= *first {
            between(start, half_way, (share - first) / (middle - first))
        } else {
            at(start.0, start.1, start.2)
        };
        Look { color: look.color.clamp(Vec3::ZERO, Vec3::ONE), alpha: look.alpha.clamp(0.0, 1.0), ..look }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::Phases;
    use crate::effects::emitter::tests::values;

    #[test]
    fn the_phases_say_when_and_not_how_much() {
        // The numbers of gearsteam16 in m41aa_01a, as in the C++ test `percent_is_time_not_alpha`.
        let steam =
            EmitterValues { alpha: Phases { start: 0.3, middle: 0.12, end: 0.0 }, phases: [0.0, 0.5, 1.0], ..values() };
        assert_eq!([0.0, 0.5, 1.0].map(|share| steam.look(share, Kind::Sprite).alpha), [0.3, 0.12, 0.0]);
        assert!((steam.look(0.25, Kind::Sprite).alpha - 0.21).abs() < 1e-6);
        let no_middle = EmitterValues {
            alpha: Phases { start: 1.0, middle: 9.0, end: 0.0 },
            phases: [255.0, 0.5, 1.0],
            ..values()
        };
        assert_eq!(no_middle.look(0.5, Kind::Sprite).alpha, 0.5);
    }

    #[test]
    fn a_height_of_nothing_makes_a_square() {
        let with = |start: [f32; 2], end: [f32; 2]| {
            let size = Phases { start, middle: [0.0; 2], end };
            EmitterValues { size, phases: [255.0; 3], ..values() }.look(0.25, Kind::Sprite).half
        };
        assert_eq!(with([2.0, 0.0], [6.0, 0.0]), [1.5, 1.5]);
        assert_eq!(with([2.0, 4.0], [6.0, 0.0]), [1.5, 1.5], "one height is enough to count both");
        assert_eq!(with([2.0, 8.0], [6.0, 4.0]), [1.5, 3.5]);
    }

    #[test]
    fn what_lives_forever_stays_as_it_was() {
        let forever = EmitterValues { life: -1.0, ..values() };
        assert_eq!(forever.look(0.9, Kind::Sprite), forever.look(0.0, Kind::Sprite));
        assert_eq!(forever.look(0.0, Kind::Sprite).half[0], forever.size.start[0] * 0.5);
        assert_eq!((forever.share_of_life(50.0), values().share_of_life(0.5)), (0.5, 0.5));
    }

    #[test]
    fn bands_are_twice_as_wide_outside_of_their_phases() {
        let values = EmitterValues { phases: [0.25, 0.5, 0.75], ..values() };
        for (share, factor) in [(0.1, 2.0), (0.3, 1.0), (0.6, 1.0), (0.9, 2.0)] {
            let [sprite, band] = [Kind::Sprite, Kind::Band].map(|kind| values.look(share, kind).half[0]);
            assert_eq!(band, sprite * factor, "at {share}");
        }
    }

    #[test]
    fn colours_stay_between_dark_and_bright() {
        let values = EmitterValues {
            color: Phases { start: Vec3::splat(-1.0), middle: Vec3::ZERO, end: Vec3::splat(3.0) },
            phases: [255.0; 3],
            ..values()
        };
        assert_eq!(values.look(0.0, Kind::Sprite).color, Vec3::ZERO);
        assert_eq!(values.look(1.0, Kind::Sprite).color, Vec3::ONE);
    }
}
