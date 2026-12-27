use ke_formats::ResRef;
use ke_reflect::Reflect;

use crate::{CraftView, ItemView, ObjectId, PropertyView, Words};

/// What the player deals with on a screen of its own while the world stands still.
///
/// The game decides when it begins and when it is over: a screen that wants to close asks for it with a command. What the
/// player has of his own is in [`MenuView`](crate::MenuView).
#[derive(Clone, Debug, PartialEq)]
pub enum VisitView {
    /// A container, or what somebody has left behind.
    Container(ContainerView),
    /// A shop.
    Store(StoreView),
    /// A workbench.
    Workbench(WorkbenchView),
    /// K2: a lab, where things are made of chemicals.
    Lab(CraftView),
    /// K2: the text of a data pad.
    DataPad(Words),
    /// The galaxy map.
    GalaxyMap(GalaxyMapView),
    /// K2: the workshop for the party's swoop. Nothing in the game leads there, but a mod can.
    SwoopWorkshop(SwoopWorkshopView),
}

/// The inside of a container.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContainerView {
    /// The placeable.
    pub object: ObjectId,
    /// K2: whether it is searched instead of opened, as a body is (K2 0x008b29e0: `usesearch` of `placeables.2da`).
    pub is_searched: bool,
    /// What is in it, in its own order.
    pub items: Vec<ItemView>,
}

/// A shop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoreView {
    /// The shop.
    pub object: ObjectId,
    /// Whether the player can buy here.
    pub sells: bool,
    /// Whether the player can sell here.
    pub buys: bool,
    /// What it has, in its own order.
    pub goods: Vec<GoodsView>,
    /// What it pays for one of each of [`MenuView::items`](crate::MenuView::items), in their order.
    pub offers: Vec<u32>,
    /// K2: what the leader wears and could sell, too, by its places, with what the shop pays for it (K2 0x008b5510).
    pub worn: Vec<GoodsView>,
}

/// Something that a shop sells.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GoodsView {
    /// The item.
    pub item: ItemView,
    /// What one of it costs.
    pub price: u32,
    /// Whether the shop never runs out of it.
    pub is_endless: bool,
}

/// A workbench, with everything of the party that can be changed on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorkbenchView {
    /// The item that a script has put on it. The player doesn't choose one then.
    pub only: Option<ObjectId>,
    /// K2: whether nothing can be changed here, so that the screen begins with what can be made.
    pub only_crafts: bool,
    /// K2: what can be made here, unless a script forbids that.
    pub craft: Option<CraftView>,
    /// What can be changed: what the leader wears and what the other companions wear, by its places, and then the rest of
    /// the inventory (K1 0x006c5b90).
    pub items: Vec<BenchItem>,
}

/// An item that takes upgrades.
#[derive(Clone, Debug, PartialEq)]
pub struct BenchItem {
    /// The item. Its properties are those that it has without upgrades.
    pub item: ItemView,
    /// What it is, which decides about its slots.
    pub kind: BenchKind,
    /// Who wears it.
    pub wearer: Option<ObjectId>,
    /// Its model.
    pub model: ResRef,
    /// The texture that takes the place of the model's own.
    pub texture: Option<ResRef>,
    /// Its slots, from left to right.
    pub slots: Vec<BenchSlot>,
}

/// The kinds of items that take upgrades (K1 0x005541c0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BenchKind {
    /// Two crystals for power, and between them one for the color.
    Lightsaber,
    /// Four slots.
    Ranged,
    /// Three slots.
    Melee,
    /// Two slots.
    Armor,
}

/// A place for an upgrade.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BenchSlot {
    /// What fits into it: what is in it now and what the party has. Outside of lightsabers a slot of K1 is made for a single
    /// upgrade, which is here even when the party has none.
    pub parts: Vec<BenchPart>,
    /// Which of them is in it now.
    pub built_in: Option<usize>,
}

/// An upgrade that fits into a slot.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BenchPart {
    /// The upgrade. Its number says how many the party has besides those that are built in.
    pub item: ItemView,
    /// Its row in `upgrade.2da`, or in `upcrystals.2da` for a crystal that gives a lightsaber its color.
    pub row: u16,
    /// What it adds to the item.
    pub properties: Vec<PropertyView>,
    /// Whether the one who wears the item can't wear it with this any more.
    pub unfits_wearer: bool,
    /// K2: whether it is too good for the item, which doesn't take it (K2 0x008ceb00).
    pub is_too_good: bool,
    /// What the item becomes, when it is another one with this. A crystal of another color makes another lightsaber.
    pub result: Option<Box<BenchResult>>,
}

/// What an item becomes on the workbench.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BenchResult {
    /// The item, again without what upgrades add.
    pub item: ItemView,
    /// Its model.
    pub model: ResRef,
}

/// K2: the workshop where the party's swoop gets better parts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SwoopWorkshopView {
    /// The places for an engine, an accelerator and a frame.
    pub slots: [SwoopSlot; 3],
}

/// A place for a part of the swoop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SwoopSlot {
    /// What fits into it: what is in it now and what the party has, the simplest first.
    pub parts: Vec<SwoopPart>,
    /// Which of them is in it now.
    pub built_in: Option<usize>,
    /// Whether its picture is dim: nothing is in it, and the party doesn't have the best part for it.
    pub is_dim: bool,
}

/// A part of a swoop.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SwoopPart {
    /// The part. Its number says how many the party has besides the one that is built in.
    pub item: ItemView,
    /// Its row in `swoopupgrade.2da`.
    pub row: u8,
    /// How good it is, from 1 to 4.
    pub level: i32,
    /// The words before that number, in the table of all texts.
    pub words: u32,
}

/// The galaxy map.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GalaxyMapView {
    /// The chosen planet, by its row in `planetary.2da`.
    pub chosen: Option<u8>,
    /// K2: the planet that was chosen already when the map came up, which is where the ship is.
    pub start: Option<u8>,
    /// The planets, by their rows.
    pub planets: Vec<PlanetView>,
}

/// A planet on the galaxy map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PlanetView {
    /// Whether it is on the map: `SetPlanetAvailable`.
    pub is_known: bool,
    /// Whether the party can travel there: `SetPlanetSelectable`.
    pub is_open: bool,
}

/// Something the player does on the galaxy map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum PlanetCommand {
    /// Chooses a planet, by its row in `planetary.2da`.
    Choose(u8),
    /// Travels to the chosen planet, if the script `k_sup_galaxymap` lets the party go. The map closes in any case (K1
    /// 0x00695980).
    Travel,
    /// Closes the map.
    Close,
}
