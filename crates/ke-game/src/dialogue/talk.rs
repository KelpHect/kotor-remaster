//! A conversation that runs: which line comes next and when, the replies, and the end.
//!
//! Within a step it goes on as far as nothing holds it up (K1 0x004cd580). A line runs its scripts at once and then stays
//! for its time. A reply without words is taken by itself; otherwise the player chooses.

use std::collections::{BTreeMap, VecDeque};

use ke_formats::dlg::{Dlg, DlgAction, DlgCondition, DlgLink, DlgNode};
use ke_formats::{Game, ResRef};
use ke_frame::{ComputerView, ConversationView, MusicChange, ObjectId, ReplyView, SoundEvent};
use ke_reflect::Reflect;
use ke_rules::Skill;
use ke_script::Text;

use super::camera::{self, Framing};
use super::line::{self, Pace, TAKES, Voice, Walk, waits};
use super::stage::{self, Stage};
use super::{file, named, speech, words};
use crate::animation;
use crate::cinema::{self, Fade};
use crate::clock::Time;
use crate::content::Content;
use crate::faction::{self, reputation};
use crate::growth;
use crate::journal;
use crate::object::{Hook, ObjectType, by_rules};
use crate::party::stealth;
use crate::script::Ctx;
use crate::task;
use crate::world::World;

/// A conversation that runs.
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Talk {
    /// Its file.
    file: ResRef,
    /// Whose conversation it is. Its scripts run on this object.
    owner: ObjectId,
    /// Who speaks for the player.
    partner: ObjectId,
    /// Who is meant by the tags of its lines. A tag keeps its object to the end, also when there was none
    /// (K1 0x0059fc30).
    speakers: Vec<(Text, ObjectId)>,
    /// Those of them who have begun to fight, until they speak again.
    absent: Vec<ObjectId>,
    /// The line that is spoken, or was last: its place among the entries.
    entry: u32,
    /// Its words.
    line: Text,
    /// What the next lines say instead of their own words, because this one was cut into pieces.
    pieces: VecDeque<Text>,
    /// The recording that is heard. A line without one lets that of the line before go on.
    voice: Option<Recording>,
    /// Who speaks to whom, and what everybody does meanwhile.
    pub(super) stage: Stage,
    /// What the picture shows.
    pub(super) framing: Framing,
    /// The colour that comes over the picture or leaves it, but doesn't hide the words.
    fade: Option<Fade>,
    /// What comes when nothing holds it up any more.
    next: Option<Next>,
    /// Nothing comes before this moment.
    until: Time,
    /// What else has to be over: bits of `WaitFlags`.
    waits: u32,
    /// The picture has just changed, and nobody has asked about the voice since. The first one to ask is always told that it
    /// is still heard (K1 0x005f2d00).
    is_fresh: bool,
    /// A script holds it up.
    is_paused: bool,
    /// The player doesn't want to hear the rest of the line.
    is_skipped: bool,
    /// The replies that the player can see.
    offers: Vec<Offer>,
    /// The one that the player has chosen in this step.
    choice: Option<u8>,
    /// Since when it waits for somebody who plays a part in the next line and isn't there.
    missed: Option<Time>,
    /// Chooses among the recordings of aliens, and which one each line got.
    takes: (Walk, BTreeMap<u32, u8>),
    /// It has come to an end that its author meant.
    is_complete: bool,
    /// The scripts for such an end have run.
    is_closed: bool,
    /// A reply was given after which nothing comes.
    is_answered: bool,
    /// It is over, and the next step takes it away.
    is_over: bool,
}

/// A recording that is heard.
#[derive(Clone, Copy, Debug, PartialEq, Reflect)]
#[reflect(name = "DialogueRecording")]
struct Recording {
    name: ResRef,
    /// The step in which it started.
    since: u64,
    /// When it is over.
    end: Time,
}

/// What a conversation does next.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
#[reflect(name = "DialogueNext")]
enum Next {
    /// Speak this entry.
    Entry(u32),
    /// Look at the replies to the last one.
    Replies,
}

/// A reply that the player sees.
#[derive(Clone, Debug, PartialEq, Reflect)]
#[reflect(name = "DialogueOffer")]
struct Offer {
    /// The way to it, among those that lead on from the entry.
    link: u32,
    /// Its place among the replies of the file.
    reply: u32,
    /// Its words.
    text: Text,
    /// Whether the player can choose it.
    is_open: bool,
}

/// Who gives a reply.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Taken {
    /// Nobody, because it has no words.
    ByItself,
    ByPlayer,
}

/// How far a line got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Spoken {
    Yes,
    /// Somebody isn't there yet.
    Later,
    /// Nobody can say it.
    Never,
}

/// How many lines may follow each other within a step. None of the games' conversations comes near it, but one that leads
/// back to its start without any delay would never end.
const LIMIT: usize = 1000;

