use std::cell::Cell;
use std::mem;
use std::rc::Rc;

use ke_formats::Game;
use ke_frame::{
    ActionView, Alert, Command, FightNews, FightView, Hindrance, MemberMark, MemberView, NearbyKind, NearbyView,
    Notice, ObjectId, PlayerAction, PlayingView, ProgramCommand, TargetView,
};
use ke_math::Vec3;

use super::bark::Bark;
use super::computer::{Computer, ComputerCamera};
use super::conversation::Conversation;
use super::ending::{Credits, DEFEAT, Defeat};
use super::gains::Signs;
use super::note::Note;
use super::pause::{ByItself, Pause, PauseReason};
use super::rising::Rising;
use super::slot::{Controls, Handled, Reason, Slot, title};
use super::target::{self, Block};
use super::way_out::WayOut;
use super::{actions, lessons, map, party, veil};
use crate::creation::follow_levels;
use crate::menu::{self, Page, PartySelection};
use crate::{
    Adjust, Answer, Both, Color, Cursor, Extent, Look, PadButton, Placement, Screen, Sound, Ui, color, keys, places,
};

/// The heads-up display (K1 0x0068c100), which is there as long as a game runs. It opens everything else.
#[derive(Debug, Default)]
pub struct Playing {
    /// The slots at the lower end, for what the leader does without a target.
    slots: [Slot; COUNT],
    /// Why nothing came of a press on one of them.
    reason: Reason,
    /// The box over them that only K2 has.
    note: Note,
    /// How long the button for the other weapons does nothing.
    switch_rest: f32,
    block: Block,
    rising: Rising,
    signs: Signs,
    news: News,
    /// Where somebody's words end on the display.
    bark_end: Rc<Cell<Option<i32>>>,
    /// The slot that a controller has chosen: the three over the target, and then the leader's own.
    chosen: Option<usize>,
    /// How long another click on an enemy says nothing new to the leader, which attacks already.
    attacks: f32,
    /// What the player was asked last.
    question: Option<Question>,
    by_itself: ByItself,
    /// Why the game is paused, or will be with the next step.
    reason_to_pause: PauseReason,
    was_paused: bool,
    /// The player has been told of the defeat, and the program of the end. Both happen once.
    is_defeated: bool,
    is_over: bool,
}

/// How many slots the leader has in K2. K1 has the first four of them.
const COUNT: usize = 6;

/// The leader's slots, from the left: Force powers, medicine, other things, mines, and in K2 how it fights by itself and its
/// forms (K2 0x00741940).
static SLOTS: [Controls; COUNT] = [
    Controls {
        frame: "BTN_ACTION0",
        icon: "LBL_ACTION0",
        up: "BTN_ACTIONUP0",
        down: "BTN_ACTIONDOWN0",
        name: Both(48486, 48803),
        key: Some(32),
    },
    Controls {
        frame: "BTN_ACTION1",
        icon: "LBL_ACTION1",
        up: "BTN_ACTIONUP1",
        down: "BTN_ACTIONDOWN1",
        name: Both(48291, 48804),
        key: Some(34),
    },
    Controls {
        frame: "BTN_ACTION2",
        icon: "LBL_ACTION2",
        up: "BTN_ACTIONUP2",
        down: "BTN_ACTIONDOWN2",
        name: Both(48299, 48805),
        key: Some(38),
    },
    Controls {
        frame: "BTN_ACTION3",
        icon: "LBL_ACTION3",
        up: "BTN_ACTIONUP3",
        down: "BTN_ACTIONDOWN3",
        name: Both(48295, 48806),
        key: Some(36),
    },
    Controls {
        frame: "BTN_ACTION4",
        icon: "LBL_ACTION4",
        up: "BTN_ACTIONUP4",
        down: "BTN_ACTIONDOWN4",
        name: Both(125_001, 125_001),
        key: None,
    },
    Controls {
        frame: "BTN_ACTION5",
        icon: "LBL_ACTION5",
        up: "BTN_ACTIONUP5",
        down: "BTN_ACTIONDOWN5",
        name: Both(125_002, 125_002),
        key: None,
    },
];

/// The slots that mean something of their own. From the styles on, what is in them switches something on.
const MEDICINE: usize = 1;
const MINES: usize = 3;
const STYLES: usize = 4;

/// The slots that the game has.
fn slots(game: Game) -> &'static [Controls] {
    if game == Game::K2 { &SLOTS } else { &SLOTS[..STYLES] }
}

/// The line over the leader's slots, and what lies under it.
const LINE: &str = "LBL_ACTIONDESC";
const LINE_GROUND: &str = "LBL_ACTIONDESCBG";

/// What the button that pauses the game is called.
const PAUSE: Both<u32> = Both(48019, 48798);

