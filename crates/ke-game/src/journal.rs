//! The journal: how far each quest is, and what the player reads about it.

use std::cmp::Ordering;

use ke_formats::gff::Gender;
use ke_formats::{Game, Jrl, ResId, ResRef, ResType};
use ke_frame::{ObjectId, QuestList, QuestOrder, QuestView};
use ke_reflect::Reflect;
use ke_script::{Action, Text};

use crate::clock::Time;
use crate::content::Content;
use crate::growth;
use crate::messages;
use crate::party::summary::{self, News};
use crate::script::{Ctx, Table};
use crate::world::World;

/// What the campaign remembers of its quests.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Journal {
    /// The quests that go on.
    pub open: Page,
    /// The quests that are over.
    pub ended: Page,
    /// Quests that scripts name although the game has no words for them. The player never reads of them.
    pub nameless: Vec<Quest>,
    /// How many quests have begun.
    begun: u32,
}

/// One of the two lists of quests.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "JournalPage")]
pub struct Page {
    /// The order that the player wants.
    pub order: QuestOrder,
    /// The quests, in the order in which the player sees them.
    pub quests: Vec<Quest>,
}

/// A quest that has begun.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "QuestProgress")]
pub struct Quest {
    /// Its name for scripts, in small letters.
    pub tag: Text,
    /// How far it is.
    pub state: i32,
    /// The entry that the player reads: the last one that the game has words for.
    pub entry: Option<u32>,
    /// When it got there.
    pub since: Time,
    /// Whether the player hasn't read that yet.
    pub is_new: bool,
    /// Its place among all quests, in the order in which they began.
    pub number: u32,
}

impl Journal {
    /// How far a quest is. 0 when it hasn't begun (K1 0x005c58a0).
    pub fn state(&self, tag: &[u8]) -> i32 {
        self.quests().find(|quest| quest.is(tag)).map_or(0, |quest| quest.state)
    }

    /// All quests that have begun.
    pub fn quests(&self) -> impl Iterator<Item = &Quest> {
        self.open.quests.iter().chain(&self.ended.quests).chain(&self.nameless)
    }

    fn quests_mut(&mut self) -> impl Iterator<Item = &mut Quest> {
        self.open.quests.iter_mut().chain(&mut self.ended.quests).chain(&mut self.nameless)
    }

    /// Takes a quest out of the journal.
    fn take(&mut self, tag: &[u8]) -> Option<Quest> {
        [&mut self.open.quests, &mut self.ended.quests, &mut self.nameless].into_iter().find_map(|quests| {
            let place = quests.iter().position(|quest| quest.is(tag))?;
            Some(quests.remove(place))
        })
    }
}

impl Quest {
    /// Whether it has this name. Capital letters don't count.
    fn is(&self, tag: &[u8]) -> bool {
        self.tag.as_bytes().eq_ignore_ascii_case(tag)
    }

    /// What the game says about the entry that the player reads.
    fn read<'a>(&self, words: &'a ke_formats::Quest) -> Option<&'a ke_formats::QuestState> {
        words.states.iter().find(|state| Some(state.id) == self.entry)
    }
}

/// What the game has to say about a quest.
fn words<'a>(content: &'a Content, tag: &[u8]) -> Option<&'a ke_formats::Quest> {
    let journal: &Jrl = content.get(ResId::new(ResRef::new("global")?, ResType::JRL))?;
    journal
        .quests
        .iter()
        .find(|quest| !tag.is_empty() && content.encode(&quest.tag).as_bytes().eq_ignore_ascii_case(tag))
}

/// Brings a quest to a state, forward or back, and gives back the experience for that (K1 0x005c5a40, 0x005c5850).
///
/// When the game has no entry with this number, the player goes on reading the one before, and gets its experience again.
fn set(world: &mut World, content: &Content, tag: &Text, state: i32) -> i32 {
    let journal = &mut world.journal;
    let Some((words, entry)) = journal.write_down(content, tag, state, world.clock.now()) else { return 0 };
    let is_over = entry.is_some_and(|entry| entry.is_end);
    // The next time that the player opens the journal, it begins with what is new (K1 0x00645e00).
    for page in [&mut journal.open, &mut journal.ended] {
        page.order = QuestOrder::Received;
        page.sort(content);
    }
    const WRITTEN: u32 = 32_296;
    let name = content.code_page().decode(content.words(&words.name, Gender::Male).as_bytes());
    let written = messages::words(world, content, WRITTEN);
    world.messages.add(format!("{written} {name}"));
    summary::note_after_step(world, News::Journal);
    summary::note_after_step(world, if is_over { News::QuestDone } else { News::QuestChanged });
    entry.map_or(0, |entry| reward(content, words.plot, entry.experience_share))
}

