use ke_formats::ResRef;
use ke_reflect::Reflect;

use crate::{ObjectId, Words};

/// What the player sees while walking around and fighting, besides the world and the party.
///
/// The game has decided everything here. What only the screen knows, such as which of several actions a slot shows, isn't
/// part of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayingView {
    /// What the leader can do without a target, in four slots: Force powers for itself, medicine, other things to use, mines
    /// (K1 0x00619db0).
    pub actions: [Vec<ActionView>; 4],
    /// Everything near the leader that can become its target and that it sees, in the order in which the keys go through it
    /// (K1 0x005fa5a0).
    pub nearby: Vec<NearbyView>,
    /// The one of them that is the target.
    pub target: Option<TargetView>,
    /// The leader's fight, from the moment it draws its weapon until it puts it away.
    pub fight: Option<FightView>,
    /// Whether the others stay behind. Nothing when nobody has joined.
    pub is_solo: Option<bool>,
    /// Whether the leader hides. Nothing when it doesn't know how to.
    pub is_hiding: Option<bool>,
    /// The door or trigger to another module that the leader stands at (K1 0x0062b020).
    pub way_out: Option<WayOutView>,
    /// The whole party has fallen.
    pub is_lost: bool,
    /// The lessons that the player has had, one bit for each [`Lesson`].
    pub lessons: u64,
}

/// Something the leader can do now, or could if nothing hindered it.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionView {
    /// What it is. A slot keeps showing the same action by this.
    pub action: PlayerAction,
    /// What it is called.
    pub name: Words,
    /// Its picture.
    pub icon: ResRef,
    /// How many of it there are. The number is shown from two on.
    pub count: u32,
    /// Why it can't be done now.
    pub hindrance: Option<Hindrance>,
}

/// What the player can tell the leader to do. Most of it needs a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum PlayerAction {
    /// Talk.
    Talk,
    /// Attack somebody.
    Attack,
    /// Attack with a feat, by its row in `feat.2da`.
    Feat(u16),
    /// Use a Force power, by its row in `spells.2da`.
    Power(u16),
    /// Use a thing that the party has.
    Item(ObjectId),
    /// Open or close a door.
    Open,
    /// Use a placeable, or look into it.
    Use,
    /// Break something open.
    Bash,
    /// Pick a lock.
    Unlock,
    /// Make a mine harmless.
    DisableMine,
    /// Pick a mine up.
    RecoverMine,
}

/// Why an action can't be done now (K1 0x0068ad60, 0x00689610).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hindrance {
    /// The original gives no reason, only a sound.
    Unnamed,
    /// It needs more Force points.
    NoForcePoints,
    /// It can't be done in this armour.
    Armor,
    /// It needs a thing that the party doesn't have.
    MissingItem,
    /// The target is too close.
    TooClose,
    /// The character isn't hurt.
    FullHealth,
    /// The player's own character has fallen.
    PlayerFallen,
}

/// Something that can become the target.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NearbyView {
    /// Which object.
    pub object: ObjectId,
    /// What it is.
    pub kind: NearbyKind,
    /// Whether it is marked in red. Locked doors that can be broken, mines and enemies are (K1 0x0068a310).
    pub is_hostile: bool,
    /// How far it is from the leader, in metres.
    pub distance: f32,
    /// How far above its place a creature has its name and what can be done to it, in metres: 1.75, but 2 for those with the
    /// tags `zaalbar` and `hk47` (K1 0x0060ff30). Of other things the screen knows it by itself.
    pub height: f32,
}

/// What kind of thing can become the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NearbyKind {
    /// Somebody.
    Creature,
    /// A door.
    Door,
    /// A placeable that holds things.
    Container,
    /// Another placeable.
    Placeable,
    /// What a dead creature leaves behind: a placeable that looks like it.
    Body,
    /// A mine that the leader has noticed.
    Mine,
}

/// The target.
#[derive(Clone, Debug, PartialEq)]
pub struct TargetView {
    /// One of [`PlayingView::nearby`].
    pub object: ObjectId,
    /// What it is called.
    pub name: Words,
    /// Its hit points now.
    pub hit_points: i32,
    /// Its hit points when it is healthy.
    pub max_hit_points: i32,
    /// Whether it is poisoned.
    pub is_poisoned: bool,
    /// What the leader can do to it, in three slots (K1 0x00619c20).
    pub actions: [Vec<ActionView>; 3],
    /// What a click on it does (K1 0x00620620).
    pub usual: Option<PlayerAction>,
}

/// A fight.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FightView {
    /// The pictures of what the leader does and will do, the next one first. Four of them are shown (K1 0x0068a010).
    pub queue: Vec<ResRef>,
    /// Whether the first one is under way already.
    pub is_acting: bool,
    /// What the player is told about it.
    pub news: FightNews,
}

/// What the line at the top of the display says about a fight (K1 0x006345e0). All but the first four are over after a few
/// seconds, when the first one comes back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FightNews {
    /// How to end it.
    #[default]
    Engaged,
    /// The leader walks to its target.
    Closing,
    /// The player steers the leader, which forgets what it was to do.
    Moving,
    /// The leader can't do anything, and forgets what it was to do.
    Debilitated,
    /// There is no way to the target.
    Blocked,
    /// It fights already.
    AlreadyEngaged,
}

/// A way to another module.
#[derive(Clone, Debug, PartialEq)]
pub struct WayOutView {
    /// Where it leads. A name such as "Taris - Hideout" is shown without its first part.
    pub name: Words,
    /// Whether the party can go: everybody has to be near (K1 0x00635350).
    pub is_open: bool,
}

/// Something that happened in a step and that the player is told for a while. Unlike a view, which only says how things are
/// now, no notice may be left out: whoever makes several steps for one picture hands over the notices of all of them.
#[derive(Clone, Debug, PartialEq)]
pub enum Notice {
    /// A text rises from somebody (K1 0x006027c0).
    Rising {
        /// Whom it is about.
        object: ObjectId,
        /// What it says.
        text: RisingText,
    },
    /// The party got or lost something (K1 0x0062eeb0).
    Gain(Gain),
    /// Something that the player may want to pause for. The settings say whether to.
    Alert(Alert),
    /// Something comes up that the games explain once.
    Lesson(Lesson),
}

/// A text that rises from somebody's head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RisingText {
    /// It lost so many hit points.
    Harm(i32),
    /// It got so many hit points.
    Healing(i32),
    /// Nothing hit it.
    Miss,
    /// It got so many experience points.
    Experience(i32),
    /// It has this level now.
    Level(i32),
    /// It was hit from behind.
    SneakAttack,
    /// It was noticed while it hid.
    Spotted,
}

/// What the party got or lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gain {
    /// An entry in the journal, which may be the last one of its quest.
    Journal {
        /// Whether the quest is over.
        is_done: bool,
    },
    /// Credits. Below 0 they were lost.
    Credits(i32),
    /// Experience points.
    Experience(i32),
    /// Experience points for staying unseen.
    StealthExperience(i32),
    /// Steps to the light side. Below 0 they lead to the dark side.
    Alignment(i32),
    /// Something new in the inventory.
    ItemReceived,
    /// Something gone from the inventory.
    ItemLost,
    /// Somebody can choose what it learns on its next level.
    LevelUp,
}

/// Something that the player may want to pause for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    /// An enemy came into sight.
    EnemySighted,
    /// A mine came into sight.
    MineSighted,
    /// A round of a fight is over.
    RoundOver,
    /// Somebody of the party has fallen.
    MemberFallen,
}

/// Something that the games explain when it comes up for the first time, by its row in `tutorial.2da`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub struct Lesson(pub u8);
