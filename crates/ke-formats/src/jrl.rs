use crate::gff::LocString;
use crate::view::{field, flag, list, view};

view! {
    /// The quests of a game (JRL). K2 reads them at 0x006d0db0 and 0x006815e0.
    pub struct Jrl {
        quests: Vec<Quest> = list("Categories"),
    }

    /// A quest.
    pub struct Quest {
        /// Its name for scripts and conversations.
        tag: String = field("Tag"),
        name: LocString = field("Name"),
        /// 0 is the most important.
        priority: u32 = field("Priority"),
        picture: u16 = field("Picture"),
        /// A row of `plot.2da`, which has the experience.
        plot: i32 = field("PlotIndex"),
        /// A row of `planetary.2da`.
        planet: i32 = field("PlanetID"),
        experience: u32 = field("XP"),
        states: Vec<QuestState> = list("EntryList"),
    }

    /// What the journal says once a quest has come this far.
    pub struct QuestState {
        id: u32 = field("ID"),
        text: LocString = field("Text"),
        /// The share of the quest's experience that this state brings.
        experience_share: f32 = field("XP_Percentage"),
        /// The quest is over.
        is_end: bool = flag::<u16>("End"),
    }
}