/// The map and the options in the row at the top.
const MAP: usize = 6;
const OPTIONS: usize = 7;

/// The row of buttons at the top, which open the pages of the menu, and what they are called.
const ROW: [(Page, &str, Both<u32>); 8] = [
    (Page::Equipment, "BTN_EQU", Both(48219, 31387)),
    (Page::Inventory, "BTN_INV", Both(48220, 48621)),
    (Page::Character, "BTN_CHAR", Both(48225, 48782)),
    (Page::Abilities, "BTN_ABI", Both(48224, 48623)),
    (Page::Messages, "BTN_MSG", Both(48223, 124_289)),
    (Page::Journal, "BTN_JOU", Both(48218, 48627)),
    (Page::Map, "BTN_MAP", Both(48221, 32181)),
    (Page::Options, "BTN_OPT", Both(48222, 1584)),
];
const ROW_GROUND: &str = "LBL_MENUBG";

/// The button of K2 for the other pair of weapons, how long it rests after a press (K2 0x0077da50), and the key that does the
/// same.
const SWITCH: &str = "BTN_SWAPWEAPONS";
const SWITCH_REST: f32 = 1.0;
const SWITCH_KEY: usize = 65;

/// What is there only in a fight (K1 0x006874c0). K2 hasn't all of it.
const FIGHT: [&str; 4] = ["LBL_COMBATBG1", "LBL_COMBATBG2", "LBL_COMBATBG3", NEWS_GROUND];
const NEWS: &str = "LBL_CMBTMODEMSG";
const NEWS_GROUND: &str = "LBL_CMBTMSGBG";
const QUEUE: [&str; 4] = ["LBL_QUEUE0", "LBL_QUEUE1", "LBL_QUEUE2", "LBL_QUEUE3"];
const TAKE_BACK: [&str; 2] = ["BTN_CLEARONE", "BTN_CLEARONE2"];
const DISENGAGE: &str = "BTN_CLEARALL";

/// How much is left of the first picture of the queue until the leader does it (K1 0x00685610).
const WAITING: f32 = 0.25;

/// A question about the others in the party (K1 0x006c24a0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Question {
    /// Whether they stay behind.
    Leave,
    /// Whether they stay behind, so that the leader can hide.
    LeaveToHide,
    /// Whether they follow again.
    Follow,
}

/// The line at the top of a fight (K1 0x00687700, 0x00686ba0, K2 0x0074ec10).
#[derive(Debug, Default)]
struct News {
    /// What the game says.
    heard: Option<FightNews>,
    /// How long what it says stays, if it goes away by itself.
    left: f32,
}

const NEWS_STAY: f32 = 2.5;
const ENGAGED: Both<u32> = Both(48208, 111_303);
/// How to find out about keys.
const HELP: Both<u32> = Both(48458, 48972);

impl News {
    /// The text by its place in the table of all texts, its color, and how strong it is.
    fn line(&mut self, news: FightNews, seconds: f32) -> (Both<u32>, Color, f32) {
        self.left = (self.left - seconds).max(0.0);
        // Nothing else is said until what goes away has gone.
        if self.left == 0.0 && self.heard != Some(news) {
            self.heard = Some(news);
            self.left = if matches!(news, FightNews::Blocked | FightNews::AlreadyEngaged) { NEWS_STAY } else { 0.0 };
        }
        let alpha = if self.left > 0.0 { (2.0 * self.left / NEWS_STAY).min(1.0) } else { 1.0 };
        match self.heard.unwrap_or_default() {
            FightNews::Closing => (42477.into(), color::PLAIN, 1.0),
            FightNews::Moving => (42476.into(), color::OWNED, 1.0),
            FightNews::Debilitated => (47915.into(), color::WARNING, 1.0),
            FightNews::Blocked if self.left > 0.0 => (47859.into(), color::CHANGED, alpha),
            FightNews::AlreadyEngaged if self.left > 0.0 => (42478.into(), color::OWNED, alpha),
            FightNews::Engaged | FightNews::Blocked | FightNews::AlreadyEngaged => (ENGAGED, color::REFUSED, 1.0),
        }
    }
}

impl Screen for Playing {
    fn look(&self) -> Look {
        Look {
            layout: "mipc2",
            placement: Placement::Spread,
            takes_keys: true,
            unused: &[
                // The map is drawn through a window of its own.
                "LBL_ARROW_MARGIN",
                "LBL_MAPVIEW",
                "LBL_MAP",
                "LBL_ARROW",
            ],
            ..Look::default()
        }
    }

