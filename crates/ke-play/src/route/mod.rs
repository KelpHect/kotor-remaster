//! Route files: what a person does in the game, line by line.
//!
//! `engine/tests/walk/STEPS.md` describes the lines. A file is read as a whole before anybody plays it, so a mistake in
//! the last line is found at once.

mod words;

use std::fmt;
use std::str::FromStr;

use ke_formats::ResRef;
use ke_math::Vec2;

use words::Words;

/// What a person does, in its order.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    /// The lines that say something. A route ends with the line `end` or with the file.
    pub lines: Vec<Line>,
}

/// A line of a route.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// Its number in the file, from 1.
    pub number: u32,
    /// Its text, without the comment.
    pub text: String,
    /// What it asks for.
    pub step: Step,
}

/// What a line asks for. Times are in seconds of the game.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Walk to a place.
    Goto {
        /// Where to.
        place: Place,
        /// How near is near enough, in metres.
        stop: Option<f32>,
        /// Go slowly.
        slowly: bool,
        /// Go on through a door that leads to another module.
        through: bool,
        /// How long it may take.
        timeout: f32,
    },
    /// Use a door, a thing or a mine that was noticed.
    Use {
        /// Its tag.
        tag: String,
        /// An item that must be in it.
        holding: Option<String>,
        /// Which of several with the tag: 0 is the nearest.
        nth: usize,
        /// Whether it may be gone, like a mine that somebody has stepped on.
        optional: bool,
        /// How long it may take.
        timeout: f32,
    },
    /// Talk to a creature.
    Talk {
        /// Its tag.
        tag: String,
        /// Attack it until it talks.
        attack: bool,
        /// It is fine when it is dead or an enemy by now.
        optional: bool,
        /// How long it may take.
        timeout: f32,
    },
    /// Open a door within reach, although nobody can point at it.
    OpenDoor {
        /// Its tag.
        tag: String,
        /// What has to come of it.
        result: DoorResult,
    },
    /// Pick the lock of a door within reach.
    Unlock {
        /// Its tag.
        tag: String,
    },
    /// Break a door or a box open.
    Bash {
        /// Its tag.
        tag: String,
        /// How long that may take, in seconds.
        timeout: f32,
    },
    /// Take everything out of the open container.
    Loot {
        /// Items that must be in it.
        wanted: Vec<String>,
        /// How long to wait until it is open.
        timeout: f32,
    },
    /// Put an item into the open container.
    Deposit {
        /// The item.
        item: String,
    },
    /// Close the container or the shop.
    CloseLoot,
    /// Buy or sell some of an item in the open shop.
    Trade {
        /// The item.
        item: String,
        /// How many of it.
        count: u32,
        /// Who gives the item away.
        deal: Deal,
    },
    /// Put on an item, or everything that fits without one.
    Equip {
        /// The item.
        item: Option<String>,
        /// Into the left hand.
        left: bool,
    },
    /// Take the levels that the experience allows, with the recommended choices.
    LevelUp {
        /// It is fine when there is none to take.
        optional: bool,
    },
    /// Control another member of the party.
    Leader {
        /// Its place among the companions. Without one it is the player's own character.
        companion: Option<i32>,
    },
    /// Let the others stay, or follow again.
    Solo(bool),
    /// Choose the companions on the screen for that.
    PartySelect {
        /// Their tags. Without any, those stay that are chosen already.
        companions: Vec<String>,
        /// How long to wait for the screen.
        timeout: f32,
    },
    /// Lead the conversation that goes on or starts next to its end.
    Dialogue {
        /// Which replies to choose.
        policy: Policy,
        /// It is fine when none starts.
        optional: bool,
        /// How long it may take.
        timeout: f32,
    },
    /// Lead every conversation that starts during later lines, or none any more.
    AutoDialogue(Option<Policy>),
    /// Fight until no enemy is near.
    Fight(Fight),
    /// Fight like this from now on, also when somebody attacks the party on the way.
    Style(Style),
    /// Use a Force power.
    Cast {
        /// Its number, or a part of its name.
        power: String,
        /// The tag of the target. Without one it is the caster.
        target: Option<String>,
    },
    /// Use an item.
    Item {
        /// The item.
        item: String,
        /// The tag of the target. Without one it is who uses it.
        target: Option<String>,
    },
    /// Heal the members of the party with what is in the inventory.
    Heal {
        /// Those that have at most this many percent of their hit points.
        below: f32,
    },
    /// Let time pass.
    Idle {
        /// How much.
        seconds: f32,
    },
    /// Wait until the party is in a module.
    Module {
        /// The module.
        name: ResRef,
        /// How long to wait.
        timeout: f32,
    },
    /// Check something.
    Expect {
        /// What.
        what: Expectation,
        /// How long to wait until it is so.
        timeout: f32,
    },
    /// Ride a race to its end.
    Race {
        /// The highest gear to use.
        highest_gear: i32,
        /// How long it may take.
        timeout: f32,
    },
    /// Shoot from the turret until the battle is over.
    Turret {
        /// How long it may take.
        timeout: f32,
    },
    /// Choose a planet on the map of the galaxy.
    Galaxy {
        /// The row in `planetary.2da`. Without one the planets are only listed.
        planet: Option<i32>,
        /// How long to wait for the map.
        timeout: f32,
    },
    /// Press a key.
    Key(String),
    /// Say something in the report.
    Note,
    /// List what is around.
    List {
        /// Only these types.
        kinds: Vec<String>,
        /// Only what is at most this far away.
        range: Option<f32>,
    },
    /// Tell the character, its powers, feats and items.
    Sheet,
    /// List the variables of the campaign that aren't 0.
    Globals {
        /// Only those with one of these in their names.
        words: Vec<String>,
    },
    /// Make an item. No player can do that.
    Give {
        /// The item.
        item: String,
        /// Put it on.
        equip: bool,
    },
    /// Become a Jedi. No player can do that by himself.
    Jedi {
        /// The row in `classes.2da`.
        class: i32,
    },
    /// Draw the weapons without an enemy, or put them away. No player can do that in the first game.
    Stance {
        /// Draw them.
        draw: bool,
    },
    /// Run a script on the member of the party that the player controls. No player can do that.
    Script {
        /// The script.
        name: ResRef,
    },
    /// Save the game and go on from the save, which must be the same world.
    Save,
}

