use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use ke_assets::{Handle, Hold, Priority, Texture};
use ke_formats::gff::{Gender, Struct};
use ke_formats::{Game, ResRef, TwoDa};
use ke_frame::{Blend, Filter, ImageId};
use ke_jobs::{Background, Requests};
use ke_ui::{Font, Image, Source};

use super::choice;
use crate::catalogue::PictureInfo;
use crate::open_game::OpenGame;

/// The files of a game as the screens ask for them.
#[derive(Debug)]
pub struct GameSource {
    game: Arc<OpenGame>,
    pictures: Pictures,
    /// Pictures of saved games on their way.
    reading: Requests<()>,
}

/// The pictures that the screens have asked for, by their numbers. They stay loaded.
#[derive(Clone, Default)]
pub struct Pictures(Rc<RefCell<Vec<Hold<Texture>>>>);

impl Pictures {
    /// The textures by the numbers of the pictures.
    pub fn handles(&self) -> Vec<Handle<Texture>> {
        self.0.borrow().iter().map(Hold::handle).collect()
    }

    fn add(&self, game: &OpenGame, name: &str) -> ImageId {
        let mut pictures = self.0.borrow_mut();
        pictures.push(game.assets.hold(game.assets.handle(name), Priority::Now));
        ImageId(pictures.len() as u32 - 1)
    }
}

impl GameSource {
    pub fn new(game: Arc<OpenGame>, pictures: Pictures, workers: &Background) -> Self {
        Self { game, pictures, reading: workers.requests() }
    }

    /// What is known of a picture before it is loaded. One that isn't in the catalogue is looked at now, which the disk may
    /// hold up for a moment.
    fn info(&self, name: ResRef) -> Option<PictureInfo> {
        if let Some(known) = self.game.interface.pictures.find(name) {
            return Some(known.clone());
        }
        let layers = self.game.assets.layers();
        let file = layers.game().find_texture(name)?;
        ke_log::debug!("the picture {name} isn't in the catalogue");
        let info = PictureInfo::read(layers.game(), &file);
        info.inspect_err(|problem| ke_log::warn!("the picture {name}: {problem}")).ok()
    }

    fn picture(&self, name: &str, info: &PictureInfo) -> Image {
        Image {
            id: self.pictures.add(&self.game, name),
            size: info.size,
            blend: if info.is_added { Blend::Add } else { Blend::Alpha },
            filter: if info.is_smooth { Filter::Linear } else { Filter::Nearest },
        }
    }
}

impl GameSource {
    /// The picture of a saved game, which a background thread reads. The program changes it when the player saves another one
    /// in its place.
    fn picture_of_save(&mut self, name: &str, folder: &str) -> Image {
        /// A dark pixel, until the picture is there.
        const NOTHING: [u8; 21] = [0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 24, 0, 0, 0, 0];
        let (game, name, folder) = (self.game.clone(), name.to_owned(), folder.to_owned());
        let add = |game: &OpenGame, name: &str, picture: Vec<u8>| {
            game.assets.change_layers(|layers| layers.add_picture(name, picture));
        };
        if game.assets.layers().find_texture(&name.to_ascii_lowercase()).is_none() {
            add(&game, &name, NOTHING.to_vec());
            while self.reading.take_ready().is_some() {}
            let (game, name) = (game.clone(), name.clone());
            self.reading.ask(move || {
                if let Some(picture) = game.saves.picture(&folder) {
                    add(&game, &name, picture);
                }
            });
        }
        let id = self.pictures.add(&game, &name);
        // All of them are as large as those of the original.
        Image { id, size: [256; 2], blend: Blend::Alpha, filter: Filter::Linear }
    }
}

impl Source for GameSource {
    fn game(&self) -> Game {
        self.game.game()
    }

    fn layout(&mut self, name: &str) -> Option<Struct> {
        if name == choice::LAYOUT {
            return choice::layout(self);
        }
        self.game.interface.layout(ResRef::new(name)?)
    }

    fn image(&mut self, name: &str) -> Option<Image> {
        if let Some(folder) = name.strip_prefix("save:") {
            return Some(self.picture_of_save(name, folder));
        }
        let info = self.info(ResRef::new(name)?)?;
        Some(self.picture(name, &info))
    }

    fn font(&mut self, name: &str) -> Option<Font> {
        let info = self.info(ResRef::new(name)?)?;
        let metrics = info.font.clone()?;
        Some(Font::new(self.picture(name, &info), metrics, self.game.texts.code_page()))
    }

    fn text(&mut self, strref: u32) -> String {
        self.game.texts.text(strref, Gender::Male).into_owned()
    }

    fn table(&mut self, name: &str) -> Option<TwoDa> {
        let table = TwoDa::read(self.game.interface.table(ResRef::new(name)?)?);
        table.inspect_err(|error| ke_log::error!("the table {name}: {error}")).ok()
    }
}

impl fmt::Debug for Pictures {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} pictures", self.0.borrow().len())
    }
}