    fn adjust(&self, layout: &mut Adjust) {
        // Buttons are lit only while the pointer is over them (K1 0x0068c100). The arrows are one picture for both ways.
        for (_, button, _) in ROW {
            layout.fleeting(button);
        }
        for button in TAKE_BACK.into_iter().chain([DISENGAGE, "TB_PAUSE", "TB_SOLO", "TB_STEALTH"]) {
            layout.fleeting(button);
        }
        if layout.game() == Game::K2 {
            layout.fleeting(SWITCH);
            Note::adjust(layout);
        }
        for slot in slots(layout.game()).iter().chain(&target::SLOTS) {
            for tag in [slot.frame, slot.icon, slot.up, slot.down] {
                layout.fleeting(tag);
            }
            layout.turn(slot.down, 180.0);
        }
    }

    fn update(&mut self, ui: &mut Ui) {
        for notice in ui.notices {
            match notice {
                Notice::Alert(alert) => self.hear(ui, *alert),
                Notice::Lesson(lesson) => drop(ui.teach(*lesson)),
                Notice::Message { text, icon } => {
                    let text = ui.words(text);
                    ui.tell_meanwhile(text, icon.as_ref().map(|icon| icon.as_str()));
                }
                Notice::Rising { .. } => {}
            }
        }
        if let Some(fade) = &ui.game.fade {
            veil(ui, fade.color, fade.opacity, super::OVER_ALL);
        }
        if self.show_instead(ui) {
            self.rising = Rising::default();
            return ui.hide_all();
        }
        // For these screens the game stops the time itself, so nobody has paused it.
        let is_elsewhere = places::follow(ui) || ui.game.menu.choice.is_some();
        if ui.game.menu.choice.is_some() {
            ui.open_once(PartySelection::default());
        }
        follow_levels(ui);
        if ui.game.playing.way_out.is_some() {
            ui.open_beside(WayOut::new(self.bark_end.clone()));
        }
        if ui.game.bark.is_some() {
            ui.open_beside(Bark::new(self.bark_end.clone()));
        }
        self.attacks = (self.attacks - ui.seconds).max(0.0);
        if let Some(reason) = self.by_itself.wait(ui.seconds)
            && ui.game.playing.fight.is_none()
        {
            self.pause(ui, reason);
        }
        if !is_elsewhere {
            self.show_pause(ui);
        }
        self.show_row(ui);
        self.show_toggles(ui);
        if let Some(member) = party::show(ui) {
            self.use_portrait(ui, member);
        }
        map::show(ui);
        self.show_fight(ui);
        self.show_news(ui);
        self.show_slots(ui);
        if ui.game() == Game::K2 {
            self.show_switch(ui);
        }
        self.show_target(ui);
        if ui.game() == Game::K2 {
            self.note.show(ui);
        }
        self.rising.show(ui);
        self.signs.show(ui);
        self.use_keys(ui);
        self.use_controller(ui);
    }
}

/// How far the row of buttons at the top reaches into the display. Boxes lie below it (K1 0x00688db0).
fn below_row(ui: &mut Ui) -> i32 {
    let row = ui.home(ROW_GROUND);
    if ui.program.settings.feedback.hide_quick_menu { 0 } else { row.top + row.height - 1 }
}

/// Gives a button its name, and an explanation with the key that does the same.
fn explain(ui: &mut Ui, button: &str, name: Both<u32>, action: usize) {
    let name = ui.string(name);
    let explanation = ui.with_key(&name, action);
    ui.name(button, name);
    ui.tooltip(button, explanation);
}

/// Whether the leader can do anything.
fn is_able(ui: &Ui) -> bool {
    ui.game.party.first().is_some_and(|leader| leader.mark != MemberMark::Fallen)
}

/// The target, and what is said about it as one of the things nearby.
fn target_of(playing: &PlayingView) -> Option<(&TargetView, &NearbyView)> {
    let target = playing.target.as_ref()?;
    Some((target, playing.nearby.iter().find(|nearby| nearby.object == target.object)?))
}

/// Tells the leader to do something. Says why it can't.
fn act(ui: &mut Ui, action: &ActionView, target: ObjectId) -> Result<(), Hindrance> {
    let hindrance = if is_able(ui) { action.hindrance } else { Some(Hindrance::PlayerFallen) };
    if let Some(hindrance) = hindrance {
        ui.play(Sound::ERROR);
        return Err(hindrance);
    }
    if ui.is_shift_down {
        ui.command(Command::Disengage);
    }
    ui.play(Sound::ACTION);
    ui.command(Command::Act { action: action.action, target });
    Ok(())
}

/// Explains an action that the leader does for the first time, by the slot it is in.
fn explain_action(ui: &mut Ui, slot: usize, action: PlayerAction) {
    let is_own = slot >= target::SLOTS.len();
    let lesson = match action {
        PlayerAction::Attack => lessons::ATTACK,
        PlayerAction::Feat(_) => lessons::FEAT,
        PlayerAction::Power(_) if is_own => lessons::FRIENDLY_POWER,
        PlayerAction::Power(_) => lessons::HOSTILE_POWER,
        PlayerAction::Item(_) if !is_own => lessons::GRENADE,
        PlayerAction::Item(_) if slot == target::SLOTS.len() + MINES => lessons::MINE,
        PlayerAction::Bash => lessons::BASH,
        _ => return,
    };
    ui.teach(lesson);
}