impl Journal {
    /// Notes how far a quest is and since when, on the page where it belongs. Gives back what the game says about the quest
    /// and about where it is, unless it has no words for it.
    fn write_down<'a>(
        &mut self,
        content: &'a Content,
        tag: &Text,
        state: i32,
        since: Time,
    ) -> Option<(&'a ke_formats::Quest, Option<&'a ke_formats::QuestState>)> {
        let words = words(content, tag.as_bytes());
        if !self.quests().any(|quest| quest.is(tag.as_bytes())) {
            self.begun += 1;
            let tag = Text::new(&tag.as_bytes().to_ascii_lowercase());
            let quest = Quest { tag, state, entry: None, since, is_new: true, number: self.begun };
            let list = if words.is_some() { &mut self.open.quests } else { &mut self.nameless };
            list.push(quest);
        }
        let quest = self.quests_mut().find(|quest| quest.is(tag.as_bytes()))?;
        (quest.state, quest.since, quest.is_new) = (state, since, true);
        let words = words?;
        if let Some(entry) = words.states.iter().find(|entry| entry.id == state as u32) {
            quest.entry = Some(entry.id);
        }
        let entry = quest.read(words);
        let is_over = entry.is_some_and(|entry| entry.is_end);
        let is_filed = |page: &Page| page.quests.iter().any(|quest| quest.is(tag.as_bytes()));
        if !is_filed(if is_over { &self.ended } else { &self.open })
            && let Some(quest) = self.take(tag.as_bytes())
        {
            let page = if is_over { &mut self.ended } else { &mut self.open };
            page.quests.push(quest);
        }
        Some((words, entry))
    }

    /// The journal of a saved campaign: the tags of its quests in the order in which they began, how far each is, and since
    /// when. The player has read all of it (K1 0x00563430).
    pub(crate) fn from_save<'a>(
        content: &Content,
        order: QuestOrder,
        quests: impl IntoIterator<Item = (&'a Text, i32, Time)>,
    ) -> Self {
        let mut journal = Self::default();
        for (tag, state, since) in quests {
            journal.write_down(content, tag, state, since);
        }
        journal.quests_mut().for_each(|quest| quest.is_new = false);
        for page in [&mut journal.open, &mut journal.ended] {
            page.order = order;
            page.sort(content);
        }
        journal
    }
}

/// The part of a plot's experience that an entry brings, rounded to the nearest.
fn reward(content: &Content, plot: i32, share: f32) -> i32 {
    let find = || {
        let table = content.table("plot")?;
        table.int(usize::try_from(plot).ok()?, table.column("XP"))
    };
    (f64::from(find().unwrap_or(0)) * f64::from(share) + 0.5) as i64 as i32
}

impl Page {
    /// The quests as the journal shows them.
    pub(crate) fn view(&self, content: &Content) -> QuestList {
        let show = |quest: &Quest| {
            let words = words(content, quest.tag.as_bytes())?;
            let text = quest.read(words).map(|entry| content.phrase(&entry.text, Gender::Male));
            Some(QuestView {
                tag: quest.tag.to_string(),
                name: content.phrase(&words.name, Gender::Male),
                text: text.unwrap_or_default(),
                planet: u8::try_from(words.planet).ok(),
                is_new: quest.is_new,
            })
        };
        QuestList { order: self.order, quests: self.quests.iter().filter_map(show).collect() }
    }

    /// Puts the quests into their order. The original takes the next one out of the rest again and again and puts it in its
    /// place, which can turn round two that are equal (K1 0x00676530).
    fn sort(&mut self, content: &Content) {
        let order = self.order;
        for place in 0..self.quests.len() {
            let mut next = place;
            for other in place + 1..self.quests.len() {
                if compare(order, content, &self.quests[next], &self.quests[other]) == Ordering::Greater {
                    next = other;
                }
            }
            self.quests.swap(place, next);
        }
    }
}

