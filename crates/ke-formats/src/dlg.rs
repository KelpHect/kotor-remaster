//! Conversations (DLG).
//!
//! K1 reads them at 0x005a2ae0, their lines at 0x0059f5f0 and the camera at 0x0059eaa0; K2 at 0x006c53f0, 0x006c67e0,
//! 0x006c75b0 and 0x006c7400.

use ke_math::Vec3;

use crate::gff::{LocString, Struct};
use crate::view::{field, field_or, flag, list, part, unless, view};
use crate::{CodePage, ResRef};

view! {
    /// A conversation: what others say (entries), what the player answers (replies), and which follows which.
    pub struct Dlg {
        /// The entries it may start with. The first one whose conditions hold is taken.
        starts: Vec<DlgLink> = links("StartingList", "EntryList"),
        entries: Vec<DlgNode> = nodes("EntryList", "RepliesList", "ReplyList"),
        replies: Vec<DlgNode> = nodes("ReplyList", "EntriesList", "EntryList"),
        /// The script when it ends, and when it is broken off.
        on_end: ResRef = field("EndConversation"),
        on_abort: ResRef = field("EndConverAbort"),
        /// 0 between people, 1 on a computer. In 0 a line that nobody can answer appears over the speaker's head only; 2 is the same
        /// as 0 without that (K1 0x005a3640).
        kind: i32 = field("ConversationType"),
        /// The look of a computer.
        computer: u8 = field("ComputerType"),
        /// Lines can be skipped.
        skippable: bool = field_or("Skippable", true),
        /// Its animations set the pace: a line without a delay of its own takes no time (K1 0x005a4010).
        is_animated_cutscene: bool = field("AnimatedCut"),
        /// The camera is kept out of walls in an older way.
        old_hit_check: bool = field("OldHitCheck"),
        /// The model with the camera's animations.
        camera_model: ResRef = field("CameraModel"),
        /// The music that is played meanwhile.
        ambient_track: ResRef = field("AmbientTrack"),
        /// Everybody puts the weapons away, or takes the helmets off.
        unequips_items: bool = field("UnequipItems"),
        unequips_head: bool = field("UnequipHItem"),
        /// Seconds before entries and replies.
        entry_delay: u32 = field("DelayEntry"),
        reply_delay: u32 = field("DelayReply"),
        /// Models that stand in for creatures.
        stunts: Vec<Stunt> = list("StuntList"),
        /// K2: how the voices of aliens sound who have none of their own.
        alien_voice: i32 = field("AlienRaceOwner"),
    }

    /// A line of an entry or reply.
    pub struct DlgNode {
        text: LocString = field("Text"),
        /// The tag of who says it. Without one it is the owner of the conversation.
        speaker: String = field("Speaker"),
        /// The tag of whom it is said to.
        listener: String = field("Listener"),
        /// What follows. A reply without anything ends the conversation.
        links: Vec<DlgLink> = |_: &Struct, _| Vec::new(),
        script: DlgAction = action(["Script", "ActionParam1", "ActionParam2", "ActionParam3", "ActionParam4", "ActionParam5", "ActionParamStrA"]),
        /// K2.
        second_script: DlgAction = action(["Script2", "ActionParam1b", "ActionParam2b", "ActionParam3b", "ActionParam4b", "ActionParam5b", "ActionParamStrB"]),
        /// The quest that changes, and its new state.
        quest: String = field("Quest"),
        quest_state: u32 = field("QuestEntry"),
        /// A row of `plot.2da` and the share of its experience the player gets.
        plot: i32 = field("PlotIndex"),
        plot_experience: f32 = field("PlotXPPercentage"),
        /// The voice.
        voice: ResRef = field("VO_ResRef"),
        /// K1 plays this in place of the voice when there is something here (K1 0x0059f5f0). K2 never does.
        sound: ResRef = field("Sound"),
        /// Whether the files for `voice` and `sound` exist, as bits. 128 when nobody has looked.
        sound_exists: u8 = field_or("SoundExists", 0x80),
        /// Seconds it stays, instead of the length of its voice.
        delay: Option<u32> = |from: &Struct, _| Some(from.u32("Delay").unwrap_or(0)).filter(|delay| *delay != u32::MAX),
        /// What it waits for.
        wait_flags: u32 = field("WaitFlags"),
        fade: Option<Fade> = fade,
        animations: Vec<DlgAnimation> = list("AnimList"),
        camera: DlgCamera = part(),
        /// K2: this line can't be skipped.
        unskippable: bool = flag::<i32>("NodeUnskippable"),
        /// K2: a row of `emotion.2da`, and of `facialanim.2da`.
        emotion: i32 = field("Emotion"),
        facial_animation: i32 = field("FacialAnim"),
        /// K2: see [`Dlg::alien_voice`].
        alien_voice: i32 = field("AlienRaceNode"),
    }

    /// The camera during a line.
    pub struct DlgCamera {
        /// 0 lets the game choose among 1 to 3 (K1 0x0059f220), 4 is an animation of the camera model, 6 a camera of the area.
        angle: u32 = field("CameraAngle"),
        /// The camera of the area.
        id: i32 = field("CameraID"),
        height_offset: f32 = field("CamHeightOffset"),
        target_offset: f32 = field("TarHeightOffset"),
        animation: u16 = field("CameraAnimation"),
        /// A row of `videoeffects.2da`.
        video_effect: Option<i32> = unless("CamVidEffect", -1),
        /// Degrees, when it is more than 0.
        field_of_view: f32 = field("CamFieldOfView"),
    }

    /// An animation that somebody plays during a line.
    pub struct DlgAnimation {
        /// The tag of who plays it.
        participant: String = field("Participant"),
        /// Judging by the games' files, a row of `dialoganimations.2da` counted from 0 or from 10000, or from 1200 to 9999 an
        /// animation made for this cutscene.
        animation: u16 = field("Animation"),
    }

    /// A model that stands in for a creature.
    pub struct Stunt {
        participant: String = field("Participant"),
        model: ResRef = field("StuntModel"),
    }
}

