//! What scripts can name: the module, the area, and everything that stands in it or lies in a pocket.
//!
//! # Changing two objects
//!
//! Look at both, decide, then write. The decision is a value of its own, so nothing is borrowed any more when it is
//! carried out, and the rule can be tested without a world.
//!
//! ```
//! use ke_frame::ObjectId;
//! use ke_game::object::{Object, Objects};
//!
//! /// What a blow does.
//! struct Blow {
//!     damage: i32,
//! }
//!
//! fn decide(attacker: &Object, target: &Object) -> Option<Blow> {
//!     (attacker.position().distance(target.position()) < 2.0).then_some(Blow { damage: 5 })
//! }
//!
//! fn strike(objects: &mut Objects, attacker: ObjectId, target: ObjectId) {
//!     let (Some(from), Some(to)) = (objects.get(attacker), objects.get(target)) else { return };
//!     let Some(blow) = decide(from, to) else { return };
//!     if let Some(target) = objects.get_mut(target) {
//!         target.hit_points -= blow.damage;
//!     }
//! }
//! ```

pub(crate) mod creation;
pub(crate) mod creature;
pub(crate) mod handlers;
pub(crate) mod handling;
mod hook;
mod locals;
pub(crate) mod lock;
pub(crate) mod look;
pub(crate) mod reach;
pub(crate) mod remains;
mod solid;
mod sounds;
mod store;
pub(crate) mod template;
pub(crate) mod touch;

use ke_formats::ResRef;
use ke_formats::gff::{Gender, LocString};
use ke_frame::ObjectId;
use ke_math::{Vec3, real};
use ke_reflect::Reflect;
use ke_script::Text;

pub use crate::door::Door;
pub use crate::placeable::Placeable;
pub use creature::{Balance, Creature, by_rules, by_rules_wearing};
pub use hook::{Hook, Hooks};
pub use locals::Locals;
pub use lock::Lock;
pub(crate) use remains::broke;
pub use remains::{Fade, Ghosts, Remains};
pub(crate) use solid::Meshes;
pub use solid::Solid;
pub(crate) use sounds::Noise;
pub use store::{Objects, Origin};
pub use touch::Touch;

use crate::ambience::Emitter;
use crate::animation;
use crate::clock::Time;
use crate::combat::Harm;
use crate::content::Content;
use crate::effect::Effects;
use crate::encounter::Encounter;
use crate::event::Last;
use crate::item::{Item, Store};
use crate::map::Waypoint;
use crate::module::Passage;
use crate::power;
use crate::task::Tasks;
use crate::trigger::Trigger;

/// The direction of an angle in radians against the clock from +X.
pub(crate) fn direction(angle: f64) -> Vec3 {
    let (sin, cos) = real::sin_cos(angle);
    Vec3::new(cos as f32, sin as f32, 0.0)
}

/// An object: what all have in common, and one part for its type.
///
/// It names other objects by number and never holds them. An object that is gone is then simply not found.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Object {
    id: ObjectId,
    tag: Text,
    position: Vec3,
    kind: Kind,
    /// Which way it faces. Creatures, doors and placeables turn about the vertical axis only.
    pub orientation: Vec3,
    /// The template it was made from.
    pub template: ResRef,
    /// What the player reads as its name, or as the first name of a creature.
    pub name: LocString,
    /// Its scripts.
    pub hooks: Hooks,
    /// The variables scripts keep on it.
    pub locals: Locals,
    /// Its hit points now.
    pub hit_points: i32,
    /// Its hit points when it is whole.
    pub max_hit_points: i32,
    /// Whether nothing can hurt it.
    pub plot: bool,
    /// Whether it always keeps one hit point.
    pub immortal: bool,
    /// Who did what to it last.
    pub harm: Harm,
    /// K2: whether creatures notice it from any distance, when nothing is in between.
    pub always_noticed: bool,
    /// The row of its faction in `repute.2da`.
    pub faction: i32,
    /// What becomes of it when it dies.
    pub remains: Remains,
    /// Whether it listens to what others say, and for what.
    pub ears: Ears,
    /// What it brings into conversations.
    pub talker: crate::dialogue::Talker,
    /// Whether scripts and players may give it actions or take them away.
    pub commandable: bool,
    /// What works on it for a time or for good.
    pub effects: Effects,
    /// What it does next.
    pub tasks: Tasks,
    /// What the last events told it.
    pub last: Last,
    /// When its heartbeat script ran last. Creatures have their own rhythm in [`Creature::routine`].
    pub heartbeat: Option<Time>,
    /// What it does with its body.
    pub animation: animation::State,
    /// K2: whether a script keeps it out of the picture.
    pub hidden: bool,
    /// What it remembers of powers that it has cast, and of the last one that was cast at it.
    pub powers: power::Memory,
}

impl Object {
    /// A new object with this tag. It has no number before [`Objects::add`] and stands nowhere before [`Objects::place`].
    pub fn new(kind: Kind, tag: impl Into<Text>) -> Self {
        Self {
            id: ObjectId::INVALID,
            tag: stored(&kind, tag.into()),
            position: Vec3::ZERO,
            kind,
            orientation: Vec3::X,
            template: ResRef::default(),
            name: LocString::default(),
            hooks: Hooks::default(),
            locals: Locals::default(),
            hit_points: 1,
            max_hit_points: 1,
            plot: false,
            immortal: false,
            harm: Harm::default(),
            always_noticed: false,
            faction: 0,
            remains: Remains::default(),
            ears: Ears::default(),
            talker: crate::dialogue::Talker::default(),
            commandable: true,
            effects: Effects::default(),
            tasks: Tasks::default(),
            last: Last::default(),
            heartbeat: None,
            animation: animation::State::default(),
            hidden: false,
            powers: power::Memory::default(),
        }
    }

