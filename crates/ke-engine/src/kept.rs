use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::{fs, io};

use ke_formats::{Game, ResRef};
use ke_frame::{Attachment, FigureView, Settings, TitleView};
use ke_jobs::{Background, Requests};
use ke_reflect::{Reflect, json};

/// What the program remembers from one run to the next, besides saved games.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Kept {
    /// Folders of installed games that are looked at before those of Steam and GOG.
    #[reflect(default)]
    pub installs: Vec<String>,
    /// The game to start when both are installed. Without one the player is asked.
    #[reflect(default)]
    pub game: Option<Game>,
    #[reflect(default)]
    pub k1: OfGame,
    #[reflect(default)]
    pub k2: OfGame,
}

/// What belongs to one of the games.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct OfGame {
    /// What the player has set.
    #[reflect(default)]
    pub settings: Settings,
    /// Whether the options of the original have been looked at, which happens once.
    #[reflect(default)]
    pub knows_original: bool,
    /// The movies that the player has seen while playing, which the main menu shows again.
    #[reflect(default)]
    pub seen_movies: BTreeSet<String>,
    /// K2: which pieces of music the player knows. See [`ProgramView::known_music`](ke_frame::ProgramView::known_music).
    #[reflect(default)]
    pub known_music: u16,
    /// K2: who is behind the main menu.
    #[reflect(default)]
    pub title: Title,
}

/// What the scene behind the main menu of K2 takes from the last game (K2 0x007b5f50).
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Title {
    /// See [`TitleView::lord`].
    pub lord: u8,
    pub hero: Option<Hero>,
}

/// What the character of the player looked like.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Hero {
    model: ResRef,
    texture: Option<ResRef>,
    head: Option<ResRef>,
    head_texture: Option<ResRef>,
}

/// The node on which heads hang.
const HEAD: &str = "headhook";

impl Title {
    pub fn view(&self) -> TitleView {
        TitleView { lord: self.lord, hero: self.hero.as_ref().map(Hero::figure) }
    }
}

impl Hero {
    pub fn of(figure: &FigureView) -> Self {
        let head = figure.attachments.iter().find(|part| part.node == HEAD);
        Self {
            model: figure.model,
            texture: figure.texture,
            head: head.map(|head| head.model),
            head_texture: head.and_then(|head| head.texture),
        }
    }

    fn figure(&self) -> FigureView {
        let head = self.head.map(|model| Attachment {
            model,
            node: HEAD,
            texture: self.head_texture,
            follows: true,
            ..Attachment::default()
        });
        FigureView { model: self.model, texture: self.texture, attachments: head.into_iter().collect() }
    }
}

impl Kept {
    pub fn of(&self, game: Game) -> &OfGame {
        match game {
            Game::K1 => &self.k1,
            Game::K2 => &self.k2,
        }
    }

    pub fn of_mut(&mut self, game: Game) -> &mut OfGame {
        match game {
            Game::K1 => &mut self.k1,
            Game::K2 => &mut self.k2,
        }
    }
}

/// Keeps what is to be remembered in a file. The file is written in the background, and nothing gets lost when the program ends
/// meanwhile.
#[derive(Debug)]
pub struct Keeper {
    pub now: Kept,
    /// What the file has, or will have when the writing is done.
    written: Kept,
    writing: Requests<io::Result<()>>,
    path: PathBuf,
}

impl Keeper {
    /// Reads the file. One that is damaged stays beside the new one, for whoever wants to repair it.
    pub fn open(path: PathBuf, workers: &Background) -> Self {
        let kept = read(&path).unwrap_or_else(|problem| {
            let aside = path.with_extension("damaged.json");
            ke_log::error!("{}: {problem}. It is kept as {}", path.display(), aside.display());
            if let Err(error) = fs::rename(&path, &aside) {
                ke_log::error!("{}: {error}", path.display());
            }
            Kept::default()
        });
        Self { now: kept.clone(), written: kept, writing: workers.requests(), path }
    }