/// What the pointer looks like over the target, by what a click does (K1 0x0061faa0).
fn cursor_for(usual: Option<PlayerAction>) -> Cursor {
    match usual {
        Some(PlayerAction::Talk) => Cursor::Talk,
        Some(PlayerAction::Attack | PlayerAction::Feat(_) | PlayerAction::Power(_)) => Cursor::Attack,
        Some(PlayerAction::Open) => Cursor::Open,
        Some(PlayerAction::Use | PlayerAction::Unlock | PlayerAction::Item(_)) => Cursor::Use,
        // Nothing is switched on by a click on a target.
        Some(PlayerAction::Implant(_) | PlayerAction::Style(_) | PlayerAction::SwitchWeapons) => Cursor::Use,
        Some(PlayerAction::Bash | PlayerAction::CutOpen) => Cursor::Bash,
        Some(PlayerAction::DisableMine) => Cursor::DisableMine,
        Some(PlayerAction::RecoverMine) => Cursor::RecoverMine,
        None => Cursor::Refused,
    }
}

/// What the pointer is at in the world: what it touches, or else the nearest thing whose mark is not far from it (K1
/// 0x006227e0, 0x0063d780).
fn pointed<'a>(ui: &Ui, nearby: &'a [NearbyView]) -> Option<&'a NearbyView> {
    let pointer = ui.pointer.filter(|_| ui.has_pointer && ui.hovered().is_none())?;
    if let Some(object) = ui.sight.object_at(pointer)
        && let Some(touched) = nearby.iter().find(|nearby| nearby.object == object)
    {
        return Some(touched);
    }
    let pointer = pointer / ui.scale;
    let [width, height] = ui.display.map(|side| side as f32 * NEAR_POINTER);
    let way = |nearby: &NearbyView| {
        let seen = ui.see(target::point(ui, nearby)?)?;
        (!seen.is_behind && nearby.distance <= NEAR_LEADER).then(|| seen.place.distance_squared(pointer))
    };
    let ways = nearby.iter().filter_map(|nearby| Some((way(nearby)?, nearby)));
    let nearest = ways.min_by(|one, other| one.0.total_cmp(&other.0))?;
    (nearest.0 < width * width + height * height).then_some(nearest.1)
}

/// How long after an attack another click is explained instead (K1 0x005edf90).
const ATTACKS: f32 = 3.0;

/// How far from the pointer the mark of a thing can be, as a part of the display, and how far from the leader the thing.
const NEAR_POINTER: f32 = 0.1;
const NEAR_LEADER: f32 = 30.0;

impl Playing {
    /// Shows what comes in the place of everything else: a defeat, the credits, a conversation or a race. Says whether
    /// there is any.
    fn show_instead(&mut self, ui: &mut Ui) -> bool {
        let ending = ui.game.ending;
        if ending.is_some_and(|ending| ending.is_over) && !mem::replace(&mut self.is_over, true) {
            ui.send(ProgramCommand::ToMainMenu);
        }
        if ending.is_some_and(|ending| ending.is_defeat) {
            if !mem::replace(&mut self.is_defeated, true) {
                let text = ui.string(DEFEAT);
                ui.open(Defeat::new(text));
            }
        } else if let Some(credits) = &ui.game.credits {
            if !credits.is_transparent {
                veil(ui, Vec3::ZERO, 1.0, super::OVER_ALL);
            }
            ui.open_once(Credits);
        } else if let Some(talk) = &ui.game.conversation {
            match talk.computer {
                None => ui.open_once(Conversation::default()),
                Some(computer) if computer.shows_camera => ui.open_once(ComputerCamera),
                Some(computer) => ui.open_once(Computer::new(computer.look)),
            }
        } else if ui.game.minigame.is_some() {
            // The models of a race or a turret show everything themselves. Only the pause is left.
            self.show_pause(ui);
        } else {
            return false;
        }
        true
    }

    /// Pauses the game, if the player wants that when such a thing happens (K1 0x005f3f10).
    fn hear(&mut self, ui: &mut Ui, alert: Alert) {
        let wishes = &ui.program.settings.auto_pause;
        let (is_wanted, reason) = match alert {
            Alert::EnemySighted => (wishes.enemy_sighted, PauseReason::Enemy),
            Alert::MineSighted => (wishes.mine_sighted, PauseReason::Mine),
            Alert::RoundOver => (wishes.end_of_round, PauseReason::RoundOver),
            Alert::MemberFallen => (wishes.party_killed, PauseReason::MemberFallen),
        };
        if is_wanted && self.by_itself.hear(reason) {
            self.pause(ui, reason);
        }
    }

