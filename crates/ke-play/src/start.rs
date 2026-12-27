use std::path::{Path, PathBuf};
use std::{fs, io};

use ke_formats::gff::Gender;
use ke_formats::{Game, ResRef};
use ke_game::area::Destination;
use ke_game::module;
use ke_game::object::{Creature, Kind, Object};
use ke_game::save::{LoadError, OriginalSave};
use ke_game::{Content, Midway, NewCharacter, World};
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
    /// Where another route of the list has ended. That one has to be played first.
    After(String),
    /// The middle of a story that nobody has played up to there yet: the name of a file in the folder `midway`, which says what
    /// the parts before leave behind. Once there is a route through them, `After` takes its place.
    Midway(String),
}

/// The folders outside of the repository from which routes begin.
#[derive(Clone, Copy, Debug)]
pub struct Folders<'a> {
    /// The one with the saves of the original.
    pub saves: &'a Path,
    /// The one with the states in which routes have ended.
    pub ends: &'a Path,
}

impl Default for Folders<'_> {
    /// None at all, which is enough for a new campaign.
    fn default() -> Self {
        Self { saves: Path::new(""), ends: Path::new("") }
    }
}

impl Folders<'_> {
    fn end(self, route: &str) -> PathBuf {
        self.ends.join(format!("{}.world", route.to_ascii_lowercase()))
    }

    /// Whether there is a folder for the ends of routes.
    fn keeps_ends(self) -> bool {
        !self.ends.as_os_str().is_empty()
    }

    /// Whether a route has left its end.
    pub(crate) fn has_end(self, route: &str) -> bool {
        self.end(route).is_file()
    }

    /// Forgets how a route ended, because it is played again.
    ///
    /// # Errors
    ///
    /// Fails when the file is there and can't be deleted.
    pub fn forget_end(self, route: &str) -> io::Result<()> {
        if !self.keeps_ends() {
            return Ok(());
        }
        match fs::remove_file(self.end(route)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Keeps the world at the end of a route, for those that begin after it. Without a folder for ends it does nothing.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be written.
    pub fn keep_end(self, route: &str, world: &World) -> io::Result<()> {
        if !self.keeps_ends() {
            return Ok(());
        }
        fs::create_dir_all(self.ends)?;
        fs::write(self.end(route), world.store())
    }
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

    /// The routes of a game in groups: those of a group begin one after the other, and need no other group.
    pub fn groups(&self, game: Game) -> Vec<Vec<&RouteStart>> {
        let mut groups: Vec<Vec<&RouteStart>> = Vec::new();
        for route in self.iter().filter(|route| route.game == game) {
            let before = match &route.start {
                Start::After(before) => {
                    groups.iter_mut().find(|group| group.iter().any(|other| other.route == *before))
                }
                Start::Campaign(_) | Start::Save(_) | Start::Midway(_) => None,
            };
            match before {
                Some(group) => group.push(route),
                None => groups.push(vec![route]),
            }
        }
        groups
    }
}

impl Start {
    /// The middle of a story with this name, if there is one.
    pub(crate) fn midway(name: &str) -> Option<Self> {
        midway(name).ok().map(|_| Self::Midway(name.to_owned()))
    }

    /// Makes the world. The same seed gives the same campaign. A game that goes on keeps its own random numbers with the seed
    /// 1, and gets others with any other seed.
    ///
    /// # Errors
    ///
    /// Fails when the module can't be opened, when the save is missing or damaged, or when the route before wasn't played to
    /// its end.
    pub fn world(&self, library: &mut impl Library, folders: Folders<'_>, seed: u32) -> Result<World, PlayError> {
        match self {
            Self::After(route) => {
                let end = fs::read(folders.end(route)).map_err(|_| PlayError::NotPlayed(route.clone()))?;
                Ok(with_dice(World::restore(&end).map_err(LoadError::World)?, seed))
            }
            Self::Save(folder) => {
                let save = OriginalSave::read(&folders.saves.join(folder))?;
                Ok(with_dice(save.world(library.module(save.module())?)?, seed))
            }
            Self::Campaign(name) => {
                let mut world = campaign(library.module(*name)?, None, seed);
                open_module(&mut world, library, &Destination::entry(*name))?;
                Ok(world)
            }
            Self::Midway(name) => {
                let midway = midway(name)?;
                let content = library.module(midway.module)?;
                let mut world = campaign(content, Some(midway.class), seed);
                midway.prepare(&mut world, content).map_err(PlayError::NotInTheGame)?;
                let waypoint = midway.waypoint.as_str().into();
                open_module(&mut world, library, &Destination { waypoint, ..Destination::entry(midway.module) })?;
                Ok(world)
            }
        }
    }
}

/// Gives a game that goes on other random numbers, unless the seed is 1.
fn with_dice(mut world: World, seed: u32) -> World {
    if seed != 1 {
        world.random = World::new(seed).random;
    }
    world
}

/// A new campaign with a character for whom the game makes every choice, before its first module opens.
pub(crate) fn campaign(content: &Content, class: Option<ClassId>, seed: u32) -> World {
    let mut world = World::new(seed);
    module::begin(&mut world, content);
    let class = class.unwrap_or(match content.game() {
        Game::K1 => ClassId::SCOUNDREL,
        Game::K2 => ClassId::JEDI_GUARDIAN,
    });
    let character = NewCharacter::quick(content, class, Gender::Male);
    // Without the tables of a game he can do nothing but walk.
    let nobody = || Object::new(Kind::Creature(Box::<Creature>::default()), "player");
    let character = character.and_then(|character| character.into_object(content)).unwrap_or_else(nobody);
    module::add_player(&mut world, character);
    world
}

/// What the story has left behind where it is entered in its middle.
fn midway(name: &str) -> Result<Midway, PlayError> {
    let text = match name {
        "k2_after_telos" => include_str!("../midway/k2_after_telos.json"),
        _ => return Err(PlayError::NotInTheGame(format!("the middle of a story called {name}"))),
    };
    json::from_text(text).map_err(|problem| PlayError::NotInTheGame(format!("{name}: {problem}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_route_in_the_list_has_a_file() {
        let folder = Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("cargo runs the tests"))
            .join("../../engine/tests/walk");
        for RouteStart { route, .. } in Routes::of_the_repository().iter() {
            assert!(folder.join(format!("{route}.walk")).exists(), "{route}");
        }
    }

    #[test]
    fn every_story_that_is_entered_midway_can_be_read() {
        for route in Routes::of_the_repository().iter() {
            if let Start::Midway(name) = &route.start {
                midway(name).unwrap_or_else(|problem| panic!("{}: {problem}", route.route));
            }
        }
        assert!(midway("k2_after_telos").is_ok());
        assert!(matches!(midway("nowhere"), Err(PlayError::NotInTheGame(_))));
    }

    #[test]
    fn a_route_stands_behind_the_one_that_it_goes_on_from() {
        let routes = Routes::of_the_repository();
        for (at, route) in routes.routes.iter().enumerate() {
            if let Start::After(before) = &route.start {
                let known = routes.routes[..at].iter().any(|other| other.route == *before && other.game == route.game);
                assert!(known, "{} goes on from {before}", route.route);
            }
        }
    }

    #[test]
    fn routes_that_go_on_from_each_other_are_one_group() {
        let route = |name: &str, game, start| RouteStart { route: name.to_owned(), game, start };
        let save = || Start::Save("a save".to_owned());
        let after = |name: &str| Start::After(name.to_owned());
        let routes = Routes {
            routes: vec![
                route("a", Game::K2, save()),
                route("b", Game::K2, after("a")),
                route("c", Game::K2, save()),
                route("d", Game::K1, save()),
                route("e", Game::K2, after("b")),
                route("f", Game::K2, after("a")),
            ],
        };
        let groups = routes.groups(Game::K2);
        let names = |group: &Vec<&RouteStart>| group.iter().map(|route| route.route.clone()).collect::<String>();
        assert_eq!(groups.iter().map(names).collect::<Vec<_>>(), ["abef", "c"]);
    }

    #[test]
    fn a_game_goes_on_with_its_own_dice_or_with_those_of_a_seed() {
        struct Nothing;
        impl Library for Nothing {
            fn module(&mut self, _: ResRef) -> Result<&Content, PlayError> {
                Err(PlayError::NotPlayed(String::new()))
            }
        }
        let folder = std::env::temp_dir().join(format!("ke-play-dice-{}", std::process::id()));
        let folders = Folders { ends: &folder, ..Folders::default() };
        folders.keep_end("a", &World::new(7)).expect("the folder of the PC for such files can be written");
        let random = |seed| {
            let world = Start::After("a".to_owned()).world(&mut Nothing, folders, seed);
            world.expect("the end is there").random
        };
        assert_eq!(random(1), World::new(7).random);
        assert_eq!(random(2), World::new(2).random);
        fs::remove_dir_all(&folder).expect("nobody else uses it");
    }

    #[test]
    fn the_end_of_a_route_is_kept_until_it_is_played_again() {
        let folder = std::env::temp_dir().join(format!("ke-play-ends-{}", std::process::id()));
        let folders = Folders { ends: &folder, ..Folders::default() };
        folders.forget_end("a").expect("there is nothing to forget");
        let world = World::new(7);
        folders.keep_end("A", &world).expect("the folder of the PC for such files can be written");
        let kept = fs::read(folders.end("a")).expect("it was just written");
        assert_eq!(World::restore(&kept).expect("it is a world").hash(), world.hash());
        folders.forget_end("a").expect("it is there");
        assert!(!folders.end("a").exists());
        fs::remove_dir_all(&folder).expect("nobody else uses it");
    }
}
