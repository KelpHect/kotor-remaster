use super::Animation;
use crate::door::Leaf;
use crate::object::Object;
use crate::placeable::Pose;

/// What a door or a placeable shows of how it stands. Nothing for all others, which show what the rules ask of them.
pub(crate) fn shown(object: &Object) -> Option<Animation> {
    if let Some(door) = object.door() {
        return Some(match door.goal() {
            Leaf::Closed => Animation::CLOSED,
            Leaf::OpenFromFront => Animation::OPEN_ONE_WAY,
            Leaf::OpenFromBehind => Animation::OPEN_OTHER_WAY,
            Leaf::Destroyed => Animation::DESTROYED,
        });
    }
    Some(match object.placeable()?.pose {
        Pose::Resting => Animation::PAUSE,
        Pose::Open => Animation::OPEN,
        Pose::Closed => Animation::SHUT,
        Pose::Destroyed => Animation::DESTROYED,
        Pose::On => Animation::ON,
        Pose::Off => Animation::OFF,
        // Between the third and the fourth, one number belongs to something else.
        Pose::Loop(number @ 0..=3) => Animation(10105 + u16::from(number)),
        Pose::Loop(number) => Animation(10106 + u16::from(number)),
    })
}

/// How a placeable stands when it does this.
pub(crate) fn pose(animation: Animation) -> Option<Pose> {
    Some(match animation {
        Animation::PAUSE => Pose::Resting,
        Animation::OPEN => Pose::Open,
        Animation::SHUT => Pose::Closed,
        Animation::DESTROYED => Pose::Destroyed,
        Animation::ON => Pose::On,
        Animation::OFF => Pose::Off,
        Animation(number @ 10106..=10108) => Pose::Loop((number - 10105) as u8),
        Animation(number @ 10110..=10116) => Pose::Loop((number - 10106) as u8),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::Kind;
    use crate::placeable::Placeable;

    #[test]
    fn a_placeable_shows_the_pose_that_an_animation_gave_it() {
        let numbers = (10072..=10076).chain(10106..=10108).chain(10110..=10116).chain([10000]);
        for animation in numbers.map(Animation) {
            let pose = pose(animation).expect("placeables do this");
            let part = Placeable { pose, ..Placeable::default() };
            assert_eq!(shown(&Object::new(Kind::Placeable(Box::new(part)), "box")), Some(animation));
        }
        assert_eq!(pose(Animation::WALK), None);
    }
}
