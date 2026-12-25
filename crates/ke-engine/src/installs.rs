//! Finding the installed games.

use std::fs;
use std::path::{Path, PathBuf};

use ke_formats::{Game, Install};
use ke_platform::{Hive, registry_text};

/// Where games may lie.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Places {
    /// Folders that somebody has named: the player, or the installer of a game.
    pub folders: Vec<PathBuf>,
    /// The folder of Steam itself. It knows where its games are.
    pub steam: Option<PathBuf>,
}

/// The number of a game in Steam's shop, and where the installers of other shops write its folder: a key and a value in the
/// registry.
struct Shop {
    steam: u32,
    registry: &'static [(&'static str, &'static str)],
}

const fn shop(game: Game) -> Shop {
    match game {
        Game::K1 => Shop {
            steam: 32370,
            registry: &[
                (r"SOFTWARE\GOG.com\Games\1207666283", "path"),
                (r"SOFTWARE\BioWare\SW\KOTOR", "Path"),
                (r"SOFTWARE\LucasArts\KotOR", "InstallPath"),
            ],
        },
        Game::K2 => Shop {
            steam: 208_580,
            registry: &[(r"SOFTWARE\GOG.com\Games\1421404581", "path"), (r"SOFTWARE\LucasArts\KotOR2", "Path")],
        },
    }
}

const GAMES: [Game; 2] = [Game::K1, Game::K2];

impl Places {
    /// The places on this PC. Those that the player has named come first.
    pub fn of_this_pc(named: Vec<PathBuf>) -> Self {
        let registry = GAMES.into_iter().flat_map(|game| shop(game).registry);
        let installed = registry.filter_map(|(key, value)| registry_text(Hive::Computer, key, value));
        Self {
            folders: named.into_iter().chain(installed.map(PathBuf::from)).collect(),
            steam: registry_text(Hive::User, r"Software\Valve\Steam", "SteamPath").map(PathBuf::from),
        }
    }

    /// The first install of each game. One that is there but damaged is only reported.
    pub fn find(&self) -> Vec<Install> {
        let mut found: Vec<Install> = Vec::new();
        let mut look_at = |folder: &Path| {
            if !folder.join("chitin.key").is_file() {
                return;
            }
            match Install::open(folder) {
                Ok(install) if found.iter().any(|other| other.game() == install.game()) => {}
                Ok(install) => found.push(install),
                Err(error) => ke_log::error!("{}: {error}", folder.display()),
            }
        };
        self.folders.iter().for_each(|folder| look_at(folder));
        for library in self.steam.iter().flat_map(|steam| libraries(steam)) {
            let apps = library.join("steamapps");
            for game in GAMES {
                let manifest = read(&apps.join(format!("appmanifest_{}.acf", shop(game).steam)));
                if let Some(folder) = texts_after("installdir", &manifest).next() {
                    look_at(&apps.join("common").join(folder));
                }
            }
        }
        found.sort_by_key(|install| install.game() == Game::K2);
        found
    }
}

/// The folders in which Steam installs games. The first is that of Steam itself.
fn libraries(steam: &Path) -> Vec<PathBuf> {
    let list = read(&steam.join("steamapps").join("libraryfolders.vdf"));
    let others = texts_after("path", &list).map(PathBuf::from);
    [steam.to_owned()].into_iter().chain(others).collect()
}

/// A file of Steam, or nothing when it isn't there.
fn read(path: &Path) -> String {
    fs::read(path).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default()
}

/// The texts that a file of Steam gives for a name: `"path"  "D:\\Games"`, with every backslash doubled.
fn texts_after<'a>(name: &'a str, file: &'a str) -> impl Iterator<Item = String> + 'a {
    file.lines().filter_map(move |line| {
        let (found, text) = line.trim().strip_prefix('"')?.split_once('"')?;
        let text = text.trim().strip_prefix('"')?.strip_suffix('"')?;
        found.eq_ignore_ascii_case(name).then(|| text.replace(r"\\", r"\"))
    })
}

#[cfg(test)]
mod tests {
    use std::env;

    use ke_formats::made_up;

    use super::*;

    #[test]
    fn games_are_found_in_every_library_of_steam_and_in_named_folders() {
        let root = env::temp_dir().join(format!("ke-engine-installs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (steam, other, named) = (root.join("Steam"), root.join("Other Ünit"), root.join("named"));
        let write = |path: PathBuf, text: String| {
            fs::create_dir_all(path.parent().expect("a folder")).expect("the folder for temporary files is writable");
            fs::write(path, text).expect("a new file");
        };
        let doubled = |path: &Path| path.display().to_string().replace('\\', r"\\");
        write(
            steam.join("steamapps/libraryfolders.vdf"),
            format!(
                "\"libraryfolders\"\n{{\n\t\"0\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t\t\"label\"\t\t\"\"\n\t}}\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\
                 \"{}\"\n\t}}\n}}\n",
                doubled(&steam),
                doubled(&other)
            ),
        );
        let app =
            |folder: &str| format!("\"AppState\"\n{{\n\t\"appid\"\t\t\"0\"\n\t\"installdir\"\t\t\"{folder}\"\n}}\n");
        write(other.join("steamapps/appmanifest_208580.acf"), app("Knights II"));
        write(steam.join("steamapps/appmanifest_32370.acf"), app("swkotor"));
        made_up::install(&other.join("steamapps/common/Knights II"), Game::K2, &[]);
        made_up::install(&named, Game::K1, &[]);
        // Steam still has its note, but the game is gone.
        let places = Places { folders: vec![root.join("nowhere"), named.clone()], steam: Some(steam) };
        let found = places.find();
        let folders: Vec<_> = found.iter().map(|install| (install.game(), install.root().to_owned())).collect();
        assert_eq!(folders, [(Game::K1, named), (Game::K2, other.join("steamapps/common/Knights II"))]);
        fs::remove_dir_all(root).expect("the folder made above");
    }
}
