use crate::{ItemView, ObjectId};

/// K2: what can be made of components at a workbench, or of chemicals in a lab, and broken up into them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CraftView {
    /// How many components, or in a lab chemicals, the party has.
    pub stock: u32,
    /// What can be made, in the order of the table.
    pub recipes: Vec<RecipeView>,
    /// What can be broken up, in the order in which the screen lists it.
    pub scraps: Vec<ScrapView>,
    /// The screen asks first when something costs more than this.
    pub free_cost: u32,
    /// The screen asks first when something gives more than this.
    pub free_gain: u32,
}

/// Something that can be made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecipeView {
    /// Its row in the table of the station.
    pub row: u16,
    /// What comes out of it.
    pub item: ItemView,
    /// The page of the screen that shows it.
    pub page: i32,
    /// How many components or chemicals it takes.
    pub cost: u32,
    /// The skill that it takes, by its row in `skills.2da`.
    pub skill: u8,
    /// How much of it.
    pub rank: i32,
    /// Whether the player's character has that much.
    pub is_possible: bool,
}

/// Something that can be broken up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrapView {
    /// The item, one of [`MenuView::items`](crate::MenuView::items).
    pub item: ObjectId,
    /// How many components or chemicals one of it gives.
    pub gain: u32,
    /// The pages of the workbench that show it, besides the one for everything. A lab has only that one.
    pub pages: ScrapPages,
    /// Whether a part is built into it. Then it can't be broken up.
    pub has_parts: bool,
}

/// The pages on which the workbench sorts what can be broken up (K2 0x008d34e0).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrapPages {
    /// Weapons.
    pub weapons: bool,
    /// What is worn elsewhere than in the hands.
    pub clothes: bool,
    /// What the leader can use.
    pub tools: bool,
    /// Everything else, but no data pads.
    pub rest: bool,
}
