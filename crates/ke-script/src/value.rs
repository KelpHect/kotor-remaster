use std::sync::{Arc, LazyLock};

use ke_frame::ObjectId;
use ke_math::Vec3;
use ke_reflect::Reflect;

use crate::Text;

/// The types that arguments and results of actions have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A whole number. Also true (1) and false (0).
    Int,
    /// A decimal number.
    Float,
    /// A string.
    String,
    /// The number of an object.
    Object,
    /// Three decimal numbers, which scripts keep apart on their stack.
    Vector,
    /// An effect.
    Effect,
    /// An event.
    Event,
    /// A place and a direction.
    Location,
    /// Something a creature can do.
    Talent,
    /// A piece of the script to run later.
    Command,
}

/// What one cell of a script's stack holds.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub enum Value {
    /// A whole number.
    Int(i32),
    /// A decimal number.
    Float(f32),
    /// A string.
    String(Text),
    /// The number of an object.
    Object(ObjectId),
    /// An effect.
    Effect(Arc<Effect>),
    /// An event.
    Event(Arc<Event>),
    /// A place and a direction.
    Location(Arc<Location>),
    /// Something a creature can do.
    Talent(Arc<Talent>),
}

impl Value {
    /// What a variable of this type holds before a script sets it. `None` for types that take no single cell.
    pub fn unset(kind: Kind) -> Option<Self> {
        static EFFECT: LazyLock<Arc<Effect>> = LazyLock::new(Arc::default);
        static EVENT: LazyLock<Arc<Event>> = LazyLock::new(Arc::default);
        static LOCATION: LazyLock<Arc<Location>> = LazyLock::new(Arc::default);
        static TALENT: LazyLock<Arc<Talent>> = LazyLock::new(Arc::default);
        Some(match kind {
            Kind::Int => Self::Int(0),
            Kind::Float => Self::Float(0.0),
            Kind::String => Self::String(Text::default()),
            Kind::Object => Self::Object(ObjectId::INVALID),
            Kind::Effect => Self::Effect(Arc::clone(&EFFECT)),
            Kind::Event => Self::Event(Arc::clone(&EVENT)),
            Kind::Location => Self::Location(Arc::clone(&LOCATION)),
            Kind::Talent => Self::Talent(Arc::clone(&TALENT)),
            Kind::Vector | Kind::Command => return None,
        })
    }

    /// The type.
    pub fn kind(&self) -> Kind {
        match self {
            Self::Int(_) => Kind::Int,
            Self::Float(_) => Kind::Float,
            Self::String(_) => Kind::String,
            Self::Object(_) => Kind::Object,
            Self::Effect(_) => Kind::Effect,
            Self::Event(_) => Kind::Event,
            Self::Location(_) => Kind::Location,
            Self::Talent(_) => Kind::Talent,
        }
    }
}

macro_rules! values {
    ($($kind:ident: $type:ty $(, $boxed:ty)?;)+) => {
        $(
            impl From<$type> for Value {
                fn from(value: $type) -> Self {
                    Self::$kind(value)
                }
            }

            $(impl From<$boxed> for Value {
                fn from(value: $boxed) -> Self {
                    Self::$kind(Arc::new(value))
                }
            })?
        )+
    };
}

values! {
    Int: i32;
    Float: f32;
    String: Text;
    Object: ObjectId;
    Effect: Arc<Effect>, Effect;
    Event: Arc<Event>, Event;
    Location: Arc<Location>, Location;
    Talent: Arc<Talent>, Talent;
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Int(value.into())
    }
}

/// An effect on an object, as the original stores it in memory and in saves (K1 0x00503e40, 0x00503790).
///
/// What the numbers mean depends on `kind`, and only the game knows it.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Effect {
    /// Names the effect. A copy keeps it, and two effects are the same to a script when it is the same. 0 for a
    /// variable that was never set.
    pub id: u64,
    /// What it does.
    pub kind: u16,
    /// Bits 0 to 2: whether and how it ends. Bits 3 and 4: magical, supernatural or extraordinary.
    pub subtype: u16,
    /// Seconds.
    pub duration: f32,
    /// The day of the game's calendar on which it ends.
    pub expire_day: u32,
    /// The millisecond of that day.
    pub expire_time: u32,
    /// Who made it.
    pub creator: ObjectId,
    /// The Force power it comes from, or -1.
    pub spell: i32,
    /// Whether scripts may see it.
    pub exposed: bool,
    /// Whether it stays away when a save is loaded, because something else brings it back.
    pub skip_on_load: bool,
    /// Numbered whole numbers, usually eight.
    pub ints: Vec<i32>,
    /// Numbered decimal numbers.
    pub floats: [f32; 4],
    /// Numbered strings.
    pub strings: [Text; 6],
    /// Numbered objects.
    pub objects: [ObjectId; 4],
    /// The two effects that this one joins. Saves of the original leave them out.
    pub links: [Option<Arc<Self>>; 2],
}

impl Effect {
    /// A new effect with nothing set but its name and type.
    pub fn new(id: u64, kind: u16) -> Self {
        Self { id, kind, exposed: true, ..Self::default() }
    }
}

impl Default for Effect {
    fn default() -> Self {
        Self {
            id: 0,
            kind: 0,
            subtype: 0,
            duration: 0.0,
            expire_day: 0,
            expire_time: 0,
            creator: ObjectId::INVALID,
            spell: -1,
            exposed: false,
            skip_on_load: false,
            ints: vec![0; 8],
            floats: [0.0; 4],
            strings: Default::default(),
            objects: [ObjectId::INVALID; 4],
            links: [None, None],
        }
    }
}

/// Something that happened, for the scripts of an object (K1 0x004d7540, 0x004d73a0).
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Event {
    /// What happened.
    pub kind: u16,
    /// Numbered whole numbers.
    pub ints: Vec<i32>,
    /// Numbered decimal numbers.
    pub floats: Vec<f32>,
    /// Numbered strings.
    pub strings: Vec<Text>,
    /// Numbered objects.
    pub objects: Vec<ObjectId>,
}

/// A place in the current area and a direction (K1 0x004ca7a0). It doesn't name the area.
#[derive(Clone, Copy, Debug, Default, PartialEq, Reflect)]
pub struct Location {
    /// The place.
    pub position: Vec3,
    /// The direction, as a vector.
    pub orientation: Vec3,
}

/// A Force power, feat or skill that a creature or an item offers (K1 0x004ca9e0).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Talent {
    /// 0 Force power, 1 feat, 2 skill, or -1.
    pub kind: i32,
    /// The row of the power, feat or skill, or -1.
    pub id: i32,
    /// Which of the creature's classes knows the power.
    pub multi_class: u8,
    /// The item it comes from, if any.
    pub item: ObjectId,
    /// Which property of that item, or -1.
    pub item_property: i32,
    /// The level it is used with, or 255.
    pub caster_level: u8,
    /// How the power is altered, or 255.
    pub meta_type: u8,
}

impl Default for Talent {
    fn default() -> Self {
        Self {
            kind: -1,
            id: -1,
            multi_class: 0,
            item: ObjectId::INVALID,
            item_property: -1,
            caster_level: 255,
            meta_type: 255,
        }
    }
}