    fn pause(&mut self, ui: &mut Ui, reason: PauseReason) {
        if !ui.is_paused {
            self.reason_to_pause = reason;
            ui.command(Command::SetPaused(true));
        }
    }

    /// Pauses the game when the player wants it, or lets it go on, and says so.
    fn show_pause(&mut self, ui: &mut Ui) {
        const BUTTON: &str = "TB_PAUSE";
        explain(ui, BUTTON, PAUSE, actions::PAUSE[0]);
        let is_paused = ui.is_paused;
        ui.hides_usual_hints();
        if is_paused && ui.game.minigame.is_none() {
            // There is time to read now.
            let texts = [(PadButton::X, PAUSE), (PadButton::Back, ROW[MAP].2), (PadButton::Start, ROW[OPTIONS].2)];
            for (button, text) in texts {
                let text = ui.string(text);
                ui.hint(button, text);
            }
        }
        // In a race one of the usual keys shifts the gears, and the key that opens the options pauses (K1 0x00621210).
        let (keys, button) = match ui.game.minigame {
            Some(_) => ([actions::PAUSE[0], actions::PAUSE_RACE], PadButton::Start),
            None => (actions::PAUSE, PadButton::X),
        };
        let by_key = keys.into_iter().any(|action| ui.action(action)) || ui.pad_pressed(button);
        if ui.toggle(BUTTON, is_paused).is_some() || by_key {
            if is_paused {
                ui.command(Command::SetPaused(false));
            } else {
                self.pause(ui, PauseReason::Player);
            }
            if (is_paused || !ui.teach(lessons::PAUSE)) && by_key {
                ui.play(Sound::ACTION);
            }
        }
        if is_paused && ui.is_top {
            let top = below_row(ui);
            ui.open_beside(Pause::new(self.reason_to_pause, top));
        } else if self.was_paused && !is_paused {
            self.reason_to_pause = PauseReason::Player;
        }
        self.was_paused = is_paused;
    }

    /// The row of buttons at the top, and the small map, which leads to the large one (K1 0x006883c0).
    fn show_row(&mut self, ui: &mut Ui) {
        let is_hidden = ui.program.settings.feedback.hide_quick_menu;
        if is_hidden {
            ui.hide(ROW_GROUND);
        }
        for (page, button, name) in ROW {
            explain(ui, button, name, keys::FIRST_PAGE + page as usize);
            if page == Page::Map {
                explain(ui, map::BUTTON, name, keys::FIRST_PAGE + page as usize);
            }
            if is_hidden {
                ui.hide(button);
            }
            if ui.pressed(button) {
                page.open(ui);
            }
        }
        if let Some(page) = menu::page_of_key(ui) {
            page.open(ui);
        }
        if ui.pressed(map::BUTTON) || ui.pad_pressed(PadButton::Back) {
            Page::Map.open(ui);
        }
        if ui.wants_back() || ui.pad_pressed(PadButton::Start) {
            Page::Options.open(ui);
            ui.teach(lessons::MENU);
        }
    }

    /// The buttons that let the others stay behind and the leader hide. Each asks first when it changes both.
    fn show_toggles(&mut self, ui: &mut Ui) {
        const SOLO: &str = "TB_SOLO";
        const HIDE: &str = "TB_STEALTH";
        if let Some(answer) = ui.answer()
            && let Some(question) = self.question.take()
            && answer == Answer::Yes
        {
            ui.command(Command::SetSolo { solo: question != Question::Follow });
            if question == Question::LeaveToHide {
                ui.command(Command::SetHiding(true));
            }
        }
        let playing = &ui.game.playing;
        explain(ui, SOLO, Both(48035, 48799), actions::SOLO);
        explain(ui, HIDE, 247.into(), actions::HIDE);
        let is_solo = playing.is_solo.unwrap_or(false);
        if playing.is_solo.is_none() {
            ui.hide(SOLO);
        } else if ui.toggle(SOLO, is_solo).is_some()
            || ui.action(actions::SOLO)
            || ui.pad_pressed(PadButton::RightTrigger)
        {
            self.ask(ui, if is_solo { Question::Follow } else { Question::Leave });
        }
        let Some(is_hiding) = playing.is_hiding else { return ui.hide(HIDE) };
        let is_asked = ui.action(actions::HIDE) || ui.pad_pressed(PadButton::LeftTrigger);
        if ui.toggle(HIDE, is_hiding).is_some() || is_asked {
            if is_solo || ui.game.party.len() < 2 {
                ui.command(Command::SetHiding(!is_hiding));
            } else {
                self.ask(ui, Question::LeaveToHide);
            }
        }
    }

