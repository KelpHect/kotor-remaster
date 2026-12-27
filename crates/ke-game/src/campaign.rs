use ke_formats::ResRef;
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::Action;

use crate::clock::Clock;
use crate::content::Content;
use crate::script::{Ctx, Table};
use crate::world::World;

/// What belongs to the whole campaign and to no family.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Campaign {
    /// Whether the party is in this module because a saved game was loaded, and not because it went there
    /// (K1 0x004af050).
    pub is_loaded: bool,
    /// Whether the campaign has gone on from a saved game, other than an automatic one. The original even remembers it when
    /// another campaign begins, until the program ends (K1 0x005edfc0, K2 0x00740c00).
    ///
    /// From then on every module has a time of its own. It begins at midnight of the first day, and stands still while the
    /// party is elsewhere (K1 0x004c9050, K2 0x005582f0).
    pub has_loaded: bool,
    /// Whether the player has ever used the developer's console.
    pub has_cheated: bool,
    /// The page of the menu that is open, by its place at the top of it.
    pub page: Option<u8>,
    /// How many steps it has lasted, also those in which the time of the game stood still.
    steps: u64,
    /// How many of them since it was saved or loaded.
    steps_since_save: u64,
}

impl Campaign {
    /// How long it has been played, in seconds.
    pub fn played(&self) -> u32 {
        u32::try_from(self.steps / Clock::STEPS_PER_SECOND).unwrap_or(u32::MAX)
    }

    /// Goes on from a saved game that was played for so many seconds.
    pub(crate) fn go_on(&mut self, played: u32, has_cheated: bool) {
        (self.steps, self.has_cheated) = (u64::from(played) * Clock::STEPS_PER_SECOND, has_cheated);
        self.steps_since_save = 0;
    }

    /// Counts a step.
    pub(crate) fn count_step(&mut self) {
        self.steps += 1;
        self.steps_since_save += 1;
    }

    /// Notes that the game is saved now, or was loaded.
    pub fn note_save(&mut self) {
        self.steps_since_save = 0;
    }
}

/// Whether the game saves itself now, while the party is on its way to [`World::destination`] (K1 0x004b5050).
///
/// `modulesave.2da` says it for the module where the party goes: always, never, or when the last save is more than a
/// quarter of an hour old. Then the player's option counts, but in the original only where the table says `yes`.
///
/// Such a save is made before the next module is opened. Loading it goes on with the journey.
pub fn saves_itself(world: &World, content: &Content, wants: bool) -> bool {
    /// K1 0x004b1ee0.
    const OLD: u64 = 15 * 60 * Clock::STEPS_PER_SECOND;
    let Some(destination) = &world.destination else { return false };
    let rule = content.table("modulesave").and_then(|table| {
        let row = table.row(destination.module.as_str())?;
        table.text(row, table.column("autosaveonenter"))
    });
    match rule.map(str::to_ascii_lowercase).as_deref() {
        None | Some("force") => true,
        Some("no") => false,
        Some(rule) => world.campaign.steps_since_save > OLD && (wants || rule != "yes"),
    }
}

/// Notes which page of the menu is open, and lets the scripts of the game know that it has opened (K1 0x0062c9b0) or that
/// there is another page (K1 0x0062cf10). Nobody hears that it closes.
pub(crate) fn show_page(ctx: &mut Ctx<'_>, page: Option<u8>) {
    let before = std::mem::replace(&mut ctx.world.campaign.page, page);
    if page.is_none() || page == before {
        return;
    }
    if before.is_none() {
        ctx.run(ResRef::new("k_sup_guiopen").unwrap_or_default(), ctx.world.module.object);
    }
    ctx.run(ResRef::new("k_pend_screenchg").unwrap_or_default(), ObjectId::INVALID);
}

pub(crate) fn register(table: &mut Table) {
    // K1 0x005464d0.
    table
        .add(Action::GetSubScreenID, |ctx: &mut Ctx<'_>| ctx.world.campaign.page.map_or(0, |page| i32::from(page) + 1));
    table.add(Action::GetLoadFromSaveGame, |ctx: &mut Ctx<'_>| ctx.world.campaign.is_loaded);
    // Whatever the player's options say (K1 0x00530660).
    table.add(Action::DoSinglePlayerAutoSave, |ctx: &mut Ctx<'_>| ctx.output.save = true);
}