/// Where to go.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// A point in the area.
    Point(Vec2),
    /// A waypoint, or something else with this tag.
    Tag(String),
}

/// A side of a trade.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deal {
    /// The party buys.
    Buy,
    /// The party sells.
    Sell,
}

/// What has to come of opening a door.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DoorResult {
    /// It opens, or it is locked and its script for that runs.
    Any,
    /// It opens.
    Opens,
    /// It stays locked and names this key.
    NeedsKey(String),
}

/// How to choose replies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Policy {
    /// The rule.
    pub choice: Choice,
    /// Hear every line to its end.
    pub patient: bool,
}

/// A rule for choosing replies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Choice {
    /// The first reply that wasn't said yet in this conversation, or the last one when all were.
    First,
    /// One position in the list, from 0, for every question. Afterwards like `First`.
    Index(Vec<usize>),
    /// The position for some entries. All others like `First`.
    Hints(Vec<Hint>),
}

/// The reply to one entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hint {
    /// The conversation.
    pub dialogue: String,
    /// The entry. Without one it is every other one of the conversation.
    pub entry: Option<u32>,
    pub reply: Pick,
}

/// Which reply to give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// The one at this position in the list that the player sees, from 0.
    Place(usize),
    /// The one with this number in the file, once and as soon as the player can say it. Of several such hints the first
    /// counts that fits.
    Reply(u32),
}

/// How to fight.
#[derive(Clone, Debug, PartialEq)]
pub struct Fight {
    /// Which enemies count, in metres from the nearest member of the party.
    pub range: f32,
    /// How many have to fall. Without a number it is one, unless the fight is optional.
    pub kills: Option<u32>,
    /// Heal members of the party that have at most this many percent of their hit points.
    pub heal: Option<f32>,
    /// Force powers to use in turn, by number or by a part of the name.
    pub powers: Vec<String>,
    /// Attack only creatures with these tags.
    pub targets: Vec<String>,
    /// Fight on, also while no enemy is there, until the party leaves the module.
    pub through: bool,
    /// It is fine when nobody is there to fight.
    pub optional: bool,
    /// How long it may take.
    pub timeout: f32,
}

/// What the player does in all fights whose line doesn't say it otherwise.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Style {
    /// Heal members of the party that have at most this many percent of their hit points.
    pub heal: Option<f32>,
    /// Force powers to use in turn.
    pub powers: Vec<String>,
}

