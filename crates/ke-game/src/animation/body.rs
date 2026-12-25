use ke_formats::model::Event;
use ke_formats::{Game, ResRef};

use super::clips::{Clip, Traits};
use super::number::{Animation, Stance};
use crate::appearance;
use crate::content::Content;
use crate::object::Object;
use crate::trap;

/// What an object has to move with: its kind, and the clips of its model.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Body<'a> {
    content: &'a Content,
    pub kind: Kind,
    model: ResRef,
    /// The model whose clips it plays before those of its own.
    stunt: Option<ResRef>,
}

/// The kinds of objects that move. Each has clips of its own for the same [`Animation`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Creature(Stance),
    Door,
    Placeable,
    Trigger,
}

impl<'a> Body<'a> {
    /// The body of an object, if it is one that moves.
    pub fn of(object: &Object, content: &'a Content) -> Option<Self> {
        let (kind, model) = if let Some(creature) = object.creature() {
            (Kind::Creature(appearance::stance(creature, content)), appearance::body_model(creature, content))
        } else if let Some(door) = object.door() {
            (Kind::Door, appearance::door_model(door, content))
        } else if let Some(placeable) = object.placeable() {
            (Kind::Placeable, appearance::placeable_model(placeable, content))
        } else {
            let trigger = object.trigger()?;
            (Kind::Trigger, trigger.trap.as_ref().and_then(|trap| trap::model(trap, content)))
        };
        Some(Self { content, kind, model: model.unwrap_or_default(), stunt: object.animation.stunt() })
    }

    /// The row of `animations.2da` for an animation. When there is none, the number stays as it is.
    fn row(&self, animation: Animation) -> u16 {
        let number = animation.0;
        match self.kind {
            Kind::Creature(stance) => animation.row(self.content.game(), stance),
            // K1 0x006e5ac0.
            Kind::Door => match number {
                10014 | 10077 | 10213..=10216 => 328,
                10022 => 333,
                10050 => 331,
                10051 => 332,
                10072 => 330,
                10153 => 366,
                10269 => 344,
                _ => number,
            },
            // K1 0x006e53f0.
            Kind::Placeable => match number {
                10000 => 304,
                10014 | 10077 | 10213..=10216 => 305,
                10072..=10076 => 307 + number - 10072,
                10106..=10108 => 316 + number - 10106,
                10110..=10116 => 319 + number - 10110,
                _ => number,
            },
            // K1 0x006e6100.
            Kind::Trigger => match number {
                10143 => 347,
                10144 => 350,
                _ => number,
            },
        }
    }

    /// How an animation is played (K1 0x0063c170 to 0x0063c5b0). One that the table doesn't know keeps the body where it is.
    pub fn traits(&self, animation: Animation) -> Traits {
        let number = animation.0;
        let known = self.content.animations().get(self.row(animation)).copied();
        let traits = known.unwrap_or(Traits { stationary: true, ..Traits::default() });
        let is_creature = matches!(self.kind, Kind::Creature(_));
        match number {
            1400..=1527 | 1600..=1727 if is_creature => Traits { looping: true, ..traits },
            1000..=1127 | 1200..=1327 if is_creature || self.kind == Kind::Placeable => Traits { once: true, ..traits },
            _ => traits,
        }
    }

    /// The name of the clip for an animation, and what the model says about it. Nothing, when the model is known and has no
    /// such clip.
    pub fn clip(&self, animation: Animation) -> Option<(ResRef, Clip)> {
        let name = match animation.of_cutscene() {
            Some((number, suffix)) => ResRef::new(&format!("cut{number:03}{suffix}"))?,
            None => self.traits(animation).name,
        };
        // A creature that has nothing for a number stands about (K1 0x0069e620).
        let name = match self.kind {
            Kind::Creature(_) if name.is_empty() => self.traits(Animation::PAUSE).name,
            Kind::Placeable if name.is_empty() => ResRef::new("default")?,
            _ => name,
        };
        if name.is_empty() {
            return None;
        }
        match self.find(name) {
            Some(clip) => Some((name, clip.clone())),
            None => (!self.content.models().contains(self.model)).then(|| (name, Clip::default())),
        }
    }

    fn find(&self, clip: ResRef) -> Option<&'a Clip> {
        let find = |model| self.content.models().find(model, clip);
        self.stunt.and_then(find).or_else(|| find(self.model))
    }

    pub fn game(&self) -> Game {
        self.content.game()
    }

    /// What happens in one of the clips.
    pub fn events(&self, clip: ResRef) -> &'a [Event] {
        self.find(clip).map(|clip| clip.events.as_slice()).unwrap_or_default()
    }

    /// How long the clip for an animation takes at its own speed, in milliseconds (K1 0x0069d250).
    pub fn millis(&self, animation: Animation) -> f32 {
        self.clip(animation).map_or(0.0, |(_, clip)| clip.length.max(0.0) * 1000.0)
    }

    /// Whether an animation plays on top of what the body does, and leaves the legs alone (K1 0x0069e8d0).
    pub fn is_on_top(&self, animation: Animation) -> bool {
        let gesture = matches!(
            animation.0,
            10029 | 10030 | 10034 | 10038..=10042 | 10070 | 10071 | 10129 | 10130 | 10136 | 10154 | 10155 | 10302
        );
        matches!(self.kind, Kind::Creature(_)) && gesture || self.traits(animation).overlay
    }

    /// Whether the clip for an animation runs from its end to its start (K1 0x0069e8d0).
    pub fn is_backwards(&self, animation: Animation) -> bool {
        matches!(self.kind, Kind::Creature(_))
            && matches!(animation.0, 10003 | 10081 | 10083 | 10212 | 10238 | 10256 | 10258 | 10271)
    }
}
