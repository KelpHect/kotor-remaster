//! What the game tells the player in words: lines for the list in the menu, and remarks that stand in the place of a name
//! for a while.

use std::collections::VecDeque;

use ke_formats::Game;
use ke_formats::gff::Gender;
use ke_frame::{NoticeView, ObjectId};
use ke_reflect::Reflect;

use crate::clock::Time;
use crate::content::Content;
use crate::object::{Creature, Object};
use crate::world::World;

/// What the player was told.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Messages {
    lines: VecDeque<Line>,
    /// K2 has a list of its own for fights.
    fights: VecDeque<Line>,
    remarks: Vec<Remark>,
}

/// A line of the list.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "MessageLine")]
struct Line {
    text: String,
    is_warning: bool,
}

/// Words that the display shows instead of the name of an object.
#[derive(Clone, Debug, PartialEq, Reflect)]
struct Remark {
    object: ObjectId,
    text: String,
    until: Time,
}

/// How many lines a list keeps (K1 0x0062b5c0, K2 0x007be090, 0x007be1b0).
const LINES: usize = 64;

/// How long a remark is to be read, in milliseconds (K1 0x0063d2d0, K2 0x007f2200).
const REMARK: u64 = 5000;

/// A list as the menu shows it.
fn list(lines: &VecDeque<Line>) -> Vec<NoticeView> {
    lines.iter().map(|line| NoticeView { text: line.text.clone(), is_warning: line.is_warning }).collect()
}

/// Adds a line to a list. An empty one is left out.
fn push(lines: &mut VecDeque<Line>, line: Line) {
    if line.text.is_empty() {
        return;
    }
    if lines.len() == LINES {
        lines.pop_front();
    }
    lines.push_back(line);
}

impl Messages {
    /// The list of everything that isn't about fights. In K1 those are in it, too.
    pub fn view(&self) -> Vec<NoticeView> {
        list(&self.lines)
    }

    /// The list about fights that K2 has.
    pub fn fights(&self) -> Vec<NoticeView> {
        list(&self.fights)
    }

    /// The lists of a saved campaign.
    pub(crate) fn from_save(
        notices: impl IntoIterator<Item = NoticeView>,
        fights: impl IntoIterator<Item = NoticeView>,
    ) -> Self {
        let line = |NoticeView { text, is_warning }| Line { text, is_warning };
        let (lines, fights) = (notices.into_iter().map(line).collect(), fights.into_iter().map(line).collect());
        Self { lines, fights, remarks: Vec::new() }
    }

    /// What is to be read instead of the name of an object, if there is something.
    pub fn remark(&self, object: ObjectId) -> Option<&str> {
        self.remarks.iter().find(|remark| remark.object == object).map(|remark| remark.text.as_str())
    }

    /// Adds a line that isn't about a fight.
    pub(crate) fn add(&mut self, text: String) {
        push(&mut self.lines, Line { text, is_warning: false });
    }

    /// Adds a line about a fight. A warning stands out from the others.
    pub(crate) fn add_fight(&mut self, game: Game, text: String, is_warning: bool) {
        let lines = if game == Game::K2 { &mut self.fights } else { &mut self.lines };
        push(lines, Line { text, is_warning });
    }

    /// Takes away all remarks.
    pub(crate) fn forget_remarks(&mut self) {
        self.remarks.clear();
    }

    /// Takes away the remarks that have been there long enough.
    pub(crate) fn settle(&mut self, now: Time) {
        self.remarks.retain(|remark| now < remark.until);
    }
}

/// Tells the player what one of its creatures finds out, by the number of a text and the words for its tokens
/// `<CUSTOM0>`, `<CUSTOM1>` and so on. The player only hears it from the leader of the party (K1 0x004ede10).
pub(crate) fn tell(world: &mut World, content: &Content, creature: ObjectId, number: u32, tokens: &[&str]) {
    if world.party.leader() == creature {
        let text = fill(world, content, number, tokens);
        world.messages.add(text);
    }
}

/// A text of the game with the words for its tokens.
pub(crate) fn fill(world: &World, content: &Content, number: u32, tokens: &[&str]) -> String {
    let mut text = words(world, content, number);
    for (number, token) in tokens.iter().enumerate() {
        text = text.replace(&format!("<CUSTOM{number}>"), token);
    }
    text
}