impl Talk {
    fn new(file: ResRef, owner: ObjectId, partner: ObjectId, stage: Stage, game: Game) -> Self {
        Self {
            file,
            owner,
            partner,
            speakers: Vec::new(),
            absent: Vec::new(),
            entry: 0,
            line: Text::default(),
            pieces: VecDeque::new(),
            voice: None,
            stage,
            framing: Framing::new(game, file),
            fade: None,
            next: None,
            until: Time::default(),
            waits: 0,
            is_fresh: false,
            is_paused: false,
            is_skipped: false,
            offers: Vec::new(),
            choice: None,
            missed: None,
            takes: (Walk::new(game, file), BTreeMap::new()),
            is_complete: false,
            is_closed: false,
            is_answered: false,
            is_over: false,
        }
    }

    /// Its file.
    pub fn file(&self) -> ResRef {
        self.file
    }

    /// Whose conversation it is.
    pub fn owner(&self) -> ObjectId {
        self.owner
    }

    /// Who speaks for the player.
    pub fn partner(&self) -> ObjectId {
        self.partner
    }

    /// The line that is spoken, or was last: its place among the entries of the file.
    pub fn entry(&self) -> u32 {
        self.entry
    }

    /// Whether a script holds it up.
    pub fn is_paused(&self) -> bool {
        self.is_paused
    }

    /// The replies that the player sees, from the first to the last: the place of each among the replies of the file, and
    /// whether the player can choose it. None while a line is spoken.
    pub fn replies(&self) -> impl Iterator<Item = (u32, bool)> {
        self.offers.iter().map(|offer| (offer.reply, offer.is_open))
    }

    /// Whether an object takes part.
    pub fn has_part(&self, id: ObjectId) -> bool {
        let speaks = || self.speakers.iter().any(|(_, other)| *other == id) && !self.absent.contains(&id);
        id.is_valid() && (id == self.owner || id == self.partner || speaks())
    }

    /// Whether the player sees it. Before the first line there is nothing to see.
    pub(super) fn is_shown(&self) -> bool {
        !self.is_over && self.stage.speaker.is_valid()
    }

    pub(super) fn prolong_voice(&mut self, millis: u32) {
        if let Some(voice) = &mut self.voice {
            voice.end = voice.end + u64::from(millis);
        }
    }

    /// Who speaks, the name of the recording that is heard, and the step in which it started.
    pub(super) fn speech(&self, now: Time) -> Option<(ObjectId, ResRef, u64)> {
        let voice = self.voice.filter(|voice| now < voice.end)?;
        Some((self.stage.speaker, voice.name, voice.since))
    }

    /// Whether the voice of the line is heard, as far as the original knows.
    fn hears_voice(&mut self, now: Time) -> bool {
        std::mem::take(&mut self.is_fresh) || self.voice.is_some_and(|voice| now < voice.end)
    }
}

/// The conversation that runs. Its scripts can end it, so everybody who has run one looks again.
fn talk<'a>(ctx: &'a mut Ctx<'_>) -> Option<&'a mut Talk> {
    ctx.world.dialogue.talk.as_mut()
}

/// Begins a conversation (K1 0x004cf490, K2 0x00545760). Gives back whether one runs then.
pub(super) fn begin(ctx: &mut Ctx<'_>, owner: ObjectId, partner: ObjectId, name: &Text) -> bool {
    if let Some(talk) = talk(ctx).filter(|talk| talk.owner == owner) {
        // Whoever talks already goes on with that.
        if talk.is_over {
            super::set_idle(ctx.world);
        }
        return true;
    }
    let Some(object) = ctx.world.objects.get(owner) else { return false };
    let name = if name.is_empty() { Some(object.talker.conversation) } else { ResRef::from_bytes(name.as_bytes()) };
    let Some(name) = name.filter(|name| !name.is_empty()) else { return false };
    let Some(file) = file(ctx.content, name) else {
        ctx.output.missing(name);
        return false;
    };
    ctx.world.dialogue.active = true;
    // Among people nobody of the party hides any longer (K1 0x005a2ae0).
    if file.kind != 1 && !ctx.world.dialogue.keeps_hiding {
        stealth::end_all(ctx.world);
    }
    for id in [partner, owner] {
        join(ctx.world, id);
    }
    let stage = Stage::new(ctx.world, ctx.content, owner, partner, file);
    for (actor, model) in &stage.stunts {
        animation::lend_clips(ctx.world, *actor, *model);
    }
    ctx.world.dialogue.talk = Some(Talk::new(name, owner, partner, stage, ctx.content.game()));
    let entry = first_entry(ctx, file);
    match (entry, talk(ctx)) {
        (Some(entry), Some(talk)) => {
            talk.next = Some(Next::Entry(entry));
            ctx.output.sounds.push(SoundEvent::Conversation(true));
            if !file.ambient_track.is_empty() {
                ctx.output.sounds.push(SoundEvent::Music(MusicChange::Conversation(Some(file.ambient_track))));
            }
            go_on(ctx, file);
        }
        _ => finish(ctx, file),
    }
    // Nobody could say the first line.
    let fails = talk(ctx).is_none_or(|talk| talk.is_over && !talk.stage.speaker.is_valid());
    if fails {
        super::set_idle(ctx.world);
    }
    !fails
}

