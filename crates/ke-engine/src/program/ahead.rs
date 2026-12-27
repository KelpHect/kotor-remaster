//! Converts textures and models before the player comes to them.

use std::collections::BTreeSet;

use ke_assets::{Assets, Layers, module_assets};
use ke_formats::{ReadError, ResRef, Resources, Screen};
use ke_frame::SaveView;
use ke_game::save::Saves;
use ke_game::{World, first_module};
use ke_jobs::{Background, Requests};

use super::saving;
use crate::open_game::OpenGame;

/// How many threads convert while somebody plays. In the menu it is all but one.
const WHILE_PLAYING: usize = 2;

/// Converts everything that isn't stored yet, on threads with the lowest priority and until the store is full: first what the
/// modules need to which the player goes next, then the rest of the game.
///
/// From the main menu the way leads to the last saved game or to the start of a new one.
pub fn from_menu(game: &OpenGame, saves: &[SaveView], workers: &Background) -> Requests<()> {
    let last = saves.iter().max_by_key(|save| save.saved).map(|save| save.folder.clone());
    let (files, first) = (game.saves.clone(), first_module(game.game()));
    game.assets.set_converters(usize::MAX);
    start(game.assets.clone(), workers, move || last_module(&files, last).into_iter().chain([first]).collect())
}

/// The same from a module, whose doors and triggers are the ways to others.
pub fn from_module(game: &OpenGame, world: &World, workers: &Background) -> Requests<()> {
    let modules = ways_out(world).into_iter().collect();
    game.assets.set_converters(WHILE_PLAYING);
    start(game.assets.clone(), workers, move || modules)
}

fn start(assets: Assets, workers: &Background, modules: impl FnOnce() -> Vec<ResRef> + Send + 'static) -> Requests<()> {
    let mut listing = workers.requests();
    listing.ask(move || {
        let layers = assets.layers();
        let modules = modules().into_iter().filter_map(|module| {
            let mut layers: Layers = (*layers).clone();
            let game = with_module(layers.game(), module).ok()?;
            let wanted = module_assets(&game).ok()?;
            layers.set_game(game);
            Some((layers, wanted))
        });
        assets.convert_next(modules);
        assets.convert_all();
    });
    listing
}

/// The files of the game while the party is in a module.
pub fn with_module(game: &Resources, module: ResRef) -> Result<Resources, ReadError> {
    let mut game = game.clone();
    // The faces for making a character are only for that.
    game.mount_screen(Screen::MainMenu)?;
    game.mount_module(module, None)?;
    Ok(game)
}

fn last_module(saves: &Saves, folder: Option<String>) -> Option<ResRef> {
    saves.load(&folder?).ok().map(|save| saving::module(&save))
}

/// The modules to which doors and triggers lead.
fn ways_out(world: &World) -> BTreeSet<ResRef> {
    let ways = world.objects.placed().iter().filter_map(|id| world.objects.get(*id)?.passage());
    ways.map(|way| way.module).filter(|module| !module.is_empty()).collect()
}
