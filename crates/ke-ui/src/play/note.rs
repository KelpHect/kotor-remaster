use ke_frame::{ActionView, Lesson, MemberMark, MemberView, ObjectId, PlayerAction};

use super::party;
use crate::{Adjust, Extent, Frame, Ui, color};

/// The box over the leader's slots that K2 has (K2 0x0074b3f0). It says what the leader has just switched on, or asks who gets
/// some medicine.
#[derive(Debug, Default)]
pub(super) enum Note {
    /// It isn't there.
    #[default]
    Nothing,
    /// A text by its place in the table of all texts, and for how many seconds more it is there.
    Told(u32, f32),
    /// The player has to press the portrait of whoever gets this thing.
    WhoGets(ObjectId),
}

/// The control, which the program of the original makes itself, and those of the layout that it is made like.
const BOX: &str = "NOTE";
const LIKE: &str = "BTN_CLEARALL";
const GROUND: &str = "LBL_MOULDING3";
/// How tall the ground of the slots is in the layout, how tall the box, and how far it begins over the ground (K2 0x00747210).
const GROUND_HEIGHT: f32 = 68.0;
const HEIGHT: f32 = 96.0;
const OVER: f32 = 130.0;

const STAY: f32 = 4.0;

/// Texts by their places in the table of all texts.
mod texts {
    pub const PRESS_A_PORTRAIT: u32 = 124_446;
    pub const USE_ON: u32 = 124_447;
    pub const NOT_ON: u32 = 124_448;
    pub const CANCEL: u32 = 124_449;
    /// What an implant does, before the first of four.
    pub const IMPLANTS: u32 = 48437;
    /// The first form, and its row in `spells.2da`.
    pub const FORMS: u32 = 124_098;
    pub const FIRST_FORM: u32 = 258;
}

/// The column `itemtype` of `baseitems.2da` for a shield and for medicine that helps everybody.
const AT_ONCE: [i32; 2] = [20, 47];

/// What is said about something that the leader has switched on, and the lesson about it (K2 0x0077a280, 0x0077d120,
/// 0x0077d890).
fn about(action: &ActionView) -> Option<(u32, Option<Lesson>)> {
    // The last style has another picture for those who aren't Jedi.
    let is_grenadier = action.icon.as_str() == "ib_grenadier";
    let (text, lesson) = match action.action {
        PlayerAction::Implant(number) => (texts::IMPLANTS + u32::from(number), None),
        PlayerAction::Power(form) => (texts::FORMS + u32::from(form).checked_sub(texts::FIRST_FORM)?, None),
        PlayerAction::Style(9) => (123_708, Some(61)),
        PlayerAction::Style(11) => (123_710, Some(63)),
        PlayerAction::Style(12) => (123_711, Some(64)),
        PlayerAction::Style(13) if is_grenadier => (126_054, Some(66)),
        PlayerAction::Style(13) => (126_014, Some(65)),
        _ => return None,
    };
    Some((text, lesson.map(Lesson)))
}

/// A column of `baseitems.2da` for something that the party has.
fn of_kind(ui: &mut Ui, item: ObjectId, column: &str) -> Option<i32> {
    let menu = &ui.game.menu;
    let worn = menu.people.iter().flat_map(|person| &person.places).filter_map(|place| place.worn.as_ref());
    let base = menu.items.iter().chain(worn).find(|other| other.object == item)?.base;
    let table = ui.table("baseitems")?;
    table.int(base.into(), table.column(column))
}

/// Whether somebody can use a thing: kits are only for droids, and medicine only for all others.
fn can_use(ui: &mut Ui, member: &MemberView, item: ObjectId) -> bool {
    let person = ui.game.menu.people.iter().find(|person| person.object == member.object);
    let is_droid = person.is_some_and(|person| person.is_droid);
    match of_kind(ui, item, "droidorhuman") {
        Some(1) => !is_droid,
        Some(2) => is_droid,
        _ => true,
    }
}

impl Note {
    pub(super) fn adjust(layout: &mut Adjust) {
        layout.copy(LIKE, BOX);
        layout.fleeting(BOX);
    }

    /// Says what the leader has switched on. Gives back the lesson about it.
    pub(super) fn tell(&mut self, action: &ActionView) -> Option<Lesson> {
        let (text, lesson) = about(action)?;
        *self = Self::Told(text, STAY);
        lesson
    }

    /// Asks who gets some medicine, unless that is clear (K2 0x0077c780). Says whether it asks.
    pub(super) fn ask(&mut self, ui: &mut Ui, item: ObjectId) -> bool {
        let is_clear = ui.game.party.len() < 2 || of_kind(ui, item, "itemtype").is_some_and(|it| AT_ONCE.contains(&it));
        if !is_clear {
            *self = Self::WhoGets(item);
        }
        !is_clear
    }

    /// The player has pressed the portrait of somebody. Gives back whether the box was waiting for that, and what he gets if he
    /// can use it.
    pub(super) fn choose(&mut self, ui: &mut Ui, member: &MemberView) -> Option<Option<ObjectId>> {
        let Self::WhoGets(item) = *self else { return None };
        self.forget();
        Some(Some(item).filter(|item| can_use(ui, member, *item)))
    }

    /// The player does something else.
    pub(super) fn forget(&mut self) {
        *self = Self::Nothing;
    }

    pub(super) fn show(&mut self, ui: &mut Ui) {
        let leader = ui.game.party.first().map(|leader| leader.mark);
        if let Self::Told(_, left) = self {
            *left -= ui.seconds;
        }
        let is_over = match self {
            Self::Nothing => true,
            Self::Told(_, left) => *left <= 0.0,
            Self::WhoGets(_) => {
                matches!(leader, None | Some(MemberMark::Fallen | MemberMark::Debilitated)) || ui.pressed(BOX)
            }
        };
        if is_over {
            self.forget();
        }
        let text = match *self {
            Self::Nothing => return ui.hide(BOX),
            Self::Told(text, _) => ui.string(text).to_string(),
            Self::WhoGets(item) => {
                let words = match party::pointed(ui) {
                    None => ui.string(texts::PRESS_A_PORTRAIT).to_string(),
                    Some(member) => {
                        let can_use = can_use(ui, member, item);
                        let words = ui.string(if can_use { texts::USE_ON } else { texts::NOT_ON });
                        format!("{words} {}", ui.words(&member.name))
                    }
                };
                format!("{words}\n{}", ui.string(texts::CANCEL))
            }
        };
        let ground = ui.home(GROUND);
        let by = ground.height as f32 / GROUND_HEIGHT;
        let (over, height) = ((OVER * by) as i32, (HEIGHT * by) as i32);
        ui.place(BOX, Extent { top: ground.top - over, height, ..ground });
        ui.frame(BOX, Frame { plain: color::FRAME, strength: 1.0, lit: color::FRAME });
        ui.color(BOX, color::LIT);
        ui.text(BOX, text.trim());
    }
}