/// The player's character stops what it does when it takes part in a conversation (K1 0x004f8770).
fn join(world: &mut World, id: ObjectId) {
    if id == world.party.player {
        task::clear(world, id);
    }
}

/// Brings the conversation forward by a step (K1 0x004cd580, 0x00602eb0).
pub(crate) fn update(ctx: &mut Ctx<'_>) {
    speech::update(ctx.world);
    let Some(name) = talk(ctx).map(|talk| {
        talk.fade.iter_mut().for_each(|fade| fade.advance(cinema::STEP));
        talk.file
    }) else {
        return;
    };
    let Some(file) = file(ctx.content, name) else { return };
    calm_enemies(ctx);
    if talk(ctx).is_some_and(|talk| talk.is_over) {
        end_again(ctx, file);
    } else {
        go_on(ctx, file);
    }
    if talk(ctx).is_some_and(|talk| talk.is_over) {
        return dismiss(ctx);
    }
    // What the player chooses comes behind everything else.
    if let Some(choice) = talk(ctx).and_then(|talk| talk.choice.take()) {
        choose(ctx, file, choice);
    }
}

/// When the player gives the last reply, the original looks at the conversation once more before it takes it away. It sees
/// one that nothing comes after, and runs the script for a conversation that was broken off, too. That is the same one as
/// for a good end in all files of the games, so it runs twice (K1 0x004cd580, K2 0x005467b0).
fn end_again(ctx: &mut Ctx<'_>, file: &Dlg) {
    let now = ctx.world.clock.now();
    is_held(ctx, file);
    if let Some(talk) = talk(ctx).filter(|talk| talk.is_answered && !talk.is_paused)
        && !talk.hears_voice(now)
    {
        finish(ctx, file);
    }
}

/// Lets everything happen that nothing holds up.
fn go_on(ctx: &mut Ctx<'_>, file: &Dlg) {
    for _ in 0..LIMIT {
        if is_held(ctx, file) {
            return;
        }
        let Some(talk) = talk(ctx) else { return };
        let Some(next) = talk.next.take() else { return };
        talk.is_skipped = false;
        match next {
            Next::Entry(entry) => match speak(ctx, file, entry) {
                Spoken::Yes => {}
                Spoken::Later => return,
                Spoken::Never => finish(ctx, file),
            },
            Next::Replies => offer(ctx, file),
        }
    }
    ke_log::error!("the conversation goes round without a pause, so it ends here");
    finish(ctx, file);
}

/// Whether what comes next has to wait (K1 0x004cd2d0, K2 0x00545520).
fn is_held(ctx: &mut Ctx<'_>, file: &Dlg) -> bool {
    let (now, step) = (ctx.world.clock.now(), ctx.world.clock.step());
    let (opens, content) = (ctx.world.dialogue.opens, ctx.content);
    let is_k2 = content.game() == Game::K2;
    let acts = ctx
        .world
        .dialogue
        .talk
        .as_ref()
        .is_some_and(|talk| talk.waits & waits::ACTORS != 0 && talk.stage.is_acting(ctx.world, content));
    let Some(talk) = talk(ctx) else { return false };
    if talk.is_paused || now < opens {
        return true;
    }
    let is_busy = talk.waits & waits::VOICE != 0 && talk.hears_voice(now)
        || acts
        || talk.waits & waits::CAMERA != 0 && talk.framing.is_flying(content, step)
        || talk.waits & waits::FADE != 0 && talk.fade.is_some_and(|fade| !fade.is_over());
    let entry = file.entries.get(talk.entry as usize);
    if talk.is_skipped && can_skip(file, entry, is_k2) {
        talk.until = now;
        if talk.voice.take().is_some() {
            ctx.output.sounds.push(SoundEvent::Line(None));
        }
        return false;
    }
    is_busy || now < talk.until
}

/// Whether the player may go on before a line is over. Only K2 has lines that must be heard out.
fn can_skip(file: &Dlg, entry: Option<&DlgNode>, is_k2: bool) -> bool {
    file.skippable && !(is_k2 && entry.is_some_and(|entry| entry.unskippable))
}

