use ke_frame::{MemberMark, MemberView, PersonView};

use crate::{Ui, play};

/// The two others of the party beside the leader, by the end of their tags.
pub(super) const OTHERS: [&str; 2] = ["2", "3"];

/// Shows whom a page of K2 is about: his name, classes and portrait stand at the foot of all of them (K2 0x00756b70).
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
        portrait: ke_formats::ResRef::new(&person.portrait).unwrap_or_default(),
        hit_points: person.hit_points.value,
        max_hit_points: person.max_hit_points,
        force_points: person.force_points.map_or(0, |points| points.value),
        max_force_points: person.max_force_points,
        mark: if person.can_level_up { MemberMark::LevelUp } else { MemberMark::default() },
        ..MemberView::default()
    }
}