/// A script and what it is called with. K1 has scripts without parameters only.
#[derive(Clone, Debug, PartialEq)]
pub struct DlgAction {
    /// The script.
    pub script: ResRef,
    /// The whole numbers for `GetScriptParameter`.
    pub parameters: [i32; 5],
    /// The text for `GetScriptStringParameter`.
    pub text: String,
}

fn action([script, a, b, c, d, e, text]: [&str; 7]) -> impl Fn(&Struct, CodePage) -> DlgAction {
    move |from, page| DlgAction {
        script: from.resref(script).unwrap_or_default(),
        parameters: [a, b, c, d, e].map(|label| from.i32(label).unwrap_or(0)),
        text: field(text)(from, page),
    }
}

/// A way from one line to the next.
#[derive(Clone, Debug, PartialEq)]
pub struct DlgLink {
    /// The place of the line in `entries` or `replies`.
    pub node: usize,
    /// The condition. Without a script the way is always open.
    pub condition: DlgCondition,
    /// K2: a second condition.
    pub second_condition: DlgCondition,
    /// K2: whether one of the two is enough, instead of both.
    pub is_either: bool,
    /// The reply is shown even when it can't be chosen.
    pub shows_inactive: bool,
}

/// A script that decides something.
#[derive(Clone, Debug, PartialEq)]
pub struct DlgCondition {
    /// The script and its parameters.
    pub action: DlgAction,
    /// K2: the opposite of what it says counts.
    pub is_inverted: bool,
}

/// How the screen turns to a colour or back.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    /// 1 and 4 cover the picture with the colour, 2 and 3 take it away. The first two do it at once (K1 0x0059f5f0,
    /// 0x00631d80).
    pub kind: u8,
    /// Red, green and blue, from 0 to 1.
    pub color: Vec3,
    /// Seconds until it starts.
    pub delay: f32,
    /// Seconds it takes.
    pub length: f32,
}

fn fade(from: &Struct, _: CodePage) -> Option<Fade> {
    let kind = from.u8("FadeType").filter(|kind| *kind != 0)?;
    Some(Fade {
        kind,
        color: from.vec3("FadeColor").unwrap_or(Vec3::ZERO),
        delay: from.f32("FadeDelay").unwrap_or(0.0),
        length: if kind < 3 { 0.0 } else { from.f32("FadeLength").unwrap_or(0.0) },
    })
}

/// The lines in `label`, whose links in `links_label` lead to the list `targets`.
fn nodes(label: &str, links_label: &str, targets: &str) -> impl Fn(&Struct, CodePage) -> Vec<DlgNode> {
    move |from, page| {
        let count = from.list(targets).len();
        let node = |node: &Struct| DlgNode {
            links: read_links(node.list(links_label), count, page),
            ..DlgNode::read(node, page)
        };
        from.list(label).iter().map(node).collect()
    }
}

fn links(label: &str, targets: &str) -> impl Fn(&Struct, CodePage) -> Vec<DlgLink> {
    move |from, page| read_links(from.list(label), from.list(targets).len(), page)
}

/// Leaves out links to lines that don't exist. The original refuses such a conversation as a whole (K1 0x0059ec10).
fn read_links(links: &[Struct], count: usize, page: CodePage) -> Vec<DlgLink> {
    let link = |link: &Struct| {
        let condition =
            |labels, not| DlgCondition { action: action(labels)(link, page), is_inverted: field(not)(link, page) };
        DlgLink {
            node: link.u32("Index").unwrap_or(0) as usize,
            condition: condition(["Active", "Param1", "Param2", "Param3", "Param4", "Param5", "ParamStrA"], "Not"),
            second_condition: condition(
                ["Active2", "Param1b", "Param2b", "Param3b", "Param4b", "Param5b", "ParamStrB"],
                "Not2",
            ),
            is_either: link.i32("Logic").unwrap_or(0) != 0,
            shows_inactive: field("DisplayInactive")(link, page),
        }
    };
    links.iter().map(link).filter(|link| link.node < count).collect()
}
