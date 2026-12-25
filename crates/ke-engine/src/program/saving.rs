//! Saved games on their way to the disk and back.

use std::sync::mpsc::{self, SyncSender};

use ke_assets::Assets;
use ke_formats::{CodePage, ResRef};
use ke_frame::SaveView;
use ke_game::save::{Header, Save, SaveError, Saves, Slot};
use ke_game::{Content, World};
use ke_graph::{Capture, Picture};
use ke_jobs::{Background, Requests};
use ke_play::{Files, Journey, PlayError};

use crate::front::LONGEST_WAIT;
use crate::open_game::OpenGame;
use crate::pace::Pace;

/// The place of a saved game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Quick,
    Automatic,
    New,
    /// In place of the one in this folder.
    Old(String),
}

/// What is written and deleted in the background, one after the other. After each of it the list of saved games is another one.
#[derive(Debug)]
pub struct Shelf {
    saves: Saves,
    page: CodePage,
    assets: Assets,
    work: Requests<Result<Vec<SaveView>, SaveError>>,
}

impl Shelf {
    /// The saved games of an open game. The list of them is on its way.
    pub fn new(game: &OpenGame, workers: &Background) -> Self {
        let (saves, page) = (game.saves.clone(), game.texts.code_page());
        let mut this = Self { saves, page, assets: game.assets.clone(), work: workers.requests() };
        this.list();
        this
    }

    /// Reads the list again.
    pub fn list(&mut self) {
        self.change(|_, _| Ok(()));
    }

    pub fn delete(&mut self, folder: String) {
        self.change(move |saves, _| saves.delete(&folder));
    }

    /// Saves a game as it is now. Whoever draws the world hands its picture to the sender. Without one the save has none.
    pub fn save(&mut self, place: Place, name: &str, world: &World, content: &Content) -> SyncSender<Capture> {
        let (header, world) = (Header::of(world, content, name), world.clone());
        let (sender, photo) = mpsc::sync_channel::<Capture>(1);
        self.change(move |saves, assets| {
            let photo = photo.recv_timeout(LONGEST_WAIT).ok().and_then(|copy| copy.wait().ok());
            let picture = photo.map(|photo| small_picture(&photo)).unwrap_or_default();
            let slot = match &place {
                Place::Quick => Slot::Quick,
                Place::Automatic => Slot::Automatic,
                Place::New => Slot::New,
                Place::Old(folder) => Slot::Old(folder),
            };
            let folder = saves.save(slot, &header, &picture, &world)?;
            if !picture.is_empty() {
                assets.change_layers(|layers| layers.add_picture(&format!("save:{folder}"), picture));
            }
            Ok(())
        });
        sender
    }

    /// The new list of saved games, when something has changed it.
    pub fn take_list(&mut self, pace: Pace) -> Option<Vec<SaveView>> {
        match pace.collect(&mut self.work)? {
            Ok(list) => Some(list),
            Err(error) => {
                ke_log::error!("the game isn't saved: {error}");
                None
            }
        }
    }

    fn change(&mut self, work: impl FnOnce(&Saves, &Assets) -> Result<(), SaveError> + Send + 'static) {
        let (saves, assets, page) = (self.saves.clone(), self.assets.clone(), self.page);
        self.work.ask(move || work(&saves, &assets).map(|()| saves.list(page)));
    }
}

/// The module in which a saved game goes on.
pub fn module(save: &Save) -> ResRef {
    match save {
        Save::Own(world) => world.destination.as_ref().map_or(world.module.name, |destination| destination.module),
        Save::Original(save) => save.module(),
    }
}

/// Goes on with a saved game. It reads files.
pub fn resume(save: Save, files: Files) -> Result<Journey, PlayError> {
    match save {
        Save::Own(world) => Journey::resume(files, *world),
        Save::Original(save) => Journey::restore(files, &save),
    }
}

/// Width and height of the pictures in saved games.
const SIDE: u32 = 256;

/// The picture of the display as the list of saved games shows it: a TGA of 24 bits, as large as those of the original.
fn small_picture(photo: &Picture) -> Vec<u8> {
    let (width, height) = (photo.size.width, photo.size.height);
    let mut file = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 24, 0];
    // The mean of all pixels that lie under one of the small ones. The first row is the lowest.
    let part = |place: u32, side: u32| place * side / SIDE..((place + 1) * side).div_ceil(SIDE);
    for (column, row) in (0..SIDE).rev().flat_map(|row| (0..SIDE).map(move |column| (column, row))) {
        let (mut sum, mut count) = ([0_u32; 3], 0);
        for (x, y) in part(row, height).flat_map(|y| part(column, width).map(move |x| (x, y))) {
            let texel = photo.texel(x, y);
            sum.iter_mut().zip(texel).for_each(|(sum, value)| *sum += u32::from(*value));
            count += 1;
        }
        file.extend(sum.map(|sum| (sum / count.max(1)) as u8));
    }
    file
}

#[cfg(test)]
mod tests {
    use ke_gpu::Format;
    use ke_graph::Extent;

    use super::*;

    #[test]
    fn a_picture_is_made_small_and_stands_on_its_head() {
        // The upper half is blue and the lower one red, as the display stores them: blue, green, red.
        let texels =
            (0..512 * 640).flat_map(|texel| if texel < 512 * 320 { [200, 0, 0, 255] } else { [0, 0, 100, 255] });
        let photo = Picture { size: Extent::new(512, 640), format: Format::Bgra8Unorm, texels: texels.collect() };
        let file = small_picture(&photo);
        assert_eq!(file.len(), 18 + 256 * 256 * 3);
        assert_eq!((&file[18..21], &file[file.len() - 3..]), (&[0, 0, 100][..], &[200, 0, 0][..]));
    }
}
