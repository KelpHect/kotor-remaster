use ke_formats::Game;
use ke_frame::{Command, MemberMark, MemberView};

use crate::{Extent, Spot, Ui, color};

/// The controls of a portrait.
struct Portrait {
    button: &'static str,
    face: &'static str,
    health: &'static str,
    force: &'static str,
    ground: &'static str,
    level_up: [&'static str; 2],
    debilitated: &'static str,
    fallen: &'static str,
    helping: &'static str,
    hindering: &'static str,
}

macro_rules! portrait {
    ($part:literal, $number:literal) => {
        Portrait {
            button: concat!($part, "BTN_CHAR", $number),
            face: concat!($part, "LBL_CHAR", $number),
            health: concat!($part, "PB_VIT", $number),
            force: concat!($part, "PB_FORCE", $number),
            ground: concat!($part, "LBL_BACK", $number),
            level_up: [concat!($part, "LBL_LVLUPBG", $number), concat!($part, "LBL_LEVELUP", $number)],
            debilitated: concat!($part, "LBL_DEBILATATED", $number),
            fallen: concat!($part, "LBL_DISABLE", $number),
            helping: concat!($part, "LBL_CMBTEFCTINC", $number),
            hindering: concat!($part, "LBL_CMBTEFCTRED", $number),
        }
    };
}

const PORTRAITS: [Portrait; 3] = [portrait!("", 1), portrait!("", 2), portrait!("", 3)];

/// The one that the pages of K2's menu have at their foot.
const AT_THE_FOOT: Portrait = portrait!("top/", 1);

/// The names of the bars, by their places in the table of all texts.
const HEALTH: u32 = 1061;
const FORCE: u32 = 1060;

/// What the player wants of the party.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pressed {
    /// The pages about the leader, who can choose what it learns on its next level.
    LevelUp,
    /// The pages about the leader.
    Leader,
}

/// Shows the party with its bars and marks (K1 0x00687860, 0x006867f0).
///
/// A member that has fallen has no mark: the originals have a picture for it, but look for its control under another name than
/// the layouts give it.
pub(super) fn show(ui: &mut Ui) -> Option<Pressed> {
    let party = &ui.game.party;
    let mut pressed = None;
    for (place, portrait) in PORTRAITS.iter().enumerate() {
        // Of two members the second one has the place of the third.
        let number = match (party.len(), place) {
            (2, 1) => None,
            (2, 2) => Some(1),
            _ => Some(place),
        };
        let Some(member) = number.and_then(|number| party.get(number)) else {
            hide(ui, portrait);
            continue;
        };
        show_member(ui, portrait, member, place == 0);
        if ui.pressed(portrait.button) {
            // K1 0x00688690.
            match member.mark {
                MemberMark::LevelUp if place == 0 => pressed = Some(Pressed::LevelUp),
                _ if place == 0 => pressed = Some(Pressed::Leader),
                MemberMark::Fallen => {}
                _ => ui.command(Command::Lead { member: member.object }),
            }
        }
    }
    pressed
}

fn hide(ui: &mut Ui, portrait: &Portrait) {
    let Portrait { button, face, health, force, ground, debilitated, fallen, helping, hindering, .. } = portrait;
    for tag in [button, face, health, force, ground, debilitated, fallen, helping, hindering] {
        ui.hide(tag);
    }
    hide_level_up(ui, portrait);
}

/// Hides the sign that somebody can go up a level. Its ground is only in the layouts of K1.
fn hide_level_up(ui: &mut Ui, portrait: &Portrait) {
    for tag in portrait.level_up {
        if ui.has(tag) {
            ui.hide(tag);
        }
    }
}

/// Shows somebody with its bars and marks at the foot of a page of K2's menu (K2 0x00756b70).
pub(crate) fn show_leader(ui: &mut Ui, member: &MemberView) {
    show_face(ui, &AT_THE_FOOT, member, true);
}

fn show_member(ui: &mut Ui, portrait: &Portrait, member: &MemberView, is_leader: bool) {
    let name = ui.words(&member.name);
    ui.name(portrait.button, name);
    show_face(ui, portrait, member, is_leader);
}

fn show_face(ui: &mut Ui, portrait: &Portrait, member: &MemberView, is_leader: bool) {
    ui.picture(portrait.face, member.portrait.as_str());
    ui.progress(portrait.health, member.hit_points, member.max_hit_points);
    // K1 has a picture for each, K2 a color (K2 0x0074f940).
    match (ui.game(), member.is_poisoned) {
        (Game::K1, true) => ui.picture(portrait.health, "greenfill"),
        (Game::K1, false) => ui.picture(portrait.health, "redfill"),
        (Game::K2, true) => ui.color(portrait.health, color::REFUSED),
        (Game::K2, false) => ui.color(portrait.health, color::HEALING),
    }
    // Whoever can't use the Force has an empty bar.
    ui.progress(portrait.force, member.force_points, member.max_force_points.max(1));
    let [health, force] = [HEALTH, FORCE].map(|name| ui.string(name));
    ui.name(portrait.health, health);
    ui.name(portrait.force, force);

    if member.mark == MemberMark::LevelUp {
        ui.pulse(portrait.level_up[1]);
    } else {
        hide_level_up(ui, portrait);
    }
    if member.mark != MemberMark::Debilitated {
        ui.hide(portrait.debilitated);
    }
    // The signs for effects lie in stacks instead.
    for tag in [portrait.fallen, portrait.helping, portrait.hindering] {
        ui.hide(tag);
    }
    if let MemberMark::Effects { helping, hindering } = member.mark {
        for (count, tag, picture, goes_down) in [
            (helping, portrait.helping, "lbl_micomeff02", true),
            (hindering, portrait.hindering, "lbl_micomeff01", false),
        ] {
            let (face, sign) = (ui.home(portrait.face), ui.home(tag));
            for place in stack(face, sign, count, goes_down, is_leader) {
                ui.draw(picture, Spot { window: Some(face), level: 0, ..place.into() });
            }
        }
    }
}

/// Where the signs for effects lie on a portrait (K1 0x00685330): in a stack around the place of the layout. From five on
/// they begin at the edge, closer to each other. Those that help go down and the others up.
fn stack(face: Extent, sign: Extent, count: u8, goes_down: bool, is_leader: bool) -> impl Iterator<Item = Extent> {
    let count = i32::from(count.min(if is_leader { 9 } else { 5 }));
    let step = match count {
        _ if !is_leader => 5,
        ..=5 => 10,
        6 => 8,
        7 => 7,
        8 => 6,
        _ => 5,
    };
    let up = move |way: i32| if goes_down { way } else { -way };
    let mut top = if count < 5 {
        sign.top - up(step / 2 * (count - 1))
    } else if goes_down {
        face.top + 1
    } else {
        face.top + face.height - if is_leader { 16 } else { 8 } - 1
    };
    (0..count).map(move |number| {
        let place = Extent { top, ..sign };
        // A stack of seven or eight fits only when two of its steps are shorter.
        let shorter = i32::from((count == 7 || count == 8) && (number == 0 || number == 2));
        top += up(step - shorter);
        place
    })
}