    /// The same object at `position`. For one that isn't added yet; afterwards [`Objects::set_position`] moves it.
    #[must_use]
    pub fn at(mut self, position: Vec3) -> Self {
        self.position = position;
        self
    }

    /// The same object under another tag. For one that isn't added yet.
    #[must_use]
    pub fn tagged(mut self, tag: impl Into<Text>) -> Self {
        self.tag = stored(&self.kind, tag.into());
        self
    }

    /// The same object with the number that it had before. For one that isn't added yet.
    #[must_use]
    pub(crate) fn numbered(mut self, id: ObjectId) -> Self {
        self.id = id;
        self
    }

    /// Its number.
    pub fn id(&self) -> ObjectId {
        self.id
    }

    /// Its tag, in lower case unless it is the module or the area.
    pub fn tag(&self) -> &Text {
        &self.tag
    }

    /// Where it is.
    pub fn position(&self) -> Vec3 {
        self.position
    }

    /// Its hit points with those that effects lend it.
    pub fn all_hit_points(&self) -> i32 {
        self.hit_points + self.creature().map_or(0, |creature| creature.condition.lent_hit_points)
    }

    /// Its type.
    pub fn object_type(&self) -> ObjectType {
        self.kind.object_type()
    }

    /// What the player reads as its name: for a creature the first and the last name (K1 0x00578870).
    pub fn full_name(&self, content: &Content, gender: Gender) -> Text {
        let first = content.words(&self.name, gender);
        let last = self.creature().map(|creature| content.words(&creature.last_name, gender)).unwrap_or_default();
        if first.is_empty() || last.is_empty() { first.join(&last) } else { first.join(&" ".into()).join(&last) }
    }

    /// Where it leads, when it is a door or a trigger that is a way out of the area.
    pub fn passage(&self) -> Option<&Passage> {
        self.door().and_then(|door| door.passage.as_ref()).or_else(|| self.trigger()?.passage.as_ref())
    }
}

/// The form in which an object keeps its tag. Scripts see it, too: `GetTag` gives small letters for everything but the
/// module and the area, whatever the template says (K1 0x00553040, 0x0053df00).
fn stored(kind: &Kind, tag: Text) -> Text {
    if matches!(kind, Kind::Module | Kind::Area) { tag } else { Text::new(&tag.as_bytes().to_ascii_lowercase()) }
}

macro_rules! kinds {
    ($($(#[$doc:meta])* $name:ident $(($data:ty, $get:ident, $get_mut:ident))? = $bit:literal;)+) => {
        /// The part of an object that belongs to its type.
        #[derive(Clone, Debug, PartialEq, Reflect)]
        pub enum Kind {
            $($(#[$doc])* $name $((Box<$data>))?,)+
        }

        /// The types of objects.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub enum ObjectType {
            $($(#[$doc])* $name,)+
        }

        impl Kind {
            fn object_type(&self) -> ObjectType {
                match self {
                    $(kinds!(@pattern $name $($data)?) => ObjectType::$name,)+
                }
            }
        }

        impl ObjectType {
            /// The `OBJECT_TYPE_*` bit of scripts. The module and the area have none.
            pub const fn bit(self) -> i32 {
                match self {
                    $(Self::$name => $bit,)+
                }
            }
        }

        impl Object {
            $($(
                #[doc = concat!("The part of a ", stringify!($name), ", when it is one.")]
                pub fn $get(&self) -> Option<&$data> {
                    if let Kind::$name(data) = &self.kind { Some(data) } else { None }
                }

                #[doc = concat!("The part of a ", stringify!($name), ", when it is one, to change it.")]
                pub fn $get_mut(&mut self) -> Option<&mut $data> {
                    if let Kind::$name(data) = &mut self.kind { Some(data) } else { None }
                }
            )?)+
        }
    };
    (@pattern $name:ident $data:ty) => { Self::$name(_) };
    (@pattern $name:ident) => { Self::$name };
}

kinds! {
    /// The module itself.
    Module = 0;
    /// The area itself.
    Area = 0;
    /// A creature, the player's character included.
    Creature(Creature, creature, creature_mut) = 1;
    /// An item, in the area or in somebody's inventory.
    Item(Item, item, item_mut) = 2;
    /// A piece of ground that notices who walks on it.
    Trigger(Trigger, trigger, trigger_mut) = 4;
    /// A door.
    Door(Door, door, door_mut) = 8;
    /// An effect on a piece of ground.
    AreaOfEffect = 16;
    /// A marked place.
    Waypoint(Waypoint, waypoint, waypoint_mut) = 32;
    /// A thing that can be used, opened or broken.
    Placeable(Placeable, placeable, placeable_mut) = 64;
    /// A merchant's stock.
    Store(Store, store, store_mut) = 128;
    /// A piece of ground that brings in creatures.
    Encounter(Encounter, encounter, encounter_mut) = 256;
    /// A sound.
    Sound(Emitter, sound, sound_mut) = 512;
}

/// What an object listens for. Creatures call each other to help with words that only scripts hear.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Ears {
    /// Whether it listens at all.
    pub open: bool,
    /// The patterns, and the numbers that its script gets when one of them is said.
    pub patterns: Vec<(i32, Text)>,
    /// The parts of what was said last that stood in the place of a wild card.
    pub matched: Vec<Text>,
}

impl Ears {
    /// Adds a pattern, or changes the one with this number (K1 0x004cf8f0).
    pub fn listen_for(&mut self, pattern: Text, number: i32) {
        match self.patterns.iter_mut().find(|(known, _)| *known == number) {
            Some((_, old)) => *old = pattern,
            None => self.patterns.push((number, pattern)),
        }
    }
}
