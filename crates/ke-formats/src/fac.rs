use crate::view::{field, flag, list, view};

view! {
    /// The factions of a module or saved game (FAC, REPUTE) and what they think of each other. K1 reads them at 0x0052b5c0
    /// and 0x0052bbe0.
    pub struct Fac {
        /// The factions. Other files name one by its place here.
        factions: Vec<Faction> = list("FactionList"),
        reputations: Vec<Reputation> = list("RepList"),
    }

    /// A faction.
    pub struct Faction {
        name: String = field("FactionName"),
        parent: u32 = field("FactionParentID"),
        /// When one member changes its mind, all do.
        is_global: bool = flag::<u16>("FactionGlobal"),
    }

    /// What one faction thinks of another.
    pub struct Reputation {
        /// The faction that is judged.
        of: u32 = field("FactionID1"),
        /// The faction that judges.
        with: u32 = field("FactionID2"),
        /// From 0, hostile, to 100, friendly.
        value: u32 = field("FactionRep"),
    }
}
