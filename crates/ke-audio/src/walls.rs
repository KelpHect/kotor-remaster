use ke_frame::ObjectId;
use ke_math::Vec3;

/// What stands in an area, as far as sounds meet it.
pub trait Walls {
    /// The first thing that a straight line meets on its way between two places, leaving out the object `except`.
    fn first_hit(&self, from: Vec3, to: Vec3, except: Option<ObjectId>) -> Option<Hit>;
}

/// Where a line meets something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// The place.
    pub place: Vec3,
    /// What is there.
    pub barrier: Barrier,
}

/// Something that keeps sounds away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Barrier {
    /// The walls and the ground of a room.
    Wall,
    /// A closed door.
    Door(ObjectId),
    /// A placeable.
    Placeable(ObjectId),
}

/// How much of a sound is kept away on its way to the listener, from 0 to 1 (K1 0x0050ccf0, K2 0x00521110).
pub(crate) fn kept_away(walls: &dyn Walls, sound: Vec3, listener: Vec3) -> f32 {
    let (mut from, mut except, mut sum) = (sound, None, 0.0_f32);
    while sum <= 1.0
        && let Some(hit) = walls.first_hit(from, listener, except)
    {
        let (share, object) = match hit.barrier {
            Barrier::Wall => (0.4, None),
            Barrier::Door(door) => (0.55, Some(door)),
            Barrier::Placeable(placeable) => (0.4, Some(placeable)),
        };
        sum += share;
        except = object;
        // The way goes on a little behind it.
        let left = listener - hit.place;
        if left.length() <= 0.1 {
            break;
        }
        from = hit.place + left.normalize_or_zero() * 0.1;
    }
    sum.min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Things that stand across the x axis, in their order.
    struct Row(Vec<(f32, Barrier)>);

    impl Walls for Row {
        fn first_hit(&self, from: Vec3, to: Vec3, except: Option<ObjectId>) -> Option<Hit> {
            let is_other = |barrier: &Barrier| match barrier {
                Barrier::Wall => true,
                Barrier::Door(object) | Barrier::Placeable(object) => Some(*object) != except,
            };
            let hit = self.0.iter().find(|(x, barrier)| from.x < *x && *x < to.x && is_other(barrier));
            hit.map(|(x, barrier)| Hit { place: Vec3::new(*x, 0.0, 0.0), barrier: *barrier })
        }
    }

    #[test]
    fn everything_on_the_way_adds_up() {
        let door = Barrier::Door(ObjectId::new(1));
        let crate_ = Barrier::Placeable(ObjectId::new(2));
        let kept = |row: &[(f32, Barrier)]| {
            let kept = kept_away(&Row(row.to_vec()), Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0));
            (kept * 100.0).round() as u32
        };
        assert_eq!(kept(&[]), 0);
        assert_eq!(kept(&[(2.0, Barrier::Wall)]), 40);
        assert_eq!(kept(&[(12.0, Barrier::Wall)]), 0, "it is behind the listener");
        assert_eq!(kept(&[(2.0, Barrier::Wall), (3.0, door)]), 95);
        assert_eq!(kept(&[(2.0, crate_), (3.0, Barrier::Wall), (4.0, crate_)]), 100);
        // The front and the back of a door are one door.
        assert_eq!(kept(&[(2.0, door), (2.3, door)]), 55);
        assert_eq!(kept(&[(9.95, Barrier::Wall)]), 40);
    }
}