/// What has to be true.
#[derive(Clone, Debug, PartialEq)]
pub enum Expectation {
    /// The party is in this module.
    Module(ResRef),
    /// This conversation goes on.
    Dialogue(String),
    /// A variable of the campaign. A switch counts as 0 or 1.
    Global(String, Comparison),
    /// The state of a quest in the journal.
    Journal(String, Comparison),
    /// How many of an item the party has.
    Item(String, Comparison),
    /// A switch of the first object with this tag.
    LocalBoolean(String, i32, bool),
    /// How many scripts ended with a fault so far, or were missing.
    ScriptFailures(Comparison),
    /// Somebody with this tag lives.
    Alive(Creatures),
    /// Everybody with this tag is dead.
    Dead(Creatures),
    /// Every object with this tag is of this type.
    Kind(String, String),
    /// An object with this tag is at most this many metres away.
    Near(String, f32),
    /// The mine with this tag within this distance was disarmed.
    Disarmed(String, f32),
    /// A companion with this tag is in the party.
    Party(String),
    /// The credits run.
    Credits,
}

/// Creatures to look at.
#[derive(Clone, Debug, PartialEq)]
pub struct Creatures {
    /// Their tag.
    pub tag: String,
    /// Only those at most this far away.
    pub range: Option<f32>,
    /// How many there have to be.
    pub count: Option<usize>,
}

/// A number and how another one has to compare to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    operator: Operator,
    number: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Operator {
    Equal,
    Different,
    Less,
    Greater,
    AtMost,
    AtLeast,
}

impl Comparison {
    /// Whether it holds for a value.
    pub fn holds(self, value: f32) -> bool {
        match self.operator {
            Operator::Equal => value == self.number,
            Operator::Different => value != self.number,
            Operator::Less => value < self.number,
            Operator::Greater => value > self.number,
            Operator::AtMost => value <= self.number,
            Operator::AtLeast => value >= self.number,
        }
    }
}

impl FromStr for Operator {
    type Err = ();

    fn from_str(word: &str) -> Result<Self, ()> {
        Ok(match word {
            "=" | "==" => Self::Equal,
            "!=" => Self::Different,
            "<" => Self::Less,
            ">" => Self::Greater,
            "<=" => Self::AtMost,
            ">=" => Self::AtLeast,
            _ => return Err(()),
        })
    }
}

impl FromStr for Place {
    type Err = ();

    /// Reads `x,y`, `x,y,z` or a tag. The height of a point follows from the floor.
    fn from_str(word: &str) -> Result<Self, ()> {
        let numbers: Result<Vec<f32>, _> = word.split(',').map(str::parse).collect();
        Ok(match numbers.as_deref() {
            Ok([x, y] | [x, y, _]) => Self::Point(Vec2::new(*x, *y)),
            _ => Self::Tag(word.to_owned()),
        })
    }
}

/// A line that can't be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RouteError {
    /// Its number, from 1.
    pub line: u32,
    /// What is wrong.
    pub problem: String,
}

impl fmt::Display for RouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.problem)
    }
}

impl std::error::Error for RouteError {}

impl Route {
    /// Reads a route file.
    ///
    /// # Errors
    ///
    /// Fails at the first line that makes no sense.
    pub fn read(text: &str) -> Result<Self, RouteError> {
        let mut lines = Vec::new();
        for (number, line) in (1..).zip(text.lines()) {
            let text = line.split('#').next().unwrap_or_default().trim();
            let mut words = text.split_whitespace();
            let Some(verb) = words.next() else { continue };
            if verb == "end" {
                break;
            }
            let step = step(verb, Words::new(words)).map_err(|problem| RouteError { line: number, problem })?;
            lines.push(Line { number, text: text.to_owned(), step });
        }
        Ok(Self { lines })
    }
}