/// The first line whose speaker is there and whose condition holds (K1 0x005a3640, K2 0x006c8110). One that nobody can
/// answer is only shown over the speaker's head, and no conversation begins.
fn first_entry(ctx: &mut Ctx<'_>, file: &Dlg) -> Option<u32> {
    let link = file.starts.iter().find(|link| leads_on(ctx, file, link))?;
    let entry = &file.entries[link.node];
    let reply = match entry.links.as_slice() {
        [] => None,
        [only] if file.replies[only.node].links.is_empty() => Some(&file.replies[only.node]),
        _ => return Some(link.node as u32),
    };
    // K2 also shows single lines of computers on their screens.
    if file.kind == 2 || file.kind == 1 && ctx.content.game() == Game::K2 {
        return Some(link.node as u32);
    }
    let owner = talk(ctx)?.owner;
    if speech::bark_line(ctx, file, entry, owner) {
        // The end comes before the scripts of the line, and only its owner hears of it.
        if let Some(talk) = talk(ctx) {
            (talk.is_complete, talk.is_closed) = (true, true);
        }
        ctx.run(file.on_end, owner);
        ctx.run_hook(owner, Hook::EndDialogue);
    }
    run_scripts(ctx, owner, entry);
    if let Some(reply) = reply {
        run_scripts(ctx, owner, reply);
    }
    None
}

/// Speaks a line (K1 0x005a4010, K2 0x006cc140).
fn speak(ctx: &mut Ctx<'_>, file: &Dlg, number: u32) -> Spoken {
    let Some(entry) = file.entries.get(number as usize) else { return Spoken::Never };
    let Some(speaker) = speaker(ctx, &entry.speaker) else { return Spoken::Never };
    let listener = listener(ctx, &entry.listener);
    if is_missing_somebody(ctx, entry) {
        if let Some(talk) = talk(ctx) {
            talk.next = Some(Next::Entry(number));
        }
        return Spoken::Later;
    }
    cinema::give_back_picture(ctx.world);
    let raw = ctx.content.words(&entry.text, words::gender(ctx.world));
    let line = words::fill(ctx.world, ctx.content, &raw);
    // K2 knows what the player reads, K1 only what the file says (K2 0x007358d0).
    let to_read = if ctx.content.game() == Game::K2 { words::trimmed(&line) } else { raw };
    let (now, step) = (ctx.world.clock.now(), ctx.world.clock.step());
    let content = ctx.content;
    let Some(talk) = talk(ctx) else { return Spoken::Never };
    let owner = talk.owner;
    let listener = listener.unwrap_or_else(|| talk.stage.usual_listener(speaker, talk.partner));
    let line = talk.pieces.pop_front().unwrap_or_else(|| {
        talk.pieces = words::pieces(&line);
        talk.pieces.pop_front().unwrap_or(line)
    });
    tell_story(ctx.world, content, entry);
    super::note(ctx.world, content, speaker, &line);
    if !ctx.world.dialogue.keeps_hiding {
        // Also at a computer (K1 0x005f3070).
        [speaker, listener].into_iter().for_each(|id| stealth::end(ctx.world, id));
    }
    stage::play(ctx.world, content, file, entry, [speaker, listener]);
    let Some(talk) = self::talk(ctx) else { return Spoken::Never };
    talk.fade = fade(entry);
    let view = talk.framing.view_of_entry(number, entry.camera.angle);
    show(ctx, file, entry, view, Moment::Line);
    let Some(talk) = self::talk(ctx) else { return Spoken::Never };
    let take = TAKES[talk.takes.0.next()];
    let take = *talk.takes.1.entry(number).or_insert(take);
    let name = line::voice_of(content, file, entry, take);
    let length = name.and_then(|name| content.voice_length(name));
    let voice = match (name, length) {
        (None, _) => Voice::None,
        (Some(_), None) => Voice::Missing,
        (Some(_), Some(_)) => Voice::Recorded,
    };
    let Pace { waits, millis } = line::pace_of_entry(file, entry, voice, &to_read);
    (talk.entry, talk.line, talk.waits, talk.until) = (number, line, waits, now + millis);
    talk.offers.clear();
    talk.missed = None;
    if let Some(name) = name {
        talk.voice = length.map(|length| Recording { name, since: step, end: now + u64::from(length) });
        ctx.output.sounds.push(SoundEvent::Line(Some(name)));
    }
    run_scripts(ctx, owner, entry);
    if let Some(talk) = self::talk(ctx).filter(|talk| talk.owner == owner && !talk.is_over) {
        talk.next = Some(Next::Replies);
    }
    Spoken::Yes
}

/// The quest and the plot that a line brings forward (K1 0x0059ef00, 0x0059f3c0).
fn tell_story(world: &mut World, content: &Content, line: &DlgNode) {
    journal::advance(world, content, &content.encode(&line.quest), line.quest_state as i32);
    if let Ok(plot) = usize::try_from(line.plot)
        && line.plot_experience > 0.0
    {
        growth::give_plot_experience(world, content, plot, (f64::from(line.plot_experience) * 100.0).ceil() as i32);
    }
}

