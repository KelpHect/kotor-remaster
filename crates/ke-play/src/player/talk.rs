//! Conversations: the player calls somebody to talk, and chooses replies by a rule.

use std::collections::BTreeSet;

use ke_formats::ResRef;
use ke_frame::{Command, ObjectId, PlayerAction};
use ke_game::dialogue::Talk;
use ke_game::object::Object;

use super::walk::{Approach, Help, hindrance};
use super::{Hands, Progress, Sight, Work, fight, seconds};
use crate::route::{Choice, Pick, Policy};

/// Answers in conversations by a rule.
#[derive(Debug)]
pub(super) struct Answers {
    policy: Policy,
    /// How many of the places of `Choice::Index` are used up.
    used: usize,
    /// What the player has seen of the conversation that runs.
    seen: Option<Seen>,
}

#[derive(Debug)]
struct Seen {
    file: ResRef,
    /// The line, and how many replies there are to it.
    line: (u32, usize),
    /// For how many steps it has been the same.
    steps: u32,
    /// The replies that were given.
    said: BTreeSet<u32>,
    answers: u32,
}

impl Answers {
    pub(super) fn new(policy: Policy) -> Self {
        Self { policy, used: 0, seen: None }
    }

    /// Does what is to do in the conversation that runs. An error says that it doesn't get on.
    pub(super) fn go_on(&mut self, talk: Option<&Talk>, hands: &mut Hands) -> Result<(), String> {
        /// How long a line may take, in seconds, and how many answers a conversation.
        const PATIENCE: f32 = 30.0;
        const ANSWERS: u32 = 300;
        let Some(talk) = talk else {
            self.seen = None;
            return Ok(());
        };
        let replies: Vec<(u32, bool)> = talk.replies().collect();
        let (file, line) = (talk.file(), (talk.entry(), replies.len()));
        let new = || Seen { file, line, steps: 0, said: BTreeSet::new(), answers: 0 };
        let seen = self.seen.take().filter(|seen| seen.file == file).unwrap_or_else(new);
        let seen = self.seen.insert(seen);
        seen.steps = if seen.line == line { seen.steps + 1 } else { 0 };
        seen.line = line;
        if seconds(seen.steps) > PATIENCE || seen.answers > ANSWERS {
            return Err(format!("{file} doesn't get on, entry {}", line.0));
        }
        if talk.is_paused() {
            return Ok(());
        }
        if replies.is_empty() {
            if !self.policy.patient {
                hands.give(Command::SkipLine);
            }
            return Ok(());
        }
        let can = |place: &usize| replies.get(*place).is_some_and(|(_, is_open)| *is_open);
        // A person says what is new, and then goes by the last reply, which leads out of most conversations.
        let is_new = |place: &usize| can(place) && !seen.said.contains(&replies[*place].0);
        let usual = || (0..replies.len()).find(is_new).or_else(|| (0..replies.len()).rfind(can));
        let place = |pick: Pick| match pick {
            Pick::Place(place) => Some(place).filter(can),
            Pick::Reply(number) => (0..replies.len()).find(|place| replies[*place].0 == number && is_new(place)),
        };
        let wanted = match &self.policy.choice {
            Choice::First => None,
            Choice::Index(places) => {
                self.used += 1;
                places.get(self.used - 1).copied().filter(can)
            }
            Choice::Hints(hints) => {
                let of = |entry: Option<u32>| {
                    hints
                        .iter()
                        .filter(move |hint| file.as_str().eq_ignore_ascii_case(&hint.dialogue) && hint.entry == entry)
                };
                of(Some(line.0)).chain(of(None)).find_map(|hint| place(hint.reply))
            }
        };
        if let Some(place) = wanted.or_else(usual) {
            seen.answers += 1;
            seen.said.insert(replies[place].0);
            ke_log::info!("{file} entry {} reply {}", line.0, replies[place].0);
            hands.give(Command::ChooseReply { index: place.try_into().unwrap_or(u8::MAX) });
        }
        Ok(())
    }
}

/// A line that lets a conversation run to its end.
#[derive(Debug)]
pub(super) struct Conversation {
    answers: Answers,
    is_optional: bool,
    timeout: f32,
    has_begun: bool,
}

impl Conversation {
    pub(super) fn new(policy: Policy, is_optional: bool, timeout: f32) -> Self {
        Self { answers: Answers::new(policy), is_optional, timeout, has_begun: false }
    }
}

