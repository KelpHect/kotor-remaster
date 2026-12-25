//! What is said without a conversation: lines in a bubble, and words that only scripts hear.

use ke_formats::dlg::{Dlg, DlgNode};
use ke_formats::{Game, ResRef};
use ke_frame::{Bark as Heard, BarkView, ObjectId, Sound, SoundEvent, SoundGroup};
use ke_reflect::Reflect;
use ke_script::Text;

use super::line::voice_of;
use super::{Call, named, words};
use crate::cinema;
use crate::clock::Time;
use crate::content::Content;
use crate::event::Signal;
use crate::object::Object;
use crate::script::Ctx;
use crate::world::World;

/// A line in the bubble. There is one, and the next line takes it (K1 0x006a9920, K2 0x008bdf50).
#[derive(Clone, Debug, PartialEq, Reflect)]
pub struct Bark {
    /// Who says it. Nobody, when a script only wants it to be read.
    speaker: ObjectId,
    line: Text,
    /// It is gone at this moment, when its voice is over or after the time that reading it takes.
    until: Time,
    /// Whether it can be read from everywhere, and not only close to the speaker.
    from_afar: bool,
    /// See [`BarkView::place`].
    place: Option<[i32; 2]>,
}

/// How far words are heard: `TALKVOLUME_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Reflect)]
pub enum Volume {
    /// In the whole area.
    Talk,
    /// Three metres.
    Whisper,
    /// 250 metres.
    Shout,
    /// 35 metres, for those who see the speaker or stand within ten metres. The player hears nothing.
    SilentTalk,
    /// In the whole area. The player hears nothing.
    SilentShout,
}

impl Volume {
    /// The volume with the number that scripts use (K1 0x00544090).
    pub(super) fn from_number(number: i32) -> Self {
        match number {
            1 => Self::Whisper,
            2 => Self::Shout,
            3 => Self::SilentTalk,
            4 => Self::SilentShout,
            _ => Self::Talk,
        }
    }

    /// How far it reaches, in metres (K1 0x00571960).
    fn reach(self) -> f32 {
        match self {
            Self::Talk | Self::SilentShout => 1000.0,
            Self::Whisper => 3.0,
            Self::Shout => 250.0,
            Self::SilentTalk => 35.0,
        }
    }
}

/// How close the leader of the party has to be to read a bubble (K1 0x006a9ce0).
const READABLE: f32 = 6.0;

/// Shows a line of a conversation that nobody can answer (K1 0x005a1050, K2 0x006c8de0). Without words nothing happens, and
/// it gives back `false`.
pub(super) fn bark_line(ctx: &mut Ctx<'_>, file: &Dlg, line: &DlgNode, owner: ObjectId) -> bool {
    cinema::give_back_picture(ctx.world);
    let words = ctx.content.words(&line.text, words::gender(ctx.world));
    let Some(player) = ctx.world.objects.get(ctx.world.party.player).filter(|_| !words.is_empty()) else {
        return false;
    };
    let speaker = if line.speaker.is_empty() {
        owner
    } else {
        // Here the search begins at the player's character.
        named(ctx.world, player, &ctx.content.encode(&line.speaker), None).unwrap_or_default()
    };
    let take = 1 + ctx.world.random.motions.below(3) as u8;
    let voice = voice_of(ctx.content, file, line, take).or_else(|| ctx.content.sound_of(line.text.strref?));
    let from_afar = ctx.world.dialogue.from_afar && ctx.content.game() == Game::K1;
    show(ctx, speaker, &words, voice, from_afar);
    true
}

/// Shows a text of the game: `BarkString` (K1 0x00548900, 0x0057ce00).
pub(super) fn bark_text(ctx: &mut Ctx<'_>, speaker: ObjectId, number: i32) {
    let words = ctx.content.text(number as u32, words::gender(ctx.world));
    show(ctx, speaker, &words, ctx.content.sound_of(number as u32), false);
}

