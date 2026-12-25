use ke_reflect::Reflect;

use crate::ObjectId;

/// Something the player does with items on a screen.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub enum ItemCommand {
    /// A member of the party puts on an item that the party carries.
    PutOn {
        /// Who.
        creature: ObjectId,
        /// The item.
        item: ObjectId,
        /// The number of the place: 0 head, 1 body, 4 right hand and so on. Without one it is the first where it fits.
        slot: Option<u8>,
    },
    /// A member of the party takes off an item.
    TakeOff {
        /// Who.
        creature: ObjectId,
        /// The item.
        item: ObjectId,
    },
    /// K2: a member of the party changes the weapons in its hands for the other pair.
    SwitchWeapons(ObjectId),
    /// Takes one item out of the container that is open.
    Take(ObjectId),
    /// Takes everything out of it and closes it.
    TakeAll,
    /// Puts something into the container that is open.
    PutIn {
        /// The item.
        item: ObjectId,
        /// How many of a stack.
        count: i32,
    },
    /// Buys one of an item in the shop that is open.
    Buy(ObjectId),
    /// Sells one of an item to it.
    Sell(ObjectId),
    /// Builds parts into an item that lies on the workbench, and takes others out.
    Upgrade {
        /// The item.
        item: ObjectId,
        /// What it has after that in each of its [slots](crate::BenchItem::slots): the [row](crate::BenchPart::row) of a
        /// part, or nothing. A lightsaber always keeps a crystal for its color.
        parts: Vec<Option<u16>>,
    },
    /// K2: builds parts into the swoop and takes others out: an engine, an accelerator and a frame. The workshop closes.
    UpgradeSwoop([SwoopFitting; 3]),
    /// K2: makes a thing at the workbench or in the lab, by its [row](crate::RecipeView::row).
    Make(u16),
    /// K2: breaks up one of an item there.
    BreakUp(ObjectId),
    /// Closes the container, the shop, the workbench or the lab.
    Close,
    /// The player has seen that an item is new.
    See(ObjectId),
    /// The leader uses an item that he wears or that the party carries.
    Use(ObjectId),
}

/// K2: what the player has done with a place of the swoop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct SwoopFitting {
    /// The [row](crate::SwoopPart::row) of the part that he has put there last, or of the one that was there. 0 is none.
    pub row: u8,
    /// Whether it is still there. The swoop is as good as with it even when he has taken it out again, as in the original.
    pub is_in: bool,
}