/// Reads the words behind a verb.
fn step(verb: &str, mut words: Words<'_>) -> Result<Step, String> {
    let words = &mut words;
    let step = match verb {
        "goto" => Step::Goto {
            through: words.flag("through"),
            slowly: words.flag("walk"),
            stop: words.option("stop")?,
            timeout: words.option("timeout")?.unwrap_or(90.0),
            place: words.need("a tag or a point")?,
        },
        "use" => Step::Use {
            optional: words.flag("optional"),
            nth: words.option("nth")?.unwrap_or(0),
            timeout: words.option("timeout")?.unwrap_or(90.0),
            tag: words.need("a tag")?,
            holding: words.next().map(str::to_owned),
        },
        "talk" => Step::Talk {
            attack: words.flag("attack"),
            optional: words.flag("optional"),
            timeout: words.option("timeout")?.unwrap_or(90.0),
            tag: words.need("a tag")?,
        },
        "opendoor" => Step::OpenDoor {
            tag: words.need("a tag")?,
            result: match words.next() {
                None => DoorResult::Any,
                Some("must") => DoorResult::Opens,
                Some("locked") => DoorResult::NeedsKey(words.need("the name of a key")?),
                Some(other) => return Err(format!("`{other}` is neither `must` nor `locked`")),
            },
        },
        "unlock" => Step::Unlock { tag: words.need("a tag")? },
        "bash" => Step::Bash { timeout: words.option("timeout")?.unwrap_or(60.0), tag: words.need("a tag")? },
        "loot" => Step::Loot { timeout: words.option("timeout")?.unwrap_or(5.0), wanted: texts(words.rest()) },
        "deposit" => Step::Deposit { item: words.need("an item")? },
        "closeloot" => Step::CloseLoot,
        "buy" => trade(words, Deal::Buy)?,
        "sell" => trade(words, Deal::Sell)?,
        "equip" => Step::Equip {
            left: words.flag("left"),
            item: Some(words.need::<String>("an item or `all`")?).filter(|item| item != "all"),
        },
        "levelup" => Step::LevelUp { optional: words.flag("optional") },
        "leader" => Step::Leader {
            companion: if words.flag("player") { None } else { Some(words.need("`player` or a number")?) },
        },
        "solo" => Step::Solo(switch(words)?),
        "partyselect" => {
            Step::PartySelect { timeout: words.option("timeout")?.unwrap_or(30.0), companions: texts(words.rest()) }
        }
        "dialogue" => Step::Dialogue {
            optional: words.flag("optional"),
            timeout: words.option("timeout")?.unwrap_or(120.0),
            policy: policy(words)?,
        },
        "autodialogue" => Step::AutoDialogue(if words.flag("off") { None } else { Some(policy(words)?) }),
        "fight" => Step::Fight(Fight {
            through: words.flag("through"),
            optional: words.flag("optional"),
            range: words.option("range")?.unwrap_or(20.0),
            kills: words.option("kills")?,
            heal: words.option("heal")?,
            powers: list(words, "powers")?,
            targets: list(words, "targets")?,
            timeout: words.option("timeout")?.unwrap_or(180.0),
        }),
        "fights" => Step::Style(Style {
            heal: words.option("heal")?,
            powers: list(words, "powers")?,
        }),
        "cast" => Step::Cast { target: words.option("on")?, power: words.need("a power")? },
        "item" => Step::Item { target: words.option("on")?, item: words.need("an item")? },
        "heal" => Step::Heal { below: words.option("below")?.unwrap_or(50.0) },
        "idle" => Step::Idle { seconds: words.need("a number of seconds")? },
        "module" => {
            Step::Module { timeout: words.option("timeout")?.unwrap_or(60.0), name: resref(words, "a module")? }
        }
        "expect" => Step::Expect { timeout: words.option("timeout")?.unwrap_or(0.0), what: expectation(words)? },
        "race" => Step::Race {
            highest_gear: words.option("maxgear")?.unwrap_or(6),
            timeout: words.option("timeout")?.unwrap_or(900.0),
        },
        "turret" => Step::Turret { timeout: words.option("timeout")?.unwrap_or(180.0) },
        "galaxy" => Step::Galaxy {
            timeout: words.option("timeout")?.unwrap_or(30.0),
            planet: if words.flag("list") { None } else { Some(words.need("`list` or a planet's number")?) },
        },
        "key" => Step::Key(words.need("a key")?),
        "note" => {
            words.rest();
            Step::Note
        }
        "list" => Step::List { kinds: list(words, "kinds")?, range: words.option("range")? },
        "sheet" => Step::Sheet,
        "globals" => Step::Globals { words: texts(words.rest()) },
        "give" => Step::Give { equip: words.flag("equip"), item: words.need("an item")? },
        "jedi" => Step::Jedi {
            class: match words.next() {
                None | Some("guardian") => 3,
                Some("consular") => 4,
                Some("sentinel") => 5,
                Some(other) => return Err(format!("`{other}` is no class of Jedi")),
            },
        },
        "stance" => Step::Stance {
            draw: match words.next() {
                Some("draw") => true,
                Some("sheathe") => false,
                _ => return Err("`draw` or `sheathe` expected".to_owned()),
            },
        },
        "script" => Step::Script { name: resref(words, "a script")? },
        // The original has no names for files, so the one in the line only matters to the C++ engine.
        "save" => {
            words.rest();
            Step::Save
        }
        _ => return Err(format!("there is no verb `{verb}`")),
    };
    std::mem::replace(words, Words::new(std::iter::empty())).finish()?;
    Ok(step)
}

