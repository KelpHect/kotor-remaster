//! How the leader of K2 fights when nobody tells it what to do, for a slot of the display.

use ke_formats::ResRef;
use ke_frame::{ActionView, PlayerAction, Words};

use crate::content::Content;
use crate::object::Creature;
use crate::world::World;

/// Fights whoever is near. Whoever has a way that isn't offered goes on in this one (K2 0x0077a9e0).
const AGGRESSIVE: u16 = 9;
/// Helps the others, which looks different for Jedi.
const SUPPORT: u16 = 13;

/// The ways that are offered, with their pictures.
const OFFERED: [(u16, &str); 4] =
    [(AGGRESSIVE, "ib_aggressive"), (11, "ib_ranged"), (12, "ib_stationary"), (SUPPORT, "ib_jedisupport")];
/// The picture and the name of the last one for everybody else.
const GRENADIER: (&str, u32) = ("ib_grenadier", 126_053);

/// How a creature fights now.
pub(crate) fn now(creature: &Creature) -> u16 {
    let style = creature.membership.style;
    if OFFERED.iter().any(|(offered, _)| *offered == style) { style } else { AGGRESSIVE }
}

/// The ways in which the leader can fight by itself, in the order of `aiscripts.2da` (K2 0x0077a9e0).
pub(crate) fn offers(world: &World, content: &Content) -> Vec<ActionView> {
    let leader = world.objects.get(world.party.leader()).and_then(|leader| leader.creature());
    let (Some(leader), Some(table)) = (leader, content.table("aiscripts")) else { return Vec::new() };
    let class = leader.sheet.current_class().and_then(|class| content.rules()?.class(class.class));
    let is_jedi = class.is_some_and(|class| class.uses_force);
    let [name, state] = ["name_strref", "aistate"].map(|column| table.column(column));
    let offer = |row| {
        let style = u16::try_from(table.int(row, state)?).ok()?;
        let (_, icon) = OFFERED.iter().find(|(offered, _)| *offered == style)?;
        let (icon, name) =
            if style == SUPPORT && !is_jedi { GRENADIER } else { (*icon, u32::try_from(table.int(row, name)?).ok()?) };
        let (action, name) = (PlayerAction::Style(style), Words::Number(name));
        Some(ActionView { action, name, icon: ResRef::new(icon)?, count: 1, hindrance: None })
    };
    (0..table.rows()).filter_map(offer).collect()
}
