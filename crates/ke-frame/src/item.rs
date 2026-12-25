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
    /// K2: makes a thing at the workbench or in the lab, by its [row](crate::RecipeView::row).
    Make(u16),
    /// K2: breaks up one of an item there.
    BreakUp(ObjectId),
    /// K2: somebody takes the weapons of his other set into his hands (K2 0x0077da50).
    SwapWeapons(ObjectId),
    /// Closes the container, the shop, the workbench or the lab.
    Close,
    /// The player has seen that an item is new.
    See(ObjectId),
    /// The leader uses an item that he wears or that the party carries.
    Use(ObjectId),
}