fn show(ctx: &mut Ctx<'_>, speaker: ObjectId, words: &Text, voice: Option<ResRef>, from_afar: bool) {
    let line = words::fill(ctx.world, ctx.content, words);
    let length = voice.and_then(|voice| ctx.content.voice_length(voice));
    // Without a voice it stays for as long as it takes to read it.
    let millis = length.map_or_else(|| ((line.len() as f64 * f64::from(0.11_f32) + 1.0) * 1000.0) as u64, u64::from);
    let standing = ctx.world.objects.get(speaker).map(Object::position);
    match (voice.filter(|_| length.is_some()), standing) {
        (Some(name), Some(place)) => ctx.output.sounds.push(SoundEvent::Bark(speaker, Some(Heard { name, place }))),
        (Some(name), None) => ctx.output.sounds.push(SoundEvent::Play(Sound {
            name,
            group: SoundGroup::Bark,
            place: None,
            volume: 127,
            reach: None,
            variance: None,
        })),
        (None, _) => {}
    }
    let speaker = standing.map_or(ObjectId::INVALID, |_| speaker);
    let (until, place) = (ctx.world.clock.now() + millis, ctx.world.dialogue.bubble);
    ctx.world.dialogue.bark = Some(Bark { speaker, line, until, from_afar, place });
}

/// Takes the bubble away when its time is over, or as soon as the leader of the party is too far away. Its voice goes on.
pub(super) fn update(world: &mut World) {
    let is_gone = |bark: &Bark| world.clock.now() >= bark.until || !is_readable(world, bark);
    if world.dialogue.bark.as_ref().is_some_and(is_gone) {
        world.dialogue.bark = None;
    }
}

fn is_readable(world: &World, bark: &Bark) -> bool {
    if !bark.speaker.is_valid() {
        return true;
    }
    let (Some(speaker), Some(leader)) = (world.objects.get(bark.speaker), world.objects.get(world.party.leader()))
    else {
        return false;
    };
    bark.from_afar || speaker.position().distance_squared(leader.position()) < READABLE * READABLE
}

/// What the player sees of the bubble.
pub(crate) fn view(world: &World, content: &Content) -> Option<BarkView> {
    let bark = world.dialogue.bark.as_ref()?;
    Some(BarkView { speaker: bark.speaker, text: content.decode(&bark.line), place: bark.place })
}

/// Lets everybody hear some words who listens and is near enough (K1 0x004cd760).
pub(super) fn say(ctx: &mut Ctx<'_>, id: ObjectId, words: &Text, volume: Volume) {
    let Some(speaker) = ctx.world.objects.get(id) else { return };
    let (place, is_creature, reach) = (speaker.position(), speaker.creature().is_some(), volume.reach());
    let mut calls = Vec::new();
    for listener in ctx.world.objects.placed().iter().filter_map(|id| ctx.world.objects.get(*id)) {
        let squared = listener.position().distance_squared(place);
        if listener.id() == id || !listener.ears.open || squared > reach * reach {
            continue;
        }
        if let Some(creature) = listener.creature() {
            let senses = &creature.routine.senses;
            let hears = if is_creature {
                let noticed = senses.of(id).filter(|noticed| noticed.heard);
                let is_near = |seen: bool| volume != Volume::SilentTalk || seen || squared < 100.0;
                noticed.is_some_and(|noticed| is_near(noticed.seen))
            } else {
                squared <= senses.hearing * senses.hearing
            };
            if !hears {
                continue;
            }
        }
        let fitting =
            listener.ears.patterns.iter().find_map(|(number, pattern)| Some((*number, parts(words, pattern)?)));
        if let Some((pattern, parts)) = fitting {
            calls.push((listener.id(), Call { speaker: id, pattern, parts, ..Call::default() }));
        }
    }
    let now = ctx.world.clock.now();
    for (listener, call) in calls {
        ctx.world.events.signal(now, id, listener, Signal::Call(call));
    }
}

/// A part of a pattern. Upper and lower case are the same.
enum Part {
    /// These letters.
    Words(Vec<u8>),
    /// `**`: anything, also nothing.
    Anything,
    /// `*a`, `*n`, `*w`, `*p`: one letter for which this holds.
    One(fn(&u8) -> bool),
    /// `x|y`: the second or the first.
    Either(Vec<Self>, Vec<Self>),
}

/// Cuts words into the pieces that the parts of a pattern stand for. `None` when they don't fit, or when the pattern makes
/// no sense (K1 0x0059dab0, 0x0059e170).
pub(super) fn parts(words: &Text, pattern: &Text) -> Option<Vec<Text>> {
    if pattern.is_empty() {
        return None;
    }
    let pattern = pattern.as_bytes().to_ascii_lowercase();
    let mut rest = pattern.as_slice();
    let pattern = read_group(&mut rest, false)?;
    let small = words.as_bytes().to_ascii_lowercase();
    let mut ends = Vec::new();
    if !fits(&pattern, &small, 0, &mut ends, &mut |at, _| at == small.len()) {
        return None;
    }
    let starts = std::iter::once(0).chain(ends.iter().copied());
    Some(starts.zip(&ends).map(|(start, end)| Text::new(&words.as_bytes()[start..*end])).collect())
}

