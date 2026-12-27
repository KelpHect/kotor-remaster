//! The galaxy map: which planets the player knows of, which of them it can go to, and which one it has chosen.

use ke_formats::{Game, ResRef};
use ke_frame::{GalaxyMapView, ObjectId, PlanetCommand, PlanetView, VisitView};
use ke_reflect::Reflect;
use ke_script::Action;

use crate::script::{Ctx, Table};
use crate::world::World;

/// What the galaxy map shows.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Galaxy {
    /// The planets, by the rows of `planetary.2da`.
    pub planets: [Planet; 16],
    /// The one that the player has chosen.
    pub chosen: Option<u8>,
    /// The one that was chosen when the map came up. Without any the map chooses one itself.
    start: Option<u8>,
    /// Whether the player looks at the map.
    is_shown: bool,
}

/// A planet on the map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Reflect)]
pub struct Planet {
    /// Whether the player knows of it.
    pub is_known: bool,
    /// Whether the player can choose it.
    pub is_open: bool,
}

impl Galaxy {
    /// Chooses a planet that is known and, in K1, open. Nothing changes for others (K1 0x00563b60, K2 0x005fed90).
    fn choose(&mut self, planet: usize, game: Game) {
        if self.planets.get(planet).is_some_and(|planet| planet.is_known && (planet.is_open || game == Game::K2)) {
            self.chosen = u8::try_from(planet).ok();
        }
    }
}

/// What the player sees of the map while it is up.
pub(crate) fn view(world: &World) -> Option<VisitView> {
    let Galaxy { planets, chosen, start, is_shown } = &world.party.galaxy;
    let show = |planet: &Planet| PlanetView { is_known: planet.is_known, is_open: planet.is_open };
    let view = GalaxyMapView { chosen: *chosen, start: *start, planets: planets.iter().map(show).collect() };
    is_shown.then_some(VisitView::GalaxyMap(view))
}

/// Does what the player asks for on the map.
pub(crate) fn obey(ctx: &mut Ctx<'_>, command: &PlanetCommand) {
    if !ctx.world.party.galaxy.is_shown {
        return;
    }
    match command {
        PlanetCommand::Choose(planet) => ctx.world.party.galaxy.choose((*planet).into(), ctx.content.game()),
        PlanetCommand::Travel => {
            // The script decides whether the party goes, and where to. It runs on no object (K1 0x00695980).
            ctx.run(ResRef::new("k_sup_galaxymap").unwrap_or_default(), ObjectId::INVALID);
            close(ctx.world);
        }
        PlanetCommand::Close => close(ctx.world),
    }
}

fn close(world: &mut World) {
    world.party.galaxy.is_shown = false;
    world.clock.set_paused(false);
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::ShowGalaxyMap, show_galaxy_map);
    table.add(Action::GetSelectedPlanet, |ctx: &mut Ctx<'_>| ctx.world.party.galaxy.chosen.map_or(-1, i32::from));
    table.add(Action::SetPlanetAvailable, |ctx: &mut Ctx<'_>, planet: i32, is_known: bool| {
        if let Some(planet) = planet_mut(ctx, planet) {
            planet.is_known = is_known;
        }
    });
    table.add(Action::GetPlanetAvailable, |ctx: &mut Ctx<'_>, planet: i32| {
        planet_mut(ctx, planet).is_some_and(|planet| planet.is_known)
    });
    table.add(Action::SetPlanetSelectable, |ctx: &mut Ctx<'_>, planet: i32, is_open: bool| {
        if let Some(planet) = planet_mut(ctx, planet) {
            planet.is_open = is_open;
        }
    });
    table.add(Action::GetPlanetSelectable, |ctx: &mut Ctx<'_>, planet: i32| {
        planet_mut(ctx, planet).is_some_and(|planet| planet.is_open)
    });
}

fn planet_mut<'a>(ctx: &'a mut Ctx<'_>, planet: i32) -> Option<&'a mut Planet> {
    ctx.world.party.galaxy.planets.get_mut(usize::try_from(planet).ok()?)
}

/// Shows the map, with this planet chosen if that is possible. Without any choice the first possible one is chosen
/// (K1 0x0062d040, 0x00694b40, K2 0x007ca730, 0x008984d0).
fn show_galaxy_map(ctx: &mut Ctx<'_>, planet: i32) {
    let game = ctx.content.game();
    let galaxy = &mut ctx.world.party.galaxy;
    if let Ok(planet) = usize::try_from(planet) {
        galaxy.choose(planet, game);
    }
    galaxy.start = galaxy.chosen;
    if galaxy.chosen.is_none() {
        let first = galaxy.planets.iter().position(|planet| planet.is_known && planet.is_open);
        first.into_iter().for_each(|planet| galaxy.choose(planet, game));
    }
    galaxy.is_shown = true;
    ctx.world.clock.set_paused(true);
}