/// The colour that a line lets come or go (K1 0x00631d80).
fn fade(line: &DlgNode) -> Option<Fade> {
    let fade = line.fade?;
    let make = if matches!(fade.kind, 1 | 4) { Fade::to } else { Fade::from };
    Some(make(fade.color, fade.delay, fade.length))
}

/// When a picture is chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Moment {
    /// Somebody begins to speak.
    Line,
    /// The player is asked.
    Question,
}

/// Changes the picture for a line, or for the replies by the first of them (K1 0x00631d80, 0x006340e0). A computer covers it,
/// unless its line wants to show the picture of a camera.
fn show(ctx: &mut Ctx<'_>, file: &Dlg, line: &DlgNode, view: u32, moment: Moment) {
    const COMPUTER: i32 = 1;
    /// The picture stays, and is still about the same two.
    const LAST: u32 = 5;
    const PLACE: u32 = 6;
    let (world, content, wanted) = (&mut *ctx.world, ctx.content, &line.camera);
    let is_k2 = content.game() == Game::K2;
    if file.kind == COMPUTER {
        // Without another wish it is the picture of a security camera (K1 0x0062c030, K2 0x007c6200).
        match wanted.video_effect.unwrap_or(0) {
            _ if view != PLACE || moment != Moment::Line => return cinema::see_clearly(world),
            row @ 0.. => cinema::see_through(world, row),
            _ if is_k2 => cinema::see_clearly(world),
            _ => {}
        }
        return camera::show_place(world, content, wanted.id);
    }
    if moment == Moment::Line && camera::fly(world, content, file, wanted) {
        return;
    }
    match wanted.video_effect {
        Some(row @ 0..) if is_k2 || view == PLACE => cinema::see_through(world, row),
        // K1 leaves the effect of the picture before.
        _ if !is_k2 && matches!(view, PLACE | LAST) => {}
        _ => cinema::see_clearly(world),
    }
    stage::look_away(world, view == LAST);
    if !file.is_animated_cutscene {
        stage::face(world, content);
    }
    match view {
        LAST => {}
        PLACE => camera::show_place(world, content, wanted.id),
        view => camera::show_people(world, content, file, view, wanted),
    }
    if let Some(talk) = talk(ctx) {
        talk.is_fresh = true;
    }
}

/// Whether a line has to wait because somebody who acts in it isn't there. It waits for a second and a half at most
/// (K1 0x005a13d0).
fn is_missing_somebody(ctx: &mut Ctx<'_>, line: &DlgNode) -> bool {
    let is_missing = |ctx: &Ctx<'_>, tag: &str| {
        let tag = ctx.content.encode(tag);
        let known = [&b"PLAYER"[..], b"OWNER", b"NPC1", b"NPC2"];
        let dialogue = &ctx.world.dialogue;
        let may_miss = known.contains(&tag.as_bytes())
            || dialogue.dispensable.iter().any(|other| other.as_bytes().eq_ignore_ascii_case(tag.as_bytes()));
        let owner = dialogue.talk.as_ref().and_then(|talk| ctx.world.objects.get(talk.owner));
        !may_miss && owner.is_some_and(|owner| named(ctx.world, owner, &tag, None).is_none())
    };
    if !line.animations.iter().any(|animation| is_missing(ctx, &animation.participant)) {
        return false;
    }
    let now = ctx.world.clock.now();
    talk(ctx).is_some_and(|talk| now.since(*talk.missed.get_or_insert(now)) < 1500)
}

/// Looks at the replies to the line (K1 0x005a3820, K2 0x006cd5b0). Those whose condition doesn't hold can still be shown,
/// after the others.
fn offer(ctx: &mut Ctx<'_>, file: &Dlg) {
    let Some(entry) = talk(ctx).and_then(|talk| file.entries.get(talk.entry as usize)) else { return };
    let gender = words::gender(ctx.world);
    let is_k2 = ctx.content.game() == Game::K2;
    let (mut open, mut shut) = (Vec::new(), Vec::new());
    let (mut has_words, mut has_none) = (false, false);
    for (link, number) in entry.links.iter().zip(0..) {
        let is_open = is_open(ctx, link);
        if is_open || link.shows_inactive {
            let words = ctx.content.words(&file.replies[link.node].text, gender);
            *(if words.is_empty() { &mut has_none } else { &mut has_words }) = true;
            let text = words::fill(ctx.world, ctx.content, &words);
            // K2 0x007cc5c0.
            let text = if is_k2 { words::trimmed(&text) } else { text };
            let list = if is_open { &mut open } else { &mut shut };
            list.push(Offer { link: number, reply: link.node as u32, text, is_open });
        }
    }
    let ends = match open.as_slice() {
        [] => shut.is_empty(),
        [only] => file.replies[only.reply as usize].links.is_empty(),
        _ => false,
    };
    let Some(talk) = talk(ctx) else { return };
    talk.is_complete |= ends;
    open.extend(shut.into_iter().rev());
    let first = open.first().map(|offer| &file.replies[offer.reply as usize]);
    let views = open.iter().map(|offer| (offer.reply, file.replies[offer.reply as usize].camera.angle));
    let view = if open.is_empty() { None } else { talk.framing.view_of_replies(views).first().copied() };
    match open.as_slice() {
        [] => finish(ctx, file),
        [only] if only.text.is_empty() => {
            let link = only.link;
            take(ctx, file, link, Taken::ByItself);
        }
        // Replies with and without words together are a mistake, and the original ends the conversation. A note of the
        // writers counts as words here (K1 0x005a1c00, K2 0x006cae20).
        _ if has_words && has_none => finish(ctx, file),
        _ => {
            talk.offers = open;
            talk.fade = None;
            stage::ask(ctx.world);
            if let (Some(first), Some(view)) = (first, view) {
                show(ctx, file, first, view, Moment::Question);
            }
        }
    }
}

