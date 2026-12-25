//! Choosing who travels along: what a script asks for, and what comes of the player's answer.

use ke_formats::gff::Gender;
use ke_formats::{Game, ResRef};
use ke_frame::{ChoiceOfParty, CompanionView, ObjectId, Words};
use ke_reflect::Reflect;
use ke_script::{Action, Location, Text};

use super::{MOST, Party, known, lead_own, roster};
use crate::ai::Noticed;
use crate::content::Content;
use crate::object::Object;
use crate::script::{Ctx, Table};
use crate::world::World;

/// A choice of companions that a script has asked for. The game waits for the answer.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
#[reflect(name = "PartyChoice")]
pub struct Choice {
    /// Who has to come along.
    required: Vec<u8>,
    /// K2: whether the player can leave the party as it is.
    can_keep: bool,
    /// What runs when the player has chosen.
    script: ResRef,
}

/// Lets the player choose. Nothing happens while a companion is played (K1 0x0062dd20, K2 0x007cb920).
fn ask(ctx: &mut Ctx<'_>, script: &Text, required: [i32; 2], can_keep: bool) {
    let party = &ctx.world.party;
    if party.choice.is_some() || party.played.is_some() {
        return;
    }
    let required = required.into_iter().filter_map(|number| known(ctx, number));
    let mut required: Vec<u8> =
        required.filter(|companion| party.companions[usize::from(*companion)].available).collect();
    required.sort_unstable();
    required.dedup();
    let script = ResRef::from_bytes(script.as_bytes()).unwrap_or_default();
    ctx.world.clock.set_paused(true);
    ctx.world.party.choice = Some(Choice { required, can_keep, script });
}

/// The player has chosen who travels along from now on (K1 0x006be560, K2 0x0089fbd0).
///
/// In K1 the player's character leads as soon as he looks at the choice, in K2 only when somebody goes. Those who go stay as
/// they are now for the next time, like everybody else who can come along and is around.
pub(super) fn choose(ctx: &mut Ctx<'_>, wanted: &[u8]) {
    let choice = ctx.world.party.choice.take();
    let required = choice.as_ref().map(|choice| choice.required.as_slice()).unwrap_or_default();
    let chosen = allowed(&ctx.world.party, required, wanted);
    let joined = &ctx.world.party.joined;
    let mut leaving: Vec<u8> = joined.iter().copied().filter(|companion| !chosen.contains(companion)).collect();
    let mut coming: Vec<u8> = chosen.iter().copied().filter(|companion| !joined.contains(companion)).collect();
    leaving.sort_unstable();
    coming.sort_unstable();

    if ctx.content.game() == Game::K1 || !leaving.is_empty() {
        lead_own(ctx);
    }
    for companion in 0..ctx.world.party.companions.len() as u8 {
        roster::store(ctx.world, companion);
    }
    for companion in &leaving {
        roster::remove_member(ctx, *companion);
    }
    for companion in coming {
        bring_along(ctx.world, ctx.content, companion);
    }
    for companion in leaving {
        roster::dismiss(ctx.world, companion);
    }
    if let Some(choice) = choice {
        go_on(ctx, &choice, true);
    }
}

/// The player leaves the screen, and the party stays as it is.
pub(super) fn keep(ctx: &mut Ctx<'_>) {
    match ctx.world.party.choice.clone() {
        Some(choice) if choice.can_keep => {
            ctx.world.party.choice = None;
            go_on(ctx, &choice, false);
        }
        // He has looked at it, see [`choose`].
        None if ctx.content.game() == Game::K1 => lead_own(ctx),
        _ => {}
    }
}

/// The game goes on, and the script hears of it, on no object. In K2 it can ask whether the player has chosen.
fn go_on(ctx: &mut Ctx<'_>, choice: &Choice, has_chosen: bool) {
    ctx.world.clock.set_paused(false);
    if ctx.content.game() == Game::K2 {
        ctx.world.run_script_variable = has_chosen.into();
    }
    if !choice.script.is_empty() {
        ctx.run(choice.script, ObjectId::INVALID);
    }
}

/// Who comes along when the player wants these: those who have to first. Without such it is the members whom the player can't
/// send away, because he couldn't choose them again.
fn allowed(party: &Party, required: &[u8], wanted: &[u8]) -> Vec<u8> {
    let can_choose =
        |companion: &u8| party.companions.get(usize::from(*companion)).is_some_and(|it| it.can_be_chosen());
    let mut chosen = if required.is_empty() {
        party.joined.iter().copied().filter(|companion| !can_choose(companion)).collect()
    } else {
        required.to_vec()
    };
    for companion in wanted {
        if can_choose(companion) && !chosen.contains(companion) {
            chosen.push(*companion);
        }
    }
    chosen.truncate(MOST);
    chosen
}

/// Lets a companion join beside the player's character, who knows it at once.
fn bring_along(world: &mut World, content: &Content, companion: u8) {
    let player = world.party.player;
    let Some(object) = world.objects.get(player) else { return };
    let place = Location { position: object.position(), orientation: object.orientation };
    let id = roster::spawn(world, content, companion, Some(place));
    roster::add_member(world, content, companion, id);
    if let Some(player) = world.objects.get_mut(player).and_then(Object::creature_mut)
        && player.routine.senses.of(id).is_none()
    {
        player.routine.senses.remember(Noticed { creature: id, seen: true, heard: true });
    }
}

/// What the screen for the choice shows of a script's wishes.
pub(crate) fn view(party: &Party) -> Option<ChoiceOfParty> {
    let Choice { required, can_keep, script: _ } = party.choice.as_ref()?;
    Some(ChoiceOfParty { required: required.clone(), can_keep: *can_keep })
}

/// Everybody who can come along, by number.
pub(crate) fn companions(world: &World, content: &Content) -> Vec<Option<CompanionView>> {
    let count = super::count(content.game());
    let all = world.party.companions.iter().zip(0..).take(count);
    all.map(|(companion, number)| {
        let there = world.objects.get(companion.object);
        let object = there.or(companion.stored.as_ref().map(|stored| &*stored.creature));
        let object = object.filter(|_| companion.available)?;
        let creature = object.creature()?;
        Some(CompanionView {
            name: Words::Own(content.code_page().decode(object.full_name(content, Gender::Male).as_bytes())),
            portrait: String::new(),
            class: creature.sheet.current_class().map_or(0, |levels| levels.class.0),
            level: creature.sheet.level(),
            alignment: creature.sheet.alignment.value() as u8,
            is_selectable: companion.can_be_chosen(),
            is_member: world.party.joined.contains(&number),
        })
    })
    .collect()
}

pub(crate) fn register(table: &mut Table) {
    table.k1(Action::ShowPartySelectionGUI, |ctx: &mut Ctx<'_>, script: Text, first: i32, second: i32| {
        ask(ctx, &script, [first, second], false);
    });
    table.k2(
        Action::ShowPartySelectionGUI,
        |ctx: &mut Ctx<'_>, script: Text, first: i32, second: i32, can_keep: bool| {
            ask(ctx, &script, [first, second], can_keep);
        },
    );
}