fn read_group(rest: &mut &[u8], is_inner: bool) -> Option<Vec<Part>> {
    let mut parts = Vec::new();
    while let Some((letter, behind)) = rest.split_first() {
        *rest = behind;
        match letter {
            b'(' => parts.extend(read_group(rest, true)?),
            b')' => return is_inner.then_some(parts),
            b'|' if parts.is_empty() => return None,
            b'|' => {
                let second = read_group(rest, is_inner)?;
                return Some(vec![Part::Either(parts, second)]);
            }
            b'*' => {
                let (kind, behind) = rest.split_first()?;
                *rest = behind;
                parts.push(match kind {
                    b'*' => Part::Anything,
                    b'a' => Part::One(u8::is_ascii_lowercase),
                    b'n' => Part::One(u8::is_ascii_digit),
                    b'w' => Part::One(|letter| *letter == b' '),
                    b'p' => Part::One(|letter| b".?!".contains(letter)),
                    _ => return None,
                });
            }
            _ => match parts.last_mut() {
                Some(Part::Words(words)) => words.push(*letter),
                _ => parts.push(Part::Words(vec![*letter])),
            },
        }
    }
    (!is_inner).then_some(parts)
}

/// Whether `parts` fit from `at` on and `then` agrees with what comes behind them. `ends` says where each part ended.
fn fits(
    parts: &[Part],
    words: &[u8],
    at: usize,
    ends: &mut Vec<usize>,
    then: &mut dyn FnMut(usize, &mut Vec<usize>) -> bool,
) -> bool {
    let Some((part, rest)) = parts.split_first() else { return then(at, ends) };
    let mut go_on = |end: usize, ends: &mut Vec<usize>| {
        ends.push(end);
        let fit = fits(rest, words, end, ends, then);
        if !fit {
            ends.pop();
        }
        fit
    };
    match part {
        Part::Words(letters) => words[at..].starts_with(letters) && go_on(at + letters.len(), ends),
        Part::One(is) => words.get(at).is_some_and(is) && go_on(at + 1, ends),
        Part::Anything => (at..=words.len()).any(|end| go_on(end, ends)),
        Part::Either(first, second) => [second, first]
            .into_iter()
            .any(|side| fits(side, words, at, ends, &mut |at, ends| fits(rest, words, at, ends, then))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cut(words: &str, pattern: &str) -> Option<Vec<String>> {
        parts(&words.into(), &pattern.into()).map(|parts| parts.iter().map(Text::to_string).collect())
    }

    #[test]
    fn words_fit_a_pattern_as_a_whole() {
        assert_eq!(cut("GEN_I_WAS_ATTACKED", "gen_i_was_attacked").map(|parts| parts.len()), Some(1));
        assert_eq!(cut("GEN_I_WAS_ATTACKED", "GEN_I_WAS"), None);
        assert_eq!(cut("GEN", "GEN_I_WAS"), None);
        assert_eq!((cut("", ""), cut("", "**")), (None, Some(vec![String::new()])));
    }

    #[test]
    fn placeholders_take_as_little_as_they_can() {
        let strings = |parts: &[&str]| Some(parts.iter().map(|part| (*part).to_owned()).collect::<Vec<_>>());
        assert_eq!(cut("Go to Taris!", "**to*w**"), strings(&["Go ", "to", " ", "Taris!"]));
        assert_eq!(cut("room 12", "room*w*n*n"), strings(&["room", " ", "1", "2"]));
        assert_eq!((cut("room x", "room*w*n"), cut("yes!", "yes*p")), (None, strings(&["yes", "!"])));
        assert_eq!(cut("aaa", "**a"), strings(&["aa", "a"]));
    }

    #[test]
    fn one_of_two_words_is_enough() {
        for words in ["say yes now", "say no now"] {
            assert!(cut(words, "say (yes|no) now").is_some(), "{words}");
        }
        assert_eq!(cut("say maybe now", "say (yes|no) now"), None);
        assert!(["a", "b", "c"].iter().all(|word| cut(word, "a|b|c").is_some()));
    }

    #[test]
    fn a_pattern_without_sense_fits_nothing() {
        for pattern in ["*", "*x", "(a", "a)", "|a"] {
            assert_eq!(cut("a", pattern), None, "{pattern}");
        }
    }
}