/// The player chooses the reply with this place in the list. It is given at the end of the step.
pub(crate) fn answer(world: &mut World, index: u8) {
    if let Some(talk) = &mut world.dialogue.talk {
        talk.choice = Some(index);
    }
}

fn choose(ctx: &mut Ctx<'_>, file: &Dlg, choice: u8) {
    let Some(talk) = talk(ctx) else { return };
    let Some(offer) = talk.offers.get(usize::from(choice)).filter(|offer| offer.is_open) else { return };
    let (link, words, partner) = (offer.link, offer.text.clone(), talk.partner);
    talk.offers.clear();
    super::note(ctx.world, ctx.content, partner, &words);
    take(ctx, file, link, Taken::ByPlayer);
    go_on(ctx, file);
}

/// The player doesn't want to hear the rest of the line (K1 0x004b1f90).
pub(crate) fn skip(world: &mut World) {
    if let Some(talk) = world.dialogue.talk.as_mut().filter(|talk| talk.offers.is_empty()) {
        talk.is_skipped = true;
    }
}

/// Gives a reply and finds the line that follows (K1 0x005a03c0, K2 0x006ce710).
fn take(ctx: &mut Ctx<'_>, file: &Dlg, link: u32, taken: Taken) {
    let now = ctx.world.clock.now();
    let content = ctx.content;
    let Some(talk) = talk(ctx) else { return };
    let owner = talk.owner;
    let entry = file.entries.get(talk.entry as usize);
    let Some(reply) = entry.and_then(|entry| entry.links.get(link as usize)).map(|link| &file.replies[link.node])
    else {
        return finish(ctx, file);
    };
    tell_story(ctx.world, content, reply);
    let Some(talk) = self::talk(ctx) else { return };
    match taken {
        Taken::ByItself => {
            let voice = line::voice_of(content, file, reply, 1).map_or(Voice::None, |_| Voice::Recorded);
            let Pace { waits, millis } = line::pace_of_reply(file, reply, voice);
            (talk.waits, talk.until) = (waits, now + millis);
            talk.fade = fade(reply).or(talk.fade);
            stage::pass(ctx.world, content, reply);
        }
        // What the player chose isn't spoken, so the next line comes at once.
        Taken::ByPlayer if !file.is_animated_cutscene => stage::reply(ctx.world, content, reply),
        Taken::ByPlayer => {}
    }
    run_scripts(ctx, owner, reply);
    if self::talk(ctx).is_none_or(|talk| talk.owner != owner || talk.is_over) {
        return;
    }
    let next = reply.links.iter().find(|link| leads_on(ctx, file, link)).map(|link| link.node as u32);
    match (next, self::talk(ctx)) {
        (Some(next), Some(talk)) => talk.next = Some(Next::Entry(next)),
        (None, Some(talk)) => {
            (talk.is_complete, talk.is_answered) = (true, true);
            finish(ctx, file);
        }
        _ => {}
    }
}

/// Whether a way leads to a line that can be said: its speaker is there and its condition holds, looked at in this order.
fn leads_on(ctx: &mut Ctx<'_>, file: &Dlg, link: &DlgLink) -> bool {
    speaker(ctx, &file.entries[link.node].speaker).is_some() && is_open(ctx, link)
}

/// Whether the conditions of a way hold (K1 0x0059ec90, K2 0x006c8110). K2 runs both scripts, also when the first one has
/// decided.
fn is_open(ctx: &mut Ctx<'_>, link: &DlgLink) -> bool {
    let first = holds(ctx, &link.condition);
    if ctx.content.game() == Game::K1 {
        return first.unwrap_or(true);
    }
    match (first, holds(ctx, &link.second_condition)) {
        (Some(first), Some(second)) if link.is_either => first || second,
        (Some(first), Some(second)) => first && second,
        (first, second) => first.or(second).unwrap_or(true),
    }
}

