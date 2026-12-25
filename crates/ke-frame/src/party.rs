use ke_reflect::Reflect;

use crate::{ObjectId, QuestOrder};

/// Something the player does with the party, its members and its quests.
#[derive(Clone, Debug, PartialEq, Eq, Reflect)]
pub enum PartyCommand {
    /// Travels with these companions from now on, and with nobody else (K1 0x006be560). Two are the most.
    Choose(Vec<u8>),
    /// Leaves the choice of companions, and the party stays as it is (K1 0x006bede0). When a script has asked for the choice,
    /// only K2 allows that, and not always.
    Keep,
    /// Lets somebody fight in another way when nobody tells him what to do.
    SetStyle {
        /// Who.
        creature: ObjectId,
        /// The way, by `AISTATE` in `aiscripts.2da`.
        style: u16,
    },
    /// Takes every level that somebody has the experience for, with the choices that the tables recommend (K1 0x005b27e0).
    LevelUp(ObjectId),
    /// Lets companions take their levels by themselves, or not. The player sets this in the options (K1 0x0061b740).
    SetAutoLevelUp(bool),
    /// Puts the quests that go on, or those that have ended, into another order (K1 0x00676bc0, 0x00676bf0).
    SortQuests {
        /// Whether those that have ended are meant.
        ended: bool,
        /// The order.
        order: QuestOrder,
    },
    /// The player has read the newest entry of a quest, which is named by its tag (K1 0x00645610).
    ReadQuest(String),
}