    /// K1 0x0062e550.
    fn ask(&mut self, ui: &mut Ui, question: Question) {
        if ui.game.party.len() < 2 || !is_able(ui) {
            return ui.play(Sound::ERROR);
        }
        let text = match question {
            Question::Leave => 37889,
            Question::LeaveToHide => 37890,
            Question::Follow if ui.game.playing.is_hiding == Some(true) => 37892,
            Question::Follow => 37891,
        };
        let text = ui.string(text);
        ui.ask_meanwhile(text);
        self.question = Some(question);
    }

    /// The line at the top: what is said about a fight, or how to find out about keys (K1 0x006856e0).
    fn show_news(&mut self, ui: &mut Ui) {
        let (text, color, alpha) = match &ui.game.playing.fight {
            _ if ui.holds(keys::HELP) => (HELP, color::PLAIN, 1.0),
            Some(fight) => self.news.line(fight.news, ui.seconds),
            None => {
                self.news = News::default();
                return ui.hide(NEWS);
            }
        };
        let text = ui.string(text);
        ui.text(NEWS, text);
        // K2 writes everything in one color.
        ui.color(NEWS, Both(color.0, color::LIT.1));
        ui.alpha(NEWS, alpha);
    }

    /// The queue with its buttons (K1 0x006874c0, 0x0068a010).
    fn show_fight(&mut self, ui: &mut Ui) {
        let Some(FightView { queue, is_acting, .. }) = &ui.game.playing.fight else {
            for tag in FIGHT.iter().chain(&QUEUE).chain(&TAKE_BACK).chain([&DISENGAGE]) {
                if ui.has(tag) {
                    ui.hide(tag);
                }
            }
            self.block.forget_fight();
            return;
        };
        for (number, tag) in QUEUE.into_iter().enumerate() {
            match queue.get(number) {
                Some(picture) => ui.picture(tag, picture.as_str()),
                None => ui.hide(tag),
            }
        }
        if !is_acting {
            ui.alpha(QUEUE[0], WAITING);
        }
        for button in TAKE_BACK {
            explain(ui, button, Both(48456, 48800), actions::TAKE_BACK);
        }
        explain(ui, DISENGAGE, Both(48518, 109_864), actions::DISENGAGE);
        if TAKE_BACK.into_iter().any(|button| ui.pressed(button)) {
            ui.command(Command::TakeBackAction);
            ui.teach(lessons::TAKE_BACK);
        } else if ui.action(actions::TAKE_BACK) {
            ui.command(Command::TakeBackAction);
        }
        if ui.pressed(DISENGAGE) || ui.action(actions::DISENGAGE) {
            ui.command(Command::Disengage);
        }
    }

    /// The leader's slots, and the line over them, which grows upwards (K1 0x00686e20, 0x00685560).
    fn show_slots(&mut self, ui: &mut Ui) {
        let playing = &ui.game.playing;
        let is_able = is_able(ui);
        let mut described = None;
        for (number, controls) in slots(ui.game()).iter().enumerate() {
            let actions = &playing.actions[number];
            if ui.hovered().is_none_or(|tag| !controls.has(tag)) {
                let is_switch = |action| number >= STYLES || matches!(action, PlayerAction::Implant(_));
                self.slots[number].settle(actions, &playing.switched_on, is_switch);
            }
            match self.slots[number].show(ui, controls, actions, is_able) {
                Handled::Not => {}
                Handled::Turned => self.use_menu(ui),
                Handled::Pressed => self.use_slot(ui, target::SLOTS.len() + number),
            }
            let is_chosen = self.chosen == Some(target::SLOTS.len() + number);
            if is_chosen || ui.hovered().is_some_and(|tag| controls.has(tag)) {
                ui.light(controls.frame);
                described = self.slots[number].shown(actions);
            }
        }
        let line = match (self.reason.text(ui.seconds), described) {
            (Some((reason, alpha)), _) => Some((ui.string(reason).to_string(), alpha)),
            (None, Some(action)) => Some((title(ui, action), 1.0)),
            (None, None) => None,
        };
        let Some((text, alpha)) = line else {
            ui.hide(LINE);
            return ui.hide(LINE_GROUND);
        };
        let height = ui.text_height(LINE, &text);
        let line = ui.home(LINE);
        let line = Extent { top: line.top + line.height - height, height, ..line };
        ui.place(LINE, line);
        ui.place(LINE_GROUND, line);
        ui.text(LINE, text);
        ui.alpha(LINE, alpha);
    }

    /// The player went to another action in a slot with the mouse (K1 0x0068af70).
    fn use_menu(&mut self, ui: &mut Ui) {
        self.note.forget();
        if ui.program.settings.auto_pause.action_menu {
            self.pause(ui, PauseReason::Menu);
        }
        ui.teach(lessons::ARROWS);
    }

