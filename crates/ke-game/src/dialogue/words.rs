//! The words of a line: what stands for tokens such as `<FullName>`, and how long it takes to read them.

use std::collections::VecDeque;

use ke_formats::Game;
use ke_formats::gff::Gender;
use ke_rules::AlignmentGroup;
use ke_script::Text;

use crate::content::Content;
use crate::object::{Creature, Object};
use crate::world::World;

/// The words for the player's character: those for a woman or those for a man.
pub(crate) fn gender(world: &World) -> Gender {
    let player = world.objects.get(world.party.player).and_then(|player| player.creature());
    if player.is_some_and(Creature::is_female) { Gender::Female } else { Gender::Male }
}

/// How long the original leaves a text on the screen that nobody speaks, in whole seconds: one, and nine letters in each
/// other (K1 0x005ea270, K2 0x007358d0).
pub(crate) fn reading_time(text: &Text) -> u32 {
    if text.is_empty() { 0 } else { (text.len() as f64 * f64::from(0.11_f32) + 1.0) as u32 }
}

/// The text without the spaces around it.
pub(super) fn trimmed(text: &Text) -> Text {
    let mut rest = text.as_bytes();
    while let [b' ', inner @ ..] | [inner @ .., b' '] = rest {
        rest = inner;
    }
    Text::new(rest)
}

/// Puts the words in for the tokens of a text (K1 0x0041dd30). `<<` stands for `<`.
///
/// The writers of K2 put notes for others into braces, which nobody sees in the game. `{{` stands for `{` there
/// (K2 0x0071ebd0).
///
/// Tokens for keys and buttons stay as they are, because only the interface knows the settings of the player.
pub(crate) fn fill(world: &World, content: &Content, text: &Text) -> Text {
    let mut rest = text.as_bytes();
    let has_notes = content.game() == Game::K2;
    let is_mark = |letter: &u8| *letter == b'<' || has_notes && *letter == b'{';
    if !rest.iter().any(is_mark) {
        return text.clone();
    }
    let mut filled = Vec::with_capacity(rest.len());
    while let Some(open) = rest.iter().position(is_mark) {
        let mark = rest[open];
        filled.extend_from_slice(&rest[..open]);
        rest = &rest[open + 1..];
        if let Some(behind) = rest.strip_prefix(&[mark]) {
            filled.push(mark);
            rest = behind;
            continue;
        }
        let end = if mark == b'<' { b'>' } else { b'}' };
        let close = rest.iter().position(|letter| *letter == end);
        let (token, behind) = close.map_or((rest, &[][..]), |close| (&rest[..close], &rest[close + 1..]));
        if mark == b'{' {
            rest = behind;
            continue;
        }
        match close.map(|_| words_for(world, content, token)).unwrap_or_default() {
            Words::These(words) => filled.extend_from_slice(words.as_bytes()),
            Words::OfTheInterface => {
                filled.push(b'<');
                filled.extend_from_slice(token);
                filled.push(b'>');
            }
            Words::None => filled.extend_from_slice(b"<UNRECOGNIZED TOKEN>"),
        }
        rest = behind;
    }
    filled.extend_from_slice(rest);
    Text::new(&filled)
}

/// The pieces of a text that several lines share. `##` divides them, with a letter before and one behind that nobody reads.
/// None when there is no such mark, when one stands at the beginning, or when there are more than eight pieces
/// (K1 0x0062add0).
pub(super) fn pieces(text: &Text) -> VecDeque<Text> {
    const MOST: usize = 8;
    let mut rest = text.as_bytes();
    let mut pieces = VecDeque::new();
    while let Some(mark) = rest.windows(2).position(|letters| letters == b"##") {
        if mark == 0 || pieces.len() == MOST {
            return VecDeque::new();
        }
        pieces.push_back(Text::new(&rest[..mark - 1]));
        rest = rest.get(mark + 3..).unwrap_or_default();
    }
    if !pieces.is_empty() && pieces.len() < MOST && !rest.is_empty() {
        pieces.push_back(Text::new(rest));
    }
    pieces
}

/// What stands for a token.
#[derive(Default)]
enum Words {
    These(Text),
    /// The name of a key or button.
    OfTheInterface,
    #[default]
    None,
}

fn words_for(world: &World, content: &Content, token: &[u8]) -> Words {
    // A script set the words for `<CUSTOM10>` and the like. Upper and lower case count in all tokens.
    if let Some(number) = token.strip_prefix(b"CUSTOM") {
        let number = std::str::from_utf8(number).ok().and_then(|number| number.parse().ok());
        let words = number.and_then(|number: i32| world.dialogue.tokens.get(&number));
        return words.cloned().map(Words::These).unwrap_or_default();
    }
    let found = content.table("stringtokens").and_then(|table| {
        let name = table.column("token");
        let row = (0..table.rows()).find(|row| table.text(*row, name).is_some_and(|name| name.as_bytes() == token))?;
        let number = |column: &str| table.int(row, table.column(column)).unwrap_or(-1);
        Some((number("actioncode"), ["strref1", "strref2", "strref3"].map(number)))
    });
    let Some((kind, texts)) = found else { return Words::None };
    let gender = gender(world);
    let text = |number: i32| content.text(number as u32, gender);
    let hero = world.objects.get(world.party.player);
    let player = hero.and_then(Object::creature);
    let clock = world.clock.time_of_day();
    Words::These(match kind {
        0 => text(texts[0]),
        1 => text(texts[usize::from(gender == Gender::Female)]),
        // The name that the player gave himself is that of his character.
        2 | 23 => hero.map(|hero| hero.full_name(content, gender)).unwrap_or_default(),
        3 => hero.map(|hero| content.words(&hero.name, gender)).unwrap_or_default(),
        4 => player.map(|player| content.words(&player.last_name, gender)).unwrap_or_default(),
        // The texts for good, evil and neutral characters (K1 0x00674b90).
        14 => text(match player.map(|player| player.sheet.alignment.group()) {
            Some(AlignmentGroup::Light) => texts[0],
            Some(AlignmentGroup::Dark) => texts[2],
            _ => texts[1],
        }),
        10 => player.map(|player| player.sheet.level().to_string().as_str().into()).unwrap_or_default(),
        // The hour, of a clock with twelve of them.
        16 => ((clock.hour + 11) % 12 + 1).to_string().as_str().into(),
        // Marks for actions, tests of skill and emphasis. The game shows nothing for them.
        19..=22 => Text::default(),
        24..=26 => return Words::OfTheInterface,
        _ => return Words::None,
    })
}
