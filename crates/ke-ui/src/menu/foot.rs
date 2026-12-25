//! What stands at the foot of all pages of K2: whom the page is about, and the two others of the party (K2 0x00756b70).
//!
//! The bar has these controls. Some pages have others with the same tags.

use ke_formats::ResRef;
use ke_frame::{MemberMark, MemberView, PersonView};

use super::Page;
use super::people::{self, People};
use crate::{Ui, keys, play};

/// The others by the end of their tags.
const OTHERS: [&str; 2] = ["2", "3"];

/// Says that this page changes the party in another way.
const CHOOSE_ABOVE: u32 = 119_903;

/// Shows the leader and the others, one of whom takes the lead when the player presses his portrait or the key for that. On
/// the page for equipment the key means something else at times, so that one asks for it itself.
pub(super) fn run(ui: &mut Ui, page: Page) {
    if let Some(leader) = People::default().person(ui) {
        show(ui, leader);
    }
    if page != Page::Equipment && ui.action(keys::CHANGE_LEADER) && !ui.is_shift_down {
        people::lead(ui, 1);
    }
    let name = ui.string(people::CHANGE);
    for (number, end) in (1..).zip(OTHERS) {
        let [face, ground, level_up, button] =
            ["LBL_CHAR", "LBL_BACK", "LBL_LEVELUP", "BTN_CHANGE"].map(|tag| format!("top/{tag}{end}"));
        let Some(member) = ui.game.party.get(number) else {
            [face, ground, level_up, button].iter().for_each(|tag| ui.hide(tag));
            continue;
        };
        ui.picture(&face, member.portrait.as_str());
        if member.mark != MemberMark::LevelUp {
            ui.hide(&level_up);
        }
        let whose = ui.words(&member.name);
        ui.name(&button, format!("{name}: {whose}"));
        let explanation = if number == 1 { ui.with_key(&name, keys::CHANGE_LEADER) } else { name.to_string() };
        ui.tooltip(&button, explanation);
        if ui.pressed(&button) && page == Page::Messages {
            let text = ui.string(CHOOSE_ABOVE);
            ui.tell(text);
        } else if ui.pressed(&button) {
            people::lead(ui, number);
        }
    }
}

/// Shows whom the page is about: his name, his classes, and his portrait with its bars.
pub(super) fn show(ui: &mut Ui, person: &PersonView) {
    let name = ui.words(&person.name);
    ui.text("LBL_CHARNAME", name);
    let classes = ui.table("classes");
    for number in 1..=2 {
        let line = person.classes.get(number - 1);
        let name = line.and_then(|line| {
            let table = classes.as_ref()?;
            Some(ui.string(table.int(line.class.into(), table.column("name"))? as u32))
        });
        ui.text(&format!("LBL_TOP_CLASS{number}"), name.unwrap_or_default());
        ui.text(&format!("LBL_TOP_CLASS{number}LEVEL"), line.map(|line| line.level.to_string()).unwrap_or_default());
    }
    let member = ui.game.party.iter().find(|member| member.object == person.object);
    let member = member.cloned().unwrap_or_else(|| stay_at_home(person));
    play::show_leader(ui, &member);
}

/// What there is to see of somebody who isn't in the party.
fn stay_at_home(person: &PersonView) -> MemberView {
    MemberView {
        object: person.object,
        portrait: ResRef::new(&person.portrait).unwrap_or_default(),
        hit_points: person.hit_points.value,
        max_hit_points: person.max_hit_points,
        force_points: person.force_points.map_or(0, |points| points.value),
        max_force_points: person.max_force_points,
        mark: if person.can_level_up { MemberMark::LevelUp } else { MemberMark::default() },
        ..MemberView::default()
    }
}