    /// The button that takes the weapons of the other pair into the leader's hands (K2 0x00754db0).
    fn show_switch(&mut self, ui: &mut Ui) {
        explain(ui, SWITCH, 49127.into(), SWITCH_KEY);
        self.switch_rest = (self.switch_rest - ui.seconds).max(0.0);
        let is_wanted = ui.pressed(SWITCH) || ui.action(SWITCH_KEY);
        if is_wanted
            && self.switch_rest == 0.0
            && let Some(leader) = ui.game.party.first()
        {
            self.switch_rest = SWITCH_REST;
            ui.command(Command::Act { action: PlayerAction::SwitchWeapons, target: leader.object });
        }
    }

    /// The player pressed a portrait: he gives somebody medicine, looks at the pages about the leader, or lets somebody else
    /// lead (K1 0x00688690, K2 0x00752050).
    fn use_portrait(&mut self, ui: &mut Ui, member: &MemberView) {
        let target = member.object;
        if let Some(medicine) = self.note.choose(ui, member) {
            if let Some(item) = medicine {
                ui.command(Command::Act { action: PlayerAction::Item(item), target });
            }
            return;
        }
        let is_leader = ui.game.party.first().is_some_and(|leader| leader.object == target);
        match member.mark {
            MemberMark::LevelUp if is_leader => Page::Character.open(ui),
            _ if is_leader => Page::Equipment.open(ui),
            MemberMark::Fallen => {}
            _ => ui.command(Command::Lead { member: target }),
        }
    }

    /// Lets the leader do what a slot shows: one of the three over the target, and then of its own (K1 0x00689610,
    /// 0x0068ad60).
    fn use_slot(&mut self, ui: &mut Ui, number: usize) {
        self.note.forget();
        let playing = &ui.game.playing;
        let leader = ui.game.party.first().map(|leader| leader.object).unwrap_or(ObjectId::INVALID);
        if let Some(own) = number.checked_sub(target::SLOTS.len()) {
            let Some(action) = self.slots[own].shown(&playing.actions[own]) else { return };
            // Somebody else may need the medicine (K2 0x0077c780).
            if ui.game() == Game::K2
                && own == MEDICINE
                && let PlayerAction::Item(item) = action.action
                && is_able(ui)
                && self.note.ask(ui, item)
            {
                ui.play(Sound::ACTION);
                return self.slots[own].flash();
            }
            match act(ui, action, leader) {
                Ok(()) => {
                    self.slots[own].flash();
                    self.reason.forget();
                    explain_action(ui, number, action.action);
                    if let Some(lesson) = self.note.tell(action) {
                        ui.teach(lesson);
                    }
                }
                Err(hindrance) => self.reason.say(hindrance),
            }
        } else if let Some((target, nearby)) = target_of(playing) {
            let slot = self.block.slot(nearby, number);
            let Some(action) = slot.shown(&target.actions[number]) else { return };
            match act(ui, action, target.object) {
                Ok(()) => {
                    slot.flash();
                    self.block.reason().forget();
                    self.begin(ui, number, action.action, nearby);
                }
                Err(hindrance) => self.block.reason().say(hindrance),
            }
        }
    }

    /// What lies over the world: the block and the marks, and what the pointer does there.
    fn show_target(&mut self, ui: &mut Ui) {
        let playing = &ui.game.playing;
        let target = target_of(playing);
        let lit = self.chosen.filter(|slot| *slot < target::SLOTS.len());
        match self.block.show(ui, target, lit, is_able(ui)) {
            Some(target::Pressed::Turned) => self.use_menu(ui),
            Some(target::Pressed::Slot(number)) => self.use_slot(ui, number),
            None => {}
        }
        if let Some((_, nearby)) = target {
            self.block.mark(ui, nearby);
        }
        // The name and the bar are as good as the target itself (K1 0x00684ed0).
        let hovered = ui.hovered().is_some_and(|tag| target::IS_TARGET.contains(&tag));
        let is_clicked = ui.clicked_beside() || target::IS_TARGET.into_iter().any(|tag| ui.pressed(tag));
        let pointed = if hovered { target.map(|(_, nearby)| nearby) } else { pointed(ui, &playing.nearby) };
        let Some(pointed) = pointed else { return };
        match target.filter(|(target, _)| target.object == pointed.object) {
            Some((target, _)) => {
                ui.cursor(cursor_for(target.usual));
                if is_clicked {
                    self.do_usual(ui);
                }
            }
            None => {
                ui.cursor(Cursor::Select);
                target::mark_pointed(ui, pointed);
                if is_clicked {
                    ui.command(Command::SetTarget(pointed.object));
                }
            }
        }
    }

