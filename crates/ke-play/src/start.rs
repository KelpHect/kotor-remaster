use std::path::Path;

use ke_formats::gff::Gender;
use ke_formats::{Game, ResRef};
use ke_game::area::Destination;
use ke_game::module;
use ke_game::object::{Creature, Kind, Object};
use ke_game::save::OriginalSave;
use ke_game::{NewCharacter, World};
use ke_reflect::{Reflect, json};
use ke_rules::ClassId;

use crate::files::{Library, PlayError, open_module};

/// The routes of the repository in the order of the stories, and where each begins: the file `routes.json`.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Routes {
    routes: Vec<RouteStart>,
}

/// Where a route begins.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct RouteStart {
    /// The name of its file without the extension.
    pub route: String,
    /// The game it is for.
    pub game: Game,
    /// The state of the game before its first line.
    pub start: Start,
}

/// A state of the game to begin with.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub enum Start {
    /// A new campaign, which begins in this module, with a scoundrel or in the second game a guardian. The game makes every
    /// choice for him.
    Campaign(ResRef),
    /// A save of the original: its folder, below the one that holds all saves.
    Save(String),
}

impl Routes {
    /// The routes of the repository.
    pub fn of_the_repository() -> Self {
        json::from_text(include_str!("../routes.json")).expect("a test reads the same file")
    }

    /// Where a route begins. The name counts without regard to case.
    pub fn find(&self, route: &str) -> Option<&RouteStart> {
        self.routes.iter().find(|entry| entry.route.eq_ignore_ascii_case(route))
    }

    /// All of them.
    pub fn iter(&self) -> impl Iterator<Item = &RouteStart> {
        self.routes.iter()
    }
}

impl Start {
    /// Makes the world. The same seed gives the same campaign. `saves` is the folder that holds the saves.
    ///
    /// # Errors
    ///
    /// Fails when the module can't be opened, or when the save is missing or damaged.
    pub fn world(&self, library: &mut impl Library, saves: &Path, seed: u32) -> Result<World, PlayError> {
        match self {
            Self::Save(folder) => {
                let save = OriginalSave::read(&saves.join(folder))?;
                Ok(save.world(library.module(save.module())?)?)
            }
            Self::Campaign(name) => {
                let mut world = World::new(seed);
                let content = library.module(*name)?;
                module::begin(&mut world, content);
                let class = match content.game() {
                    Game::K1 => ClassId::SCOUNDREL,
                    Game::K2 => ClassId::JEDI_GUARDIAN,
                };
                let character = NewCharacter::quick(content, class, Gender::Male);
                // Without the tables of a game he can do nothing but walk.
                let nobody = || Object::new(Kind::Creature(Box::<Creature>::default()), "player");
                let character = character.and_then(|character| character.into_object(content)).unwrap_or_else(nobody);
                module::add_player(&mut world, character);
                open_module(&mut world, library, &Destination::entry(*name))?;
                Ok(world)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn every_route_in_the_list_has_a_file() {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../engine/tests/walk");
        for RouteStart { route, .. } in Routes::of_the_repository().iter() {
            assert!(folder.join(format!("{route}.walk")).exists(), "{route}");
        }
    }
}