    /// Has changes written. Several in a short time are written once.
    pub fn update(&mut self) {
        while let Some(result) = self.writing.take_ready() {
            self.report(&result);
        }
        if self.now != self.written && self.writing.is_empty() {
            self.written = self.now.clone();
            let (kept, path) = (self.now.clone(), self.path.clone());
            self.writing.ask(move || write(&path, json::to_document(&kept)));
        }
    }

    fn report(&self, result: &io::Result<()>) {
        if let Err(error) = result {
            ke_log::error!("{}: {error}", self.path.display());
        }
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        while let Some(result) = self.writing.wait() {
            self.report(&result);
        }
        if self.now != self.written {
            self.report(&write(&self.path, json::to_document(&self.now)));
        }
    }
}

fn read(path: &Path) -> Result<Kept, String> {
    match fs::read_to_string(path) {
        Ok(text) => json::from_document(&text).map_err(|error| error.to_string()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Kept::default()),
        Err(error) => Err(error.to_string()),
    }
}

/// Writes a file so that there is always a whole one: the old or the new.
pub fn write(path: &Path, content: impl AsRef<[u8]>) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let beside = path.with_extension("new");
    fs::write(&beside, content)?;
    fs::rename(&beside, path)
}

#[cfg(test)]
mod tests {
    use std::env;

    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = env::temp_dir().join(format!("ke-engine-kept-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn the_hero_of_the_last_game_keeps_the_head_but_no_mask() {
        let name = |name: &str| ResRef::new(name).expect("short");
        let mask = Attachment { model: name("mask"), node: "gogglehook", ..Attachment::default() };
        let head = Attachment {
            model: name("head"),
            node: HEAD,
            texture: Some(name("pale")),
            follows: true,
            attachments: vec![mask],
            ..Attachment::default()
        };
        let mut figure = FigureView { model: name("body"), texture: Some(name("robe")), attachments: vec![head] };
        let kept = Kept {
            k2: OfGame { title: Title { lord: 4, hero: Some(Hero::of(&figure)) }, ..OfGame::default() },
            ..Kept::default()
        };
        let again: Kept = json::from_document(&json::to_document(&kept)).expect("it was just written");
        figure.attachments[0].attachments.clear();
        assert_eq!(again.k2.title.view(), TitleView { lord: 4, hero: Some(figure) });
    }

    #[test]
    fn changes_are_there_in_the_next_run() {
        let (folder, workers) = (folder("next"), Background::new(1).expect("a thread"));
        let path = folder.join("settings.json");
        let mut keeper = Keeper::open(path.clone(), &workers);
        assert_eq!(keeper.now, Kept::default());
        for volume in [10, 20, 30] {
            keeper.now.k2.settings.sound.music = volume;
            keeper.update();
        }
        keeper.now.k1.seen_movies.insert("01a".into());
        let last = keeper.now.clone();
        // The program ends right after the last change.
        drop(keeper);
        let again = Keeper::open(path, &workers);
        assert_eq!(again.now, last);
        assert_eq!((again.now.k1.settings.sound.music, again.now.k2.settings.sound.music), (85, 30));
        drop(again);
        fs::remove_dir_all(folder).expect("the folder made above");
    }

    #[test]
    fn a_damaged_file_is_put_aside_and_an_old_one_gets_new_fields() {
        let (folder, workers) = (folder("damaged"), Background::new(1).expect("a thread"));
        let path = folder.join("settings.json");
        write(&path, "{\"$type\": \"Kept\", \"k1\": ").expect("a new file");
        assert_eq!(Keeper::open(path.clone(), &workers).now, Kept::default());
        let aside = fs::read_to_string(folder.join("settings.damaged.json")).expect("the damaged file is still there");
        assert!(aside.ends_with("\"k1\": "), "{aside}");
        // A file that knows only one of the settings, as one from an older program would.
        let whole = json::to_document(&Kept { game: Some(Game::K2), ..Kept::default() });
        let start = whole.find("\"k1\"").expect("a part for the first game");
        let old = format!("{}}}\n", whole[..start].trim_end().trim_end_matches(','));
        write(&path, &old).expect("a new file");
        assert_eq!(Keeper::open(path, &workers).now, Kept { game: Some(Game::K2), ..Kept::default() }, "{old}");
        fs::remove_dir_all(folder).expect("the folder made above");
    }
}
