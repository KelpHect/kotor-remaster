//! Conversations that are made up in code, and what the player reads of them.

use ke_formats::dlg::{Dlg, DlgLink, DlgNode};
use ke_formats::gff::{LocString, Struct};
use ke_formats::{CodePage, Game, ResId, ResType};
use ke_frame::{Command, ConversationView, ObjectId};
use ke_game::view;
use ke_script::Action;

use super::{Code, Play, nothing, resref};

/// What the scripts of the games write for no object.
pub const NOBODY: u32 = 1;

/// What the player can read, and whether the line is spoken or the player is asked.
#[derive(Debug, PartialEq)]
pub enum Shown {
    Nothing,
    Line(String),
    Replies(Vec<String>),
}

pub fn line(text: &str) -> DlgNode {
    let text = LocString { strref: None, texts: vec![(0, text.as_bytes().to_vec())] };
    DlgNode { text, delay: None, ..DlgNode::read(&Struct::default(), CodePage::Western) }
}

pub fn to(node: usize) -> DlgLink {
    let empty = DlgNode::read(&Struct::default(), CodePage::Western).script;
    let condition = ke_formats::dlg::DlgCondition { action: empty, is_inverted: false };
    let second_condition = condition.clone();
    DlgLink { node, condition, second_condition, is_either: false, shows_inactive: false }
}

pub fn only_if(node: usize, script: &str) -> DlgLink {
    let mut link = to(node);
    link.condition.action.script = resref(script);
    link
}

/// A file that says that it is a conversation even when it has a single line.
pub fn dlg(starts: Vec<DlgLink>, entries: Vec<DlgNode>, replies: Vec<DlgNode>) -> Dlg {
    Dlg { kind: 2, starts, entries, replies, ..Dlg::read(&Struct::default(), CodePage::Western) }
}

/// A guard one metre from the player's character, who has a conversation with the player.
pub struct Scene {
    pub play: Play,
    pub player: ObjectId,
    pub guard: ObjectId,
}

impl Scene {
    pub fn new(game: Game) -> Self {
        Self::on(Play::new(game))
    }

    /// The same in a world that is there already.
    pub fn on(mut play: Play) -> Self {
        let player = play.player(0.0);
        let guard = play.creature("guard", 1.0);
        let begin = Code::new().object(NOBODY).string("").call(Action::BeginConversation);
        play.script("k_hen_dialogue01", begin.end());
        for (script, answer) in [("yes", 1), ("no", 0)] {
            play.script(script, Code::new().int(answer).end());
        }
        for script in ["first", "second", "third", "on_end", "on_abort", "heard"] {
            play.script(script, nothing());
        }
        Self { play, player, guard }
    }

    pub fn with(game: Game, dlg: Dlg) -> Self {
        let mut scene = Self::new(game);
        scene.play.content.insert(ResId::new(resref("talk"), ResType::DLG), dlg);
        scene
    }

    /// Lets the guard start the conversation, and gives back which scripts ran in that step.
    pub fn start(&mut self) -> Vec<(String, ObjectId)> {
        let mut code = Code::new().int(0);
        for _ in 0..6 {
            code = code.string("");
        }
        let code = code.int(0).int(0).int(0).string("talk").call(Action::GetFirstPC);
        self.play.script("start", code.call(Action::ActionStartConversation).end());
        self.command(Command::RunScript { script: resref("start"), object: self.guard })
    }

    pub fn command(&mut self, command: Command) -> Vec<(String, ObjectId)> {
        self.play.obey(command)
    }

    pub fn choose(&mut self, index: u8) -> Vec<(String, ObjectId)> {
        self.command(Command::ChooseReply { index })
    }

    pub fn view(&self) -> Option<ConversationView> {
        view(&self.play.world, &self.play.content, &self.play.output).conversation
    }

    pub fn shown(&self) -> Shown {
        match self.view() {
            None => Shown::Nothing,
            Some(view) if view.is_spoken => Shown::Line(view.line),
            Some(view) => Shown::Replies(view.replies.into_iter().map(|reply| reply.text).collect()),
        }
    }

    /// Makes steps until the player reads something else, and gives back their number.
    pub fn wait(&mut self) -> u32 {
        let before = self.shown();
        for steps in 1..10_000 {
            self.play.step();
            if self.shown() != before {
                return steps;
            }
        }
        panic!("{before:?} for 10,000 steps");
    }
}

pub fn says(text: &str) -> Shown {
    Shown::Line(text.to_owned())
}

pub fn asks(replies: &[&str]) -> Shown {
    Shown::Replies(replies.iter().map(|reply| (*reply).to_owned()).collect())
}