fn trade(words: &mut Words<'_>, deal: Deal) -> Result<Step, String> {
    let item = words.need("an item")?;
    let count = words.next().map_or(Ok(1), str::parse).map_err(|_| "a number of items expected".to_owned())?;
    Ok(Step::Trade { item, count, deal })
}

fn expectation(words: &mut Words<'_>) -> Result<Expectation, String> {
    let what: String = words.need("what to expect")?;
    Ok(match what.as_str() {
        "module" => Expectation::Module(resref(words, "a module")?),
        "dialogue" => Expectation::Dialogue(words.need("a conversation")?),
        "global" => Expectation::Global(words.need("a variable")?, comparison(words)?),
        "journal" => Expectation::Journal(words.need("a quest")?, comparison(words)?),
        "item" => Expectation::Item(words.need("an item")?, comparison(words)?),
        "localbool" => {
            let (tag, index) = (words.need("a tag")?, words.need("a number")?);
            let wanted = comparison(words)?;
            Expectation::LocalBoolean(tag, index, wanted.holds(1.0))
        }
        "scriptfailures" => Expectation::ScriptFailures(comparison(words)?),
        "alive" => Expectation::Alive(creatures(words)?),
        "dead" => Expectation::Dead(creatures(words)?),
        "kind" => Expectation::Kind(words.need("a tag")?, words.need("a type of objects")?),
        "near" => Expectation::Near(words.need("a tag")?, words.need("a number of metres")?),
        "disarmed" => {
            let range = words.option("range")?.unwrap_or(4.0);
            Expectation::Disarmed(words.need("a tag")?, range)
        }
        "party" => Expectation::Party(words.need("a tag")?),
        "credits" => Expectation::Credits,
        _ => return Err(format!("nobody knows how to expect `{what}`")),
    })
}

fn creatures(words: &mut Words<'_>) -> Result<Creatures, String> {
    Ok(Creatures { range: words.option("range")?, count: words.option("count")?, tag: words.need("a tag")? })
}

fn comparison(words: &mut Words<'_>) -> Result<Comparison, String> {
    Ok(Comparison { operator: words.need("one of = != < > <= >=")?, number: words.need("a number")? })
}

fn policy(words: &mut Words<'_>) -> Result<Policy, String> {
    let patient = words.flag("noskip");
    let kind = words.next().unwrap_or("first");
    let choice = match kind {
        "first" => Choice::First,
        "index" => {
            let numbers = words.rest();
            let numbers = numbers.iter().flat_map(|word| word.split(',')).filter(|number| !number.is_empty());
            let positions = numbers.map(|number| number.parse().map_err(|_| format!("`{number}` is no position")));
            Choice::Index(positions.collect::<Result<_, _>>()?)
        }
        "hint" => {
            let hints = words.rest();
            Choice::Hints(hints.iter().flat_map(|word| word.split(',')).map(hint).collect::<Result<_, _>>()?)
        }
        _ => return Err(format!("`{kind}` is no way to choose replies")),
    };
    Ok(Policy { choice, patient })
}

/// Reads `conversation:entry=position`, with `*` for every entry, and `r` before the number of a reply in the file.
fn hint(text: &str) -> Result<Hint, String> {
    let parse = || {
        let (dialogue, rest) = text.split_once(':')?;
        let (entry, reply) = rest.split_once('=')?;
        let entry = if entry == "*" { None } else { Some(entry.parse().ok()?) };
        let reply = match reply.strip_prefix('r') {
            Some(number) => Pick::Reply(number.parse().ok()?),
            None => Pick::Place(reply.parse().ok()?),
        };
        Some(Hint { dialogue: dialogue.to_ascii_lowercase(), entry, reply })
    };
    parse().ok_or_else(|| format!("`{text}` isn't of the form conversation:entry=position"))
}

fn switch(words: &mut Words<'_>) -> Result<bool, String> {
    match words.next() {
        Some("on") => Ok(true),
        Some("off") => Ok(false),
        _ => Err("`on` or `off` expected".to_owned()),
    }
}

fn resref(words: &mut Words<'_>, what: &str) -> Result<ResRef, String> {
    let name: String = words.need(what)?;
    ResRef::new(&name).ok_or_else(|| format!("`{name}` is too long for {what}"))
}

/// An option with several words that commas separate.
fn list(words: &mut Words<'_>, name: &str) -> Result<Vec<String>, String> {
    let value: Option<String> = words.option(name)?;
    Ok(value.iter().flat_map(|value| value.split(',')).filter(|word| !word.is_empty()).map(str::to_owned).collect())
}

fn texts(words: Vec<&str>) -> Vec<String> {
    words.into_iter().map(str::to_owned).collect()
}
