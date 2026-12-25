//! The sounds of things: doors that open, boxes that shut.

use ke_formats::ResRef;
use ke_frame::{Sound, SoundEvent, SoundGroup};
use ke_math::Vec3;

use crate::content::Content;
use crate::output::Output;

/// What a door or placeable does that can be heard. The names are those of the columns in `placeableobjsnds.2da`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Noise {
    Opened,
    Closed,
    Destroyed,
    /// Somebody tries it, and it is locked.
    Locked,
}

impl Noise {
    fn column(self) -> &'static str {
        match self {
            Self::Opened => "opened",
            Self::Closed => "closed",
            Self::Destroyed => "destroyed",
            Self::Locked => "locked",
        }
    }

    /// The sound of a thing in a row of `genericdoors.2da` or `placeables.2da`. Not everything makes one.
    pub(crate) fn sound(self, content: &Content, table: &str, row: i32) -> Option<ResRef> {
        let things = content.table(table)?;
        let kind = things.int(usize::try_from(row).ok()?, things.column("soundapptype"))?;
        let sounds = content.table("placeableobjsnds")?;
        ResRef::new(sounds.text(usize::try_from(kind).ok()?, sounds.column(self.column()))?)
    }

    /// Lets it be heard at a place.
    pub(crate) fn play(self, content: &Content, table: &str, row: i32, place: Vec3, output: &mut Output) {
        if let Some(name) = self.sound(content, table, row) {
            output.sounds.push(SoundEvent::Play(Sound {
                name,
                group: SoundGroup::PlacedOnce,
                place: Some(place),
                volume: 127,
                reach: None,
                variance: None,
            }));
        }
    }
}
