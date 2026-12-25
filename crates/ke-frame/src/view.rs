use std::sync::Arc;

use crate::{MapView, MenuView, ObjectId};

/// The values the screens show, copied by the game after a step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct InterfaceView {
    /// The party, its leader first.
    pub party: Vec<MemberView>,
    /// Texts that scripts printed in this step, for the console.
    pub printed: Vec<String>,
    /// The map of the area.
    pub map: Option<MapView>,
    /// What the pages of the menu show. As long as nothing in it changes, it can be the same from step to step.
    pub menu: Arc<MenuView>,
}

/// One member of the party.
#[derive(Clone, Debug, PartialEq)]
pub struct MemberView {
    /// The creature.
    pub object: ObjectId,
    /// Its hit points now.
    pub hit_points: i32,
    /// Its hit points when it is healthy.
    pub max_hit_points: i32,
}