/// Which of two quests comes first (K1 0x00675ed0, 0x00675f10, 0x00676050, 0x006760a0).
fn compare(order: QuestOrder, content: &Content, one: &Quest, other: &Quest) -> Ordering {
    let of = |quest: &Quest| words(content, quest.tag.as_bytes());
    let newest_first = other.since.cmp(&one.since);
    match order {
        QuestOrder::Received => newest_first,
        QuestOrder::Name => {
            let name =
                |quest: &Quest| of(quest).map(|words| content.words(&words.name, Gender::Male)).unwrap_or_default();
            name(one).as_bytes().cmp(name(other).as_bytes())
        }
        // 0 is the most important.
        QuestOrder::Priority => {
            let priority = |quest: &Quest| of(quest).map_or(0, |words| words.priority);
            priority(one).cmp(&priority(other)).then(newest_first)
        }
        QuestOrder::Planet => {
            let planet = |quest: &Quest| of(quest).map_or(0, |words| words.planet);
            planet(other).cmp(&planet(one)).then(newest_first)
        }
    }
}

/// Brings a quest to a state, if it isn't there or farther already, and gives the party the experience for it. Conversations
/// do this (K1 0x0059ef00).
pub fn advance(world: &mut World, content: &Content, tag: &Text, state: i32) {
    if !tag.as_bytes().is_empty() && world.journal.state(tag.as_bytes()) < state {
        let experience = set(world, content, tag, state);
        if experience != 0 {
            growth::distribute(world, content, experience);
            summary::note(world, News::Experience(experience));
        }
    }
}

/// The player wants the quests in another order (K1 0x00676bc0, 0x00676bf0).
pub(crate) fn sort(world: &mut World, content: &Content, ended: bool, order: QuestOrder) {
    let page = if ended { &mut world.journal.ended } else { &mut world.journal.open };
    page.order = order;
    page.sort(content);
}

/// The player has read the newest entry of a quest (K1 0x00645610).
pub(crate) fn mark_read(world: &mut World, tag: &str) {
    if let Some(quest) = world.journal.quests_mut().find(|quest| quest.is(tag.as_bytes())) {
        quest.is_new = false;
    }
}

pub(crate) fn register(table: &mut Table) {
    table.add(Action::AddJournalQuestEntry, add_journal_quest_entry);
    table.add(Action::RemoveJournalQuestEntry, |ctx: &mut Ctx<'_>, tag: Text| {
        drop(ctx.world.journal.take(tag.as_bytes()))
    });
    table.add(Action::GetJournalEntry, |ctx: &mut Ctx<'_>, tag: Text| ctx.world.journal.state(tag.as_bytes()));
    // Capital letters count here (K1 0x0053a680). The files of both games give no quest a number of its own.
    table.add(Action::GetJournalQuestExperience, |ctx: &mut Ctx<'_>, tag: Text| {
        let quest = words(ctx.content, tag.as_bytes());
        quest.filter(|quest| ctx.content.encode(&quest.tag) == tag).map_or(0, |quest| quest.experience as i32)
    });
    // Notes about the module instead of quests. No screen shows them (K1 0x004c7ed0).
    table.add(Action::AddJournalWorldEntry, |_: &mut Ctx<'_>, _: i32, _: Text, _: Text| ());
    table.add(Action::AddJournalWorldEntryStrref, |_: &mut Ctx<'_>, _: i32, _: i32| ());
    table.add(Action::DeleteJournalWorldAllEntries, |_: &mut Ctx<'_>| ());
    table.add(Action::DeleteJournalWorldEntry, |_: &mut Ctx<'_>, _: i32| ());
    table.add(Action::DeleteJournalWorldEntryStrref, |_: &mut Ctx<'_>, _: i32| ());
    // It only leaves a mark on creatures that nothing reads (K1 0x0054b1e0).
    table
        .add(Action::SetJournalQuestEntryPicture, |_: &mut Ctx<'_>, _: Text, _: ObjectId, _: i32, _: bool, _: bool| ());
}

/// K1 0x005483f0. A quest doesn't go back to an earlier state unless the script insists. K2 also tells the player of the
/// experience.
fn add_journal_quest_entry(ctx: &mut Ctx<'_>, tag: Text, state: i32, insists: bool) {
    let state = state.wrapping_abs();
    if !insists && ctx.world.journal.state(tag.as_bytes()) >= state {
        return;
    }
    let experience = set(ctx.world, ctx.content, &tag, state);
    growth::distribute(ctx.world, ctx.content, experience);
    if ctx.content.game() == Game::K2 && experience != 0 {
        summary::note(ctx.world, News::Experience(experience));
    }
}
