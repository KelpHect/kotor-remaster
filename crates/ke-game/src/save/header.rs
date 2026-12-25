use ke_formats::area::Are;
use ke_formats::gff::Gender;
use ke_formats::{ResId, ResRef, ResType};
use ke_reflect::Reflect;

use crate::content::Content;
use crate::output::Output;
use crate::world::World;
use crate::{frame, messages};

/// What the list of saved games shows of one, so that nobody has to read its world for that.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "SaveHeader")]
pub struct Header {
    /// What the player calls it. The automatic and the quick save have no name.
    pub name: String,
    /// The planet and the place, in the player's language.
    pub area: String,
    /// How long the game has been played, in seconds.
    pub played: u32,
    /// The portraits of the party, its leader first.
    pub portraits: Vec<ResRef>,
    /// The picture of the game that stands for a save without one of its own: that of the next loading screen.
    pub screen: Option<ResRef>,
    /// Whether the player used a cheat.
    pub has_cheated: bool,
    /// The name of the player's character.
    pub hero: String,
    /// When it was saved, by the clock on the player's wall: the seconds since 1970 began there. Whoever saves says so.
    pub saved: u64,
}

impl Header {
    /// What there is to show of a world. On the way to another module it is already about that one (K1 0x004b3110,
    /// 0x004b8300).
    pub fn of(world: &World, content: &Content, name: &str) -> Self {
        let next = world.destination.as_ref().map(|destination| destination.module);
        let area = match next {
            Some(module) => place(module, content),
            None => content
                .get::<Are>(ResId::new(world.area.name, ResType::ARE))
                .map(|area| content.words(&area.name, Gender::Male)),
        };
        let party = frame::view(world, content, &Output::default()).party;
        Self {
            name: name.to_owned(),
            area: content.code_page().decode(area.unwrap_or_default().as_bytes()),
            played: world.campaign.played(),
            portraits: party.iter().map(|member| member.portrait).filter(|name| !name.is_empty()).collect(),
            screen: next.and_then(|module| ResRef::new(&format!("load_{module}"))),
            has_cheated: world.campaign.has_cheated,
            hero: messages::hero(world, content),
            saved: 0,
        }
    }
}

/// Windows counts the time from the year 1601 in ten millionths of a second. That is this many seconds before 1970.
const EARLIER: u64 = 11_644_473_600;
const STEPS: u64 = 10_000_000;

/// The seconds since 1970 for a time of Windows.
pub(super) fn seconds(file_time: u64) -> u64 {
    (file_time / STEPS).saturating_sub(EARLIER)
}

/// The time of Windows for seconds since 1970.
pub(super) fn file_time(seconds: u64) -> u64 {
    seconds.saturating_add(EARLIER).saturating_mul(STEPS)
}

/// The name of a module in `modulesave.2da`.
fn place(module: ResRef, content: &Content) -> Option<ke_script::Text> {
    let table = content.table("modulesave")?;
    let number = table.int(table.row(module.as_str())?, table.column("areaname"))?;
    Some(content.text(u32::try_from(number).ok()?, Gender::Male))
}