/// What a condition says. `None` when there is none. A script that is missing or gives no number says no.
fn holds(ctx: &mut Ctx<'_>, condition: &DlgCondition) -> Option<bool> {
    let owner = talk(ctx)?.owner;
    if condition.action.script.is_empty() {
        return None;
    }
    hand_over(ctx, &condition.action);
    let answer = ctx.run(condition.action.script, owner);
    Some(answer.is_some_and(|answer| answer != 0) != condition.is_inverted)
}

/// Runs the scripts of a line or reply on the owner of the conversation (K1 0x0059ed70, K2 0x006c8070).
fn run_scripts(ctx: &mut Ctx<'_>, owner: ObjectId, line: &DlgNode) {
    hand_over(ctx, &line.script);
    ctx.run(line.script.script, owner);
    if ctx.content.game() == Game::K2 {
        hand_over(ctx, &line.second_script);
        ctx.run(line.second_script.script, owner);
    }
}

/// Gives the numbers and the text for a script to all scripts from now on (K2 0x006fd840). Nothing takes them back.
fn hand_over(ctx: &mut Ctx<'_>, action: &DlgAction) {
    if ctx.content.game() == Game::K2 {
        ctx.world.script_parameters.numbers = action.parameters;
        ctx.world.script_parameters.text = ctx.content.encode(&action.text);
    }
}

/// Who says a line: the owner of the conversation, or the object with this tag. `None` when that isn't there or is more
/// than a kilometre away (K1 0x0059fc30).
fn speaker(ctx: &mut Ctx<'_>, tag: &str) -> Option<ObjectId> {
    const RANGE: f32 = 1000.0;
    let talk = ctx.world.dialogue.talk.as_ref()?;
    let owner = ctx.world.objects.get(talk.owner)?;
    let tag = ctx.content.encode(tag);
    if tag.is_empty() || tag.as_bytes().eq_ignore_ascii_case(owner.tag().as_bytes()) {
        return Some(owner.id());
    }
    let place = owner.position();
    let known = talk.speakers.iter().find(|(known, _)| *known == tag).map(|(_, id)| *id);
    let id = known.unwrap_or_else(|| named(ctx.world, owner, &tag, Some(RANGE)).unwrap_or_default());
    let talk = self::talk(ctx)?;
    let comes_back = talk.absent.contains(&id);
    talk.absent.retain(|other| *other != id);
    if known.is_none() {
        talk.speakers.push((tag, id));
    }
    if known.is_none() || comes_back {
        join(ctx.world, id);
    }
    let speaker = ctx.world.objects.get(id)?;
    (speaker.position().distance_squared(place) <= RANGE * RANGE).then_some(id)
}

/// Whom a line is said to, when it says so.
fn listener(ctx: &mut Ctx<'_>, tag: &str) -> Option<ObjectId> {
    let is = |name: &str| tag.eq_ignore_ascii_case(name);
    match tag {
        "" => None,
        _ if is("OWNER") => talk(ctx).map(|talk| talk.owner),
        _ if is("PLAYER") => Some(ctx.world.party.player),
        _ => speaker(ctx, tag),
    }
}

/// Nobody who is an enemy of the player does anything while a conversation runs (K1 0x005a0940).
fn calm_enemies(ctx: &mut Ctx<'_>) {
    let World { objects, party, factions, .. } = &*ctx.world;
    let is_enemy = |id: &ObjectId| {
        let is_creature = objects.get(*id).is_some_and(|object| object.object_type() == ObjectType::Creature);
        is_creature && !party.contains(*id) && reputation(objects, party, factions, party.player, *id) <= faction::ENEMY
    };
    let enemies: Vec<ObjectId> = objects.placed().iter().copied().filter(is_enemy).collect();
    for enemy in enemies {
        task::clear(ctx.world, enemy);
    }
}

/// Holds up the conversation of the object that runs the script: `ActionPauseConversation`. It works at once, although its
/// name says something else (K1 0x0052d330).
pub(super) fn pause(ctx: &mut Ctx<'_>) {
    let caller = ctx.caller();
    let can = ctx.world.objects.get(caller).is_some_and(|object| object.commandable)
        && !crate::combat::is_out(ctx.world, caller);
    if let Some(talk) = talk(ctx).filter(|talk| talk.owner == caller && can) {
        talk.is_paused = true;
    }
}

/// Lets it go on (K1 0x0057b320).
pub(super) fn resume(world: &mut World, id: ObjectId) {
    if let Some(talk) = world.dialogue.talk.as_mut().filter(|talk| talk.owner == id) {
        talk.is_paused = false;
    }
}

