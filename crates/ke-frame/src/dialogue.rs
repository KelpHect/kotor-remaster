use ke_formats::ResRef;
use ke_math::Vec3;

use crate::{ObjectId, Words};

/// What the screen of a conversation shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConversationView {
    /// The file of the conversation.
    pub file: ResRef,
    /// The place of the line among the entries of the file.
    pub entry: u32,
    /// Who speaks.
    pub speaker: ObjectId,
    /// Whom it speaks to.
    pub listener: ObjectId,
    /// What it says, with the names in it. The last line stays while the player chooses a reply.
    pub line: String,
    /// Whether the voice of the line is recorded. Only then may the subtitles be left out.
    pub is_voiced: bool,
    /// Whether the line is spoken. Otherwise the player chooses a reply.
    pub is_spoken: bool,
    /// Whether a script holds the conversation up.
    pub is_paused: bool,
    /// Whether the player can hear the next line before this one is over.
    pub can_skip: bool,
    /// The replies to choose from. Empty while a line is spoken.
    pub replies: Vec<ReplyView>,
    /// The computer that the conversation runs on, if it does.
    pub computer: Option<ComputerView>,
    /// What covers the picture, but not the texts.
    pub fade: Option<FadeView>,
}

/// A reply.
#[derive(Clone, Debug, PartialEq)]
pub struct ReplyView {
    /// Its place among the replies of the file.
    pub number: u32,
    /// Its words.
    pub text: String,
    /// Whether it can be chosen. The others are only shown.
    pub is_open: bool,
}

/// A computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ComputerView {
    /// Its look, as the conversation says: `ComputerType`.
    pub look: u8,
    /// Whether it shows the picture of a camera of the area instead of its texts.
    pub shows_camera: bool,
    /// What its panel says about the character that uses it: its skill with computers.
    pub computer_skill: i32,
    /// Its skill at repairing.
    pub repair_skill: i32,
    /// How many spikes for computers the party has.
    pub spikes: i32,
    /// How many parts for repairs the party has.
    pub parts: i32,
}

/// A colour over the picture.
#[derive(Clone, Debug, PartialEq)]
pub struct FadeView {
    /// Red, green and blue, from 0 to 1.
    pub color: Vec3,
    /// From 0, where nothing of it is seen, to 1, where it hides everything.
    pub opacity: f32,
    /// What is written on it.
    pub text: Option<Words>,
}

/// The credits: cards that come and go, and then a long text that rolls by from below.
#[derive(Clone, Debug, PartialEq)]
pub struct CreditsView {
    /// The words.
    pub text: Words,
    /// How much of a card is to be seen, from 0 to 1.
    pub opacity: f32,
    /// How far the last text has rolled: 0 when its first line comes in at the lower edge, 1 when its last line has left
    /// the upper one. Nothing for a card, which stands in the middle.
    pub rolled: Option<f32>,
    /// Whether the game is to be seen behind it.
    pub is_transparent: bool,
}

/// How the game ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EndingView {
    /// Whether the picture of a defeat is shown until then.
    pub is_defeat: bool,
    /// How fast the time of the game goes until then, where 1 is as usual.
    pub speed: f32,
    /// Now the program goes to the main menu.
    pub is_over: bool,
}

/// A line without a conversation, in a bubble.
#[derive(Clone, Debug, PartialEq)]
pub struct BarkView {
    /// Who says it. Nobody, when it is only shown.
    pub speaker: ObjectId,
    /// Its words.
    pub text: String,
    /// The place of the bubble that a script chose, in the coordinates of the original's screen of 640 by 480. -1 leaves the
    /// coordinate as it is in the layout.
    pub place: Option<[i32; 2]>,
}

/// A movie that the game wants to be shown while it waits.
#[derive(Clone, Debug, PartialEq)]
pub struct MovieRequest {
    /// Its name.
    pub name: ResRef,
    /// The step in which it started.
    pub since: u64,
    /// Whether the player can end it.
    pub can_skip: bool,
}