/// Lets some words stand in the place of the name of an object.
pub(crate) fn remark(world: &mut World, object: ObjectId, text: String) {
    world.messages.remarks.retain(|remark| remark.object != object);
    world.messages.remarks.push(Remark { object, text, until: world.clock.now() + REMARK });
}

/// A text of the game in the words for the player.
pub(crate) fn words(world: &World, content: &Content, number: u32) -> String {
    content.code_page().decode(content.text(number, gender(world)).as_bytes())
}

/// What the player reads as the name of an object.
pub(crate) fn name(world: &World, content: &Content, object: &Object) -> String {
    content.code_page().decode(object.full_name(content, gender(world)).as_bytes())
}

/// The name of the character that the player made.
pub(crate) fn hero(world: &World, content: &Content) -> String {
    world.objects.get(world.party.player).map(|hero| name(world, content, hero)).unwrap_or_default()
}

/// Whether texts speak to the player as a woman or a man.
fn gender(world: &World) -> Gender {
    let player = world.objects.get(world.party.player).and_then(Object::creature);
    if player.is_some_and(Creature::is_female) { Gender::Female } else { Gender::Male }
}

/// A test of a skill that the player reads about.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Test {
    /// The number of the text that names what was tried.
    pub deed: u32,
    /// That of the name of the skill.
    pub skill: u32,
    /// What the die shows. Whoever doesn't fight gets a 20.
    pub roll: i32,
    /// The rank in the skill, with everything that adds to it.
    pub rank: i32,
    /// What it takes.
    pub difficulty: i32,
    /// How it ended.
    pub outcome: Outcome,
}

/// How a test of a skill ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// The roll was enough.
    Success,
    /// The roll wasn't enough, but another one may be.
    Failure,
    /// Not even a 20 was enough.
    TooHard,
    /// It can't be done with this skill at all.
    Impossible,
    /// It couldn't go wrong. Nothing stands in the place of the name then.
    Certain,
    /// The roll was so bad that something went wrong. Nothing stands in the place of the name either.
    Disaster,
}

/// Tells the player how a test of a skill went that a creature made with an object. With a lock or a mine the result stands
/// in the place of its name, too, except that an open lock speaks for itself (K1 0x00656d20, K2 0x0081d5e0).
pub(crate) fn tell_test(world: &mut World, content: &Content, creature: ObjectId, object: ObjectId, test: Test) {
    const LINE: u32 = 1408;
    const SUCCESS: u32 = 1392;
    const FAILURE: u32 = 1393;
    const TOO_HARD: u32 = 1519;
    const IMPOSSIBLE: u32 = 1370;
    /// The names under which a lock is picked, and a mine is disabled or taken along.
    const LOCK: u32 = 329;
    const MINES: [u32; 2] = [1529, 1531];
    let Some(tester) = world.objects.get(creature).filter(|_| world.party.leader() == creature) else { return };
    let Test { deed: number, skill, roll, rank, difficulty, outcome } = test;
    let [name, deed, skill] =
        [name(world, content, tester), words(world, content, number), words(world, content, skill)];
    if outcome != Outcome::Impossible {
        let is_good = matches!(outcome, Outcome::Success | Outcome::Certain);
        let result = words(world, content, if is_good { SUCCESS } else { FAILURE });
        let sign = if rank < 0 { "-" } else { "+" };
        let [total, roll, rank, difficulty] =
            [roll + rank, roll, rank.abs(), difficulty].map(|number| number.to_string());
        let tokens = [&name, &deed, &result, &total, &roll, sign, &skill, &rank, &difficulty];
        tell(world, content, creature, LINE, &tokens);
    }
    let result = match outcome {
        Outcome::Success if MINES.contains(&number) => SUCCESS,
        Outcome::Failure if number == LOCK || MINES.contains(&number) => FAILURE,
        Outcome::TooHard if number == LOCK || MINES.contains(&number) => TOO_HARD,
        Outcome::Impossible if number == LOCK => IMPOSSIBLE,
        _ => return,
    };
    let result = words(world, content, result);
    let whole = format!("{deed} *{result}*");
    // The place for the name isn't wide.
    remark(world, object, if whole.len() > 20 { format!("*{result}*") } else { whole });
}