impl Work for Conversation {
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
        let talk = sight.world.dialogue.talk();
        if talk.is_none() && self.has_begun {
            return Progress::Done(String::new());
        }
        self.has_begun |= talk.is_some();
        if elapsed >= self.timeout {
            return match talk {
                None if self.is_optional => Progress::Done("nobody talked".to_owned()),
                None => Progress::Failed("nobody talks".to_owned()),
                Some(talk) => Progress::Failed(format!("{} doesn't end, entry {}", talk.file(), talk.entry())),
            };
        }
        match self.answers.go_on(talk, hands) {
            Ok(()) => Progress::Going,
            Err(problem) => Progress::Failed(problem),
        }
    }
}

/// A line that lets the leader talk with somebody.
#[derive(Debug)]
pub(super) struct Calling {
    who: ObjectId,
    /// An enemy that only talks when it has had enough.
    attacks: bool,
    timeout: f32,
    /// When the player last pointed at them, in seconds since the line began.
    asked: Option<f32>,
    /// Since when nobody has done anything.
    done: Option<f32>,
    approach: Approach,
}

/// The creatures with this tag that live.
fn living<'a>(tag: &str, sight: Sight<'a>) -> impl Iterator<Item = &'a Object> {
    let world = sight.world;
    let all = world.objects.by_tag(tag.as_bytes()).iter().filter_map(|id| world.objects.get(*id));
    all.filter(|object| object.creature().is_some() && !world.is_dead(object.id()))
}

/// Whether somebody with this tag lives who is no enemy.
pub(super) fn can_be_called(tag: &str, sight: Sight<'_>) -> bool {
    living(tag, sight).any(|creature| !fight::is_enemy(sight, creature))
}

impl Calling {
    /// The nearest creature with this tag that lives.
    pub(super) fn new(tag: &str, attacks: bool, timeout: f32, sight: Sight<'_>) -> Result<Self, String> {
        let distance = |object: &Object| (object.position() - sight.place()).truncate().length();
        let nearest = living(tag, sight).min_by(|a, b| distance(a).total_cmp(&distance(b)));
        let who = nearest.ok_or_else(|| format!("nobody with the tag {tag} is here and lives"))?.id();
        Ok(Self { who, attacks, timeout, asked: None, done: None, approach: Approach::new(1.5) })
    }
}

impl Work for Calling {
    fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
        /// How long a script may take to answer, and after which time the player attacks again, in seconds.
        const ANSWER: f32 = 2.0;
        const AGAIN: f32 = 3.0;
        let world = sight.world;
        if let Some(talk) = world.dialogue.talk() {
            return Progress::Done(talk.file().to_string());
        }
        let Some(who) = world.objects.get(self.who) else { return Progress::Failed("nobody is there".to_owned()) };
        if elapsed >= self.timeout {
            let why = hindrance(sight).unwrap_or_else(|| "it takes too long".to_owned());
            return Progress::Failed(why);
        }
        let is_enemy = fight::is_enemy(sight, who);
        if self.asked.is_some() && !is_enemy {
            // The leader runs up to the other one before they talk.
            match self.approach.go_on(self.who, sight, hands, elapsed) {
                Help::Nothing => {}
                Help::Steers => return Progress::Going,
                Help::Done => {
                    (self.asked, self.done) = (None, None);
                    return Progress::Going;
                }
            }
        }
        if self.asked.is_some() && world.dialogue.is_active() {
            return Progress::Going;
        }
        if hindrance(sight).is_some() {
            (self.asked, self.done) = (None, None);
            return Progress::Going;
        }
        if is_enemy && !self.attacks {
            return Progress::Failed("it is an enemy".to_owned());
        }
        let action = if is_enemy { PlayerAction::Attack } else { PlayerAction::Talk };
        let Some(asked) = self.asked.filter(|asked| !is_enemy || elapsed - asked < AGAIN) else {
            self.asked = Some(elapsed);
            hands.give(Command::Act { action, target: self.who });
            return Progress::Going;
        };
        let is_busy = world.objects.get(sight.leader()).is_some_and(|leader| !leader.tasks.is_empty());
        if is_enemy || is_busy || elapsed - asked < 0.1 {
            self.done = None;
            return Progress::Going;
        }
        if elapsed - *self.done.get_or_insert(elapsed) < ANSWER {
            return Progress::Going;
        }
        let distance = (who.position() - sight.place()).truncate().length();
        Progress::Failed(format!("no conversation begins, {distance:.1} m away"))
    }
}
