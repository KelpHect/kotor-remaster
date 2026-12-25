use std::sync::Arc;

use ke_formats::ResRef;

use crate::{CreationView, MapView, MenuView, ObjectId, PazaakView, PlayingView, VisitView, Words};

/// The values the screens show, copied by the game after a step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InterfaceView {
    /// Whether the game's time stands still.
    pub paused: bool,
    /// The party, its leader first.
    pub party: Vec<MemberView>,
    /// What the player sees while walking around and fighting.
    pub playing: PlayingView,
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