/// Somebody no longer takes part (K1 0x004cb4f0, 0x004cd660). Without its owner or its partner the conversation is broken
/// off. Everybody else is there again with his next line.
pub(super) fn leave(ctx: &mut Ctx<'_>, id: ObjectId) {
    let content = ctx.content;
    let Some(talk) = talk(ctx) else { return };
    if id != talk.owner && id != talk.partner {
        if !talk.absent.contains(&id) {
            talk.absent.push(id);
        }
        return;
    }
    if let Some(file) = file(content, talk.file) {
        finish(ctx, file);
    }
    dismiss(ctx);
}

/// Runs the scripts for the end (K1 0x005a0a40, K2 0x006cf740): those for a good one, or the one for a conversation that is
/// broken off.
fn finish(ctx: &mut Ctx<'_>, file: &Dlg) {
    let Some(talk) = talk(ctx) else { return };
    let (owner, is_good) = (talk.owner, talk.is_complete && !talk.is_closed);
    talk.is_closed |= is_good;
    (talk.next, talk.is_over) = (None, true);
    if !is_good {
        ctx.run(file.on_abort, owner);
        return;
    }
    ctx.run(file.on_end, owner);
    // Everybody in the area hears of it, whoever took part. The scripts can change the list while it is gone through.
    let mut at = 0;
    while let Some(id) = ctx.world.objects.placed().get(at).copied() {
        at += 1;
        let kind = ctx.world.objects.get(id).map(|object| object.object_type());
        if matches!(kind, Some(ObjectType::Creature | ObjectType::Placeable)) {
            ctx.run_hook(id, Hook::EndDialogue);
            look_back(ctx.world, id);
        }
    }
}

/// Whoever noted which way it looked before the talk looks that way again, if it hasn't moved (K2 0x0058a500).
fn look_back(world: &mut World, id: ObjectId) {
    let Some(object) = world.objects.get_mut(id) else { return };
    if let Some((place, orientation)) = object.talker.stood.take()
        && place == object.position()
    {
        object.orientation = orientation;
    }
}

/// Takes the conversation away, and the player can act again (K1 0x005a27b0, 0x006332b0).
pub(super) fn dismiss(ctx: &mut Ctx<'_>) {
    let Some(talk) = ctx.world.dialogue.talk.take() else { return };
    ctx.world.dialogue.dispensable.clear();
    ctx.world.dialogue.leader_speaks = false;
    cinema::see_through(ctx.world, -1);
    super::give_back_lead(ctx);
    if talk.voice.is_some() {
        ctx.output.sounds.push(SoundEvent::Line(None));
    }
    if talk.stage.speaker.is_valid() {
        ctx.output.sounds.push(SoundEvent::Music(MusicChange::Conversation(None)));
        ctx.output.sounds.push(SoundEvent::Conversation(false));
        stage::clear(ctx.world, ctx.content, &talk.stage);
    }
    for (actor, _) in &talk.stage.stunts {
        animation::take_back_clips(ctx.world, ctx.content, *actor);
    }
    super::set_idle(ctx.world);
}

/// What a computer says about the leader of the party (K1 0x006a8240).
fn computer(world: &World, content: &Content, look: u8) -> ComputerView {
    let leader = world.party.leader();
    let skill = |skill| by_rules(world, content, leader, |leader| leader.skill(skill, None)).unwrap_or_default();
    let count = |tag: &str| {
        let items = world.objects.by_tag(tag.as_bytes()).iter().filter_map(|id| world.objects.get(*id)?.item());
        items.filter(|item| world.party.contains(item.holder)).map(|item| item.count).sum()
    };
    ComputerView {
        look,
        shows_camera: false,
        computer_skill: skill(Skill::ComputerUse),
        repair_skill: skill(Skill::Repair),
        spikes: count("k_computer_spike"),
        parts: count("k_repair_part"),
    }
}

/// What the screen of the conversation shows. Nothing before the first line.
pub(crate) fn view(world: &World, content: &Content) -> Option<ConversationView> {
    let talk = world.dialogue.talk.as_ref().filter(|talk| talk.is_shown())?;
    let file = file(content, talk.file)?;
    let entry = file.entries.get(talk.entry as usize)?;
    let replies = talk.offers.iter().map(|offer| ReplyView {
        number: offer.reply,
        text: content.decode(&offer.text),
        is_open: offer.is_open,
    });
    Some(ConversationView {
        file: talk.file,
        entry: talk.entry,
        speaker: talk.stage.speaker,
        listener: talk.stage.listener,
        line: content.decode(&talk.line),
        is_voiced: talk.voice.is_some(),
        is_spoken: talk.offers.is_empty(),
        is_paused: talk.is_paused,
        can_skip: can_skip(file, Some(entry), content.game() == Game::K2),
        replies: replies.collect(),
        computer: (file.kind == 1).then(|| ComputerView {
            shows_camera: talk.offers.is_empty() && entry.camera.angle == 6,
            ..computer(world, content, file.computer)
        }),
        fade: talk.fade.and_then(|fade| fade.view(None)),
    })
}
