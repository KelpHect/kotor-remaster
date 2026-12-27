use std::sync::Arc;

use ke_formats::ResRef;
use ke_reflect::Reflect;

use crate::{CreationView, MapView, MenuView, MinigameView, ObjectId, PazaakView, PlayingView, VisitView, Words};

/// The values the screens show, copied by the game after a step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InterfaceView {
    /// Whether the game's time stands still.
    pub paused: bool,
    /// How strong the left and the right motor of a controller shake it now, from 0 to 1.
    pub rumble: [f32; 2],
    /// The party, its leader first.
    pub party: Vec<MemberView>,
    /// What the player sees while walking around and fighting.
    pub playing: PlayingView,
    /// What the player was told last about gains and losses.
    pub summary: SummaryView,
    /// The conversation that runs.
    pub conversation: Option<crate::ConversationView>,
    /// A line in a bubble.
    pub bark: Option<crate::BarkView>,
    /// A colour over everything, the texts of a conversation too.
    pub fade: Option<crate::FadeView>,
    /// The movie that plays. The game waits for its end.
    pub movie: Option<crate::MovieRequest>,
    /// The credits. The game goes on behind them.
    pub credits: Option<crate::CreditsView>,
    /// The end of the game.
    pub ending: Option<crate::EndingView>,
    /// Texts that scripts printed in this step, for the console.
    pub printed: Vec<String>,
    /// The map of the area.
    pub map: Option<MapView>,
    /// What the pages of the menu show. As long as nothing in it changes, it can be the same from step to step.
    pub menu: Arc<MenuView>,
    /// The container, the shop, the workbench or the galaxy map that the player has opened.
    pub visit: Option<Arc<VisitView>>,
    /// The new character or the new level that the player is working on.
    pub creation: Option<Arc<CreationView>>,
    /// The race or the turret that goes on.
    pub minigame: Option<MinigameView>,
    /// The game of Pazaak that goes on.
    pub pazaak: Option<PazaakView>,
}

/// One member of the party.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MemberView {
    /// The creature.
    pub object: ObjectId,
    /// What it is called.
    pub name: Words,
    /// The picture of its face, which gets darker with what it does.
    pub portrait: ResRef,
    /// Its hit points now.
    pub hit_points: i32,
    /// Its hit points when it is healthy.
    pub max_hit_points: i32,
    /// Its Force points now.
    pub force_points: i32,
    /// Its Force points when it is rested.
    pub max_force_points: i32,
    /// Whether it is poisoned.
    pub is_poisoned: bool,
    /// What is special about it.
    pub mark: MemberMark,
}

/// What a portrait says about a member of the party besides its bars. The first of these that is true counts (K1
/// 0x00687860).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberMark {
    /// It has fallen.
    Fallen,
    /// It can choose what it learns on its next level.
    LevelUp,
    /// It can't do anything.
    Debilitated,
    /// So many effects with an icon help it, and so many hinder it.
    Effects {
        /// How many help.
        helping: u8,
        /// How many hinder.
        hindering: u8,
    },
}

impl Default for MemberMark {
    fn default() -> Self {
        Self::Effects { helping: 0, hindering: 0 }
    }
}

/// The summary of gains and losses. The game shows a new one when `number` changes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SummaryView {
    /// How many there have been.
    pub number: u32,
    /// What the last one says.
    pub gains: Gains,
}

/// What the party gained and lost while the player couldn't look.
#[derive(Clone, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Gains {
    /// The journal has something new.
    pub journal: bool,
    /// Credits that came in, less those that went.
    pub credits: i32,
    /// Whether some came in and others went.
    pub credits_both_ways: bool,
    /// Experience.
    pub experience: i32,
    /// Experience for staying unseen.
    pub stealth_experience: i32,
    /// Steps towards the light side.
    pub light: u8,
    /// Steps towards the dark side.
    pub dark: u8,
    /// K2: the companions, by their numbers, who like the player better.
    pub influence_gained: Vec<u8>,
    /// K2: those who like the player less.
    pub influence_lost: Vec<u8>,
    /// The names of the items that came in. Only K2 tells them.
    pub received: Vec<Words>,
    /// An item went.
    pub item_lost: bool,
    /// K2: the character that the player made can have more Force points than before.
    pub more_force: bool,
    /// K2: it can have less.
    pub less_force: bool,
    /// Somebody can take a level.
    pub level_up: bool,
    /// A quest goes on.
    pub quest_changed: bool,
    /// A quest is over.
    pub quest_done: bool,
}
