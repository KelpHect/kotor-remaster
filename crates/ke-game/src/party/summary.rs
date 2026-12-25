//! What the party has gained and lost since the player was last told.

use ke_frame::{Gains, SummaryView};
use ke_reflect::Reflect;
use ke_script::Action;

use crate::cinema;
use crate::clock::Time;
use crate::module::Stage;
use crate::script::{Ctx, Table};
use crate::world::World;

/// Something that the player is told about, together with everything else that happened until it is free to look.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "PartyNews")]
pub enum News {
    /// The journal has something new.
    Journal,
    /// Credits came in, or went when the number is negative.
    Credits(i32),
    /// The party got experience.
    Experience(i32),
    /// The party got experience for staying unseen.
    StealthExperience(i32),
    /// The player's character moved towards the light side, or towards the dark side when the number is negative.
    Alignment(i32),
    /// An item came in.
    ItemReceived,
    /// An item went.
    ItemLost,
    /// Somebody can take a level.
    LevelUp,
    /// K2: the companion with this number likes the player better.
    InfluenceGained(u8),
    /// K2: it likes the player less.
    InfluenceLost(u8),
    /// A quest goes on.
    QuestChanged,
    /// A quest is over.
    QuestDone,
}

/// What gathers until the player is free, and what it was told last.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Summary {
    /// What came together so far.
    gathered: Gains,
    /// What will be noted when the step is over.
    late: Vec<News>,
    /// How many of the next news are left out: `SuppressStatusSummaryEntry`.
    suppressed: i32,
    /// Since when the player has been free.
    free_since: Option<Time>,
    /// What the player was told last.
    shown: Gains,
    /// How often it was told something.
    times: u32,
}

impl Summary {
    /// What the player was told last.
    pub fn view(&self) -> SummaryView {
        SummaryView { number: self.times, gains: self.shown.clone() }
    }
}

/// Notes something that the player has to hear of (K1 0x0062eeb0).
pub fn note(world: &mut World, news: News) {
    let Summary { gathered, suppressed, .. } = &mut world.party.summary;
    if *suppressed > 0 {
        *suppressed -= 1;
        return;
    }
    match news {
        News::Journal => gathered.journal = true,
        News::Credits(amount) => {
            // K1 0x00624ab0.
            gathered.credits_both_ways |= gathered.credits.signum() * amount.signum() < 0;
            gathered.credits = gathered.credits.wrapping_add(amount);
        }
        News::Experience(amount) => gathered.experience = gathered.experience.wrapping_add(amount),
        News::StealthExperience(amount) => {
            gathered.stealth_experience = gathered.stealth_experience.wrapping_add(amount);
        }
        // Bytes, in both directions on their own (K1 0x00624a70).
        News::Alignment(shift) if shift > 0 => gathered.light = gathered.light.wrapping_add(shift as u8),
        News::Alignment(shift) => gathered.dark = gathered.dark.wrapping_sub(shift as u8),
        News::ItemReceived => gathered.item_received = true,
        News::ItemLost => gathered.item_lost = true,
        News::LevelUp => gathered.level_up = true,
        News::InfluenceGained(companion) => add(&mut gathered.influence_gained, companion),
        News::InfluenceLost(companion) => add(&mut gathered.influence_lost, companion),
        News::QuestChanged => gathered.quest_changed = true,
        News::QuestDone => gathered.quest_done = true,
    }
}

fn add(companions: &mut Vec<u8>, companion: u8) {
    if let Err(place) = companions.binary_search(&companion) {
        companions.insert(place, companion);
    }
}

/// Notes something that the original's screens hear of from its rules, which is after the scripts of this step.
pub(crate) fn note_after_step(world: &mut World, news: News) {
    world.party.summary.late.push(news);
}

/// Tells the player what came together, once it has been free for a quarter of a second: nobody talks, and no color covers
/// the picture (K1 0x0062ef90, 0x00602eb0).
pub(crate) fn tell(world: &mut World) {
    const PATIENCE: u64 = 250;
    for news in std::mem::take(&mut world.party.summary.late) {
        note(world, news);
    }
    let now = world.clock.now();
    let is_busy = world.dialogue.is_active() || cinema::fade_view(world).is_some();
    let is_free = world.module.stage == Stage::Open && !is_busy;
    let summary = &mut world.party.summary;
    if !is_free || summary.gathered == Gains::default() {
        summary.free_since = None;
        return;
    }
    if now.since(*summary.free_since.get_or_insert(now)) >= PATIENCE {
        summary.shown = std::mem::take(&mut summary.gathered);
        (summary.free_since, summary.times) = (None, summary.times.wrapping_add(1));
    }
}

pub(crate) fn register(table: &mut Table) {
    // It isn't added to what was asked for before (K1 0x0062f0c0).
    table.add(Action::SuppressStatusSummaryEntry, |ctx: &mut Ctx<'_>, entries: i32| {
        if entries >= 0 {
            ctx.world.party.summary.suppressed = entries;
        }
    });
}