    /// Lets the leader do to its target what a click on it does (K1 0x00620620).
    fn do_usual(&mut self, ui: &mut Ui) {
        let Some((target, nearby)) = target_of(&ui.game.playing) else { return };
        let Some(action) = target.usual.filter(|_| is_able(ui)) else { return ui.play(Sound::ERROR) };
        // K1 0x00616800.
        if action == PlayerAction::Attack && self.attacks > 0.0 && ui.teach(lessons::ATTACK_AGAIN) {
            return;
        }
        self.attacks = if action == PlayerAction::Attack { ATTACKS } else { 0.0 };
        ui.play(Sound::ACTION);
        ui.command(Command::Act { action, target: target.object });
        self.begin(ui, 0, action, nearby);
    }

    /// The leader begins to do something to its target.
    fn begin(&mut self, ui: &mut Ui, slot: usize, action: PlayerAction, nearby: &NearbyView) {
        let is_opening = matches!(action, PlayerAction::Open | PlayerAction::Unlock | PlayerAction::Bash);
        if is_opening && nearby.kind == NearbyKind::Door {
            self.by_itself.open_door();
        }
        explain_action(ui, slot, action);
    }

    /// Goes on to the next target or the one before (K1 0x00621210).
    fn aim(&mut self, ui: &mut Ui, backwards: bool) {
        ui.command(Command::NextTarget { backwards });
        if ui.program.settings.auto_pause.new_target && ui.game.playing.fight.is_some() {
            self.pause(ui, PauseReason::Target);
        }
    }

    /// The keys that have no button.
    fn use_keys(&mut self, ui: &mut Ui) {
        for (action, backwards) in [(actions::PREVIOUS_TARGET, true), (actions::NEXT_TARGET, false)] {
            if ui.repeats(action) {
                self.aim(ui, backwards);
            }
        }
        if ui.action(actions::NEXT_LEADER) || ui.pad_pressed(PadButton::Y) {
            ui.command(Command::NextLeader);
        }
        if ui.action(actions::USUAL) {
            self.do_usual(ui);
        }
        if ui.action(actions::FREE_LOOK) || ui.pad_pressed(PadButton::RightStick) {
            ui.command(Command::SetFreeLook(!ui.game.playing.is_free_look));
        }
        if ui.action(actions::FLOURISH) || ui.pad_pressed(PadButton::LeftStick) {
            ui.command(Command::Flourish);
        }
        if ui.action(actions::SAVE) {
            ui.send(ProgramCommand::QuickSave);
        }
        if ui.action(actions::LOAD) {
            ui.send(ProgramCommand::QuickLoad);
        }
    }

    /// A controller goes from slot to slot, and from action to action within one.
    fn use_controller(&mut self, ui: &mut Ui) {
        let playing = &ui.game.playing;
        let target = target_of(playing);
        let over = target.map(|(target, _)| &target.actions).into_iter().flatten();
        let slots: Vec<&Vec<ActionView>> = match target {
            Some(_) => over.chain(&playing.actions).collect(),
            None => [const { &Vec::new() }; 3].into_iter().chain(&playing.actions).collect(),
        };
        let filled = |slot: &usize| !slots[*slot].is_empty();
        self.chosen = self.chosen.filter(filled);
        let next = match self.chosen {
            _ if ui.pad_pressed(PadButton::Right) => (self.chosen.map_or(0, |slot| slot + 1)..slots.len()).find(filled),
            _ if ui.pad_pressed(PadButton::Left) => (0..self.chosen.unwrap_or(slots.len())).rev().find(filled),
            _ => None,
        };
        if next.is_some() {
            self.chosen = next;
            ui.play(Sound::ENTER);
        }
        for (button, backwards) in [(PadButton::LeftShoulder, true), (PadButton::RightShoulder, false)] {
            if ui.pad_pressed(button) {
                self.aim(ui, backwards);
            }
        }
        for (button, step) in [(PadButton::Up, -1), (PadButton::Down, 1)] {
            let Some(chosen) = self.chosen.filter(|_| ui.pad_pressed(button)) else { continue };
            match (chosen.checked_sub(target::SLOTS.len()), target) {
                (Some(own), _) => self.slots[own].turn(ui, slots[chosen], step),
                (None, Some((_, nearby))) => self.block.slot(nearby, chosen).turn(ui, slots[chosen], step),
                (None, None) => {}
            }
        }
        if ui.pad_pressed(PadButton::A) {
            match self.chosen {
                Some(chosen) => self.use_slot(ui, chosen),
                None => self.do_usual(ui),
            }
        }
        if ui.pad_pressed(PadButton::B) && self.chosen.take().is_none() && playing.fight.is_some() {
            ui.command(Command::TakeBackAction);
        }
    }
}
