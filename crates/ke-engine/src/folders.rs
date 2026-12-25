use std::path::{Path, PathBuf};
use std::{env, io};

use ke_formats::Game;

/// The folder for everything that the program writes on this PC.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folders(PathBuf);

impl Folders {
    /// The folder that the player names, or else the usual one of the Windows user.
    pub fn new(named: Option<&Path>) -> io::Result<Self> {
        if let Some(folder) = named {
            return Ok(Self(folder.into()));
        }
        let local = env::var_os("LOCALAPPDATA").ok_or_else(|| io::Error::other("LOCALAPPDATA is not set"))?;
        Ok(Self(PathBuf::from(local).join("kotor-remaster")))
    }

    pub fn log(&self) -> PathBuf {
        self.0.join("engine.log")
    }

    pub fn crashes(&self) -> PathBuf {
        self.0.join("crashes")
    }

    pub fn settings(&self) -> PathBuf {
        self.0.join("settings.json")
    }

    /// Saved games. A game can't read those of the other one.
    pub fn saves(&self, game: Game) -> PathBuf {
        self.0.join("saves").join(short_name(game))
    }

    /// What is known about the pictures of the interface.
    pub fn catalogue(&self, game: Game) -> PathBuf {
        self.0.join(format!("pictures-{}.bin", short_name(game)))
    }

    /// Converted textures and models.
    pub fn assets(&self) -> PathBuf {
        self.0.join("assets")
    }

    /// Pipelines that the graphics driver has compiled.
    pub fn pipelines(&self) -> PathBuf {
        self.0.join("pipelines.bin")
    }
}

/// How options and folders call a game.
pub fn short_name(game: Game) -> &'static str {
    match game {
        Game::K1 => "k1",
        Game::K2 => "k2",
    }
}
