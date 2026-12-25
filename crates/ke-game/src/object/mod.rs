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

pub(crate) mod handlers;
mod hook;
mod locals;
mod store;

use ke_formats::ResRef;
use ke_frame::ObjectId;
use ke_math::Vec3;

pub use hook::{Hook, Hooks};
pub use locals::Locals;
pub use store::{Objects, Origin};

use crate::ai::Routine;
use crate::clock::Time;
use crate::event::Last;
use crate::task::Tasks;

/// An object: what all have in common, and one part for its type.
///
/// It names other objects by number and never holds them. An object that is gone is then simply not found.
#[derive(Clone, Debug, PartialEq)]
pub struct Object {
    id: ObjectId,
    tag: String,
    position: Vec3,
    kind: Kind,
    /// Which way it faces. Creatures, doors and placeables turn about the vertical axis only.
    pub orientation: Vec3,
    /// The template it was made from.
    pub template: ResRef,
    /// Its scripts.
    pub hooks: Hooks,
    /// The variables scripts keep on it.
    pub locals: Locals,
    /// Its hit points now.
    pub hit_points: i32,
    /// Its hit points when it is whole.
    pub max_hit_points: i32,
    /// Whether scripts and players may give it actions or take them away.
    pub commandable: bool,
    /// What it does next.
    pub tasks: Tasks,
    /// What the last events told it.
    pub last: Last,
    /// When its heartbeat script ran last. Creatures have their own rhythm in [`Creature::routine`].
    pub heartbeat: Option<Time>,
}

impl Object {
    /// A new object with this tag. It has no number before [`Objects::add`] and stands nowhere before [`Objects::place`].
    pub fn new(kind: Kind, tag: &str) -> Self {
        Self {
            id: ObjectId::INVALID,
            tag: tag.to_owned(),
            position: Vec3::ZERO,
            kind,
            orientation: Vec3::X,
            template: ResRef::default(),
            hooks: Hooks::default(),
            locals: Locals::default(),
            hit_points: 1,
            max_hit_points: 1,
            commandable: true,
            tasks: Tasks::default(),
            last: Last::default(),
            heartbeat: None,
        }
    }

    /// The same object at `position`. For one that isn't added yet; afterwards [`Objects::set_position`] moves it.
    #[must_use]
    pub fn at(mut self, position: Vec3) -> Self {
        self.position = position;
        self
    }

    /// Its number.
    pub fn id(&self) -> ObjectId {
        self.id
    }

    /// Its tag, written as in its template.
    pub fn tag(&self) -> &str {
        &self.tag
    }

    /// Where it is.
    pub fn position(&self) -> Vec3 {
        self.position
    }

    /// Its type.
    pub fn object_type(&self) -> ObjectType {
        self.kind.object_type()
    }
}

macro_rules! kinds {
    ($($(#[$doc:meta])* $name:ident $(($data:ty, $get:ident, $get_mut:ident))? = $bit:literal;)+) => {
        /// The part of an object that belongs to its type.
        #[derive(Clone, Debug, PartialEq)]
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
    Waypoint = 32;
    /// A thing that can be used, opened or broken.
    Placeable(Placeable, placeable, placeable_mut) = 64;
    /// A merchant's stock.
    Store = 128;
    /// A piece of ground that brings in creatures.
    Encounter = 256;
    /// A sound.
    Sound = 512;
}

/// What only creatures have.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Creature {
    /// The row in `appearance.2da`.
    pub appearance: i32,
    /// The encounter that brought it in.
    pub encounter: ObjectId,
    /// When it thinks and looks around, and whom it notices.
    pub routine: Routine,
}

/// What only items have.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    /// The row in `baseitems.2da`.
    pub base: i32,
    /// Who has it. Nobody has an item that lies in the area.
    pub holder: ObjectId,
}

/// What only triggers have.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trigger {
    /// The corners of its outline in the area.
    pub outline: Vec<Vec3>,
}

/// What only doors have.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Door {
    /// The row in `genericdoors.2da`.
    pub appearance: i32,
    /// Whether it never changes. The original doesn't update such doors.
    pub fixed: bool,
}

/// What only placeables have.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placeable {
    /// The row in `placeables.2da`.
    pub appearance: i32,
    /// Whether it is only scenery. The original doesn't update such placeables.
    pub fixed: bool,
}
