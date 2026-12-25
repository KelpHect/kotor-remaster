use std::cell::RefCell;
use std::fmt;
use std::rc::Rc;
use std::sync::Arc;

use ke_assets::{Handle, Hold, Priority, Texture};
use ke_formats::gff::{Gender, Struct};
use ke_formats::{Game, ResRef, TwoDa};
use ke_frame::{Blend, Filter, ImageId};
use ke_ui::{Font, Image, Source};

use super::choice;
use crate::catalogue::PictureInfo;
use crate::open_game::OpenGame;

/// The files of a game as the screens ask for them.
#[derive(Debug)]
pub struct GameSource {
    game: Arc<OpenGame>,
    pictures: Pictures,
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
    pub fn new(game: Arc<OpenGame>, pictures: Pictures) -> Self {
        Self { game, pictures }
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
