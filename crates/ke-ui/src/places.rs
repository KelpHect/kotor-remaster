//! Places that the player visits while the world stands still: containers, shops, the workbench, the galaxy map and the
//! table where Pazaak is played.
//!
//! The game says in [`InterfaceView::visit`](ke_frame::InterfaceView::visit) and
//! [`InterfaceView::pazaak`](ke_frame::InterfaceView::pazaak) where he is, and [`follow`] opens the screen for it. A screen
//! never closes by itself: it asks the game with a command, and is gone as soon as the game says so.

mod container;
mod galaxy_map;
mod pazaak;
mod store;
mod swoop;
mod upgrade;
mod workbench;

pub use container::Container;
pub use galaxy_map::GalaxyMap;
pub use pazaak::Pazaak;
pub use store::Store;
pub use swoop::SwoopWorkshop;
pub use workbench::Workbench;

use ke_frame::VisitView;

use crate::{Sound, Ui};

/// Opens the screen for the place that the player visits, if it isn't open yet, and says whether he visits one. The screen
/// from which he comes there calls this whenever it is updated.
pub fn follow(ui: &mut Ui) -> bool {
    match ui.game.visit.as_deref() {
        Some(VisitView::Container(_)) => ui.open_once(Container::default()),
        Some(VisitView::Store(_)) => ui.open_once(Store::default()),
        Some(VisitView::Workbench(_)) => ui.open_once(Workbench::default()),
        Some(VisitView::GalaxyMap(_)) => ui.open_once(GalaxyMap::default()),
        Some(VisitView::SwoopWorkshop(_)) => ui.open_once(SwoopWorkshop::default()),
        // The laboratory and the data pad of K2 have no screens yet.
        Some(VisitView::Lab(_) | VisitView::DataPad(_)) | None => {}
    }
    if ui.game.pazaak.is_some() {
        ui.open_once(Pazaak::default());
    }
    ui.game.visit.is_some() || ui.game.pazaak.is_some()
}

/// Whether the player pressed the button that leads back, if there is one, or the key for it, which sounds like a button on
/// these screens.
fn leaves(ui: &mut Ui, button: Option<&str>) -> bool {
    if ui.wants_back() {
        ui.play(Sound::CLICK);
        return true;
    }
    button.is_some_and(|button| ui.pressed(button))
}
