//! The party: who leads it, whether the others follow, who comes along, what they learn and where they go.

use ke_frame::{Command, ObjectId, PartyCommand, PlanetCommand, VisitView};
use ke_game::object::Object;
use ke_game::party::Companion;
use ke_game::{World, growth, view};

use super::{Hands, Progress, Sight, wait};

/// Lets another member lead: a companion by its number, or the player's own character.
pub(super) fn lead(companion: Option<i32>, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
    let party = &sight.world.party;
    let member: Option<ObjectId> = match companion {
        None => Some(party.player),
        Some(number) => {
            let companion = usize::try_from(number).ok().and_then(|number| party.companions.get(number));
            companion.map(|companion| companion.object).filter(|companion| party.contains(*companion))
        }
    };
    let Some(member) = member else { return Progress::Failed("this companion isn't in the party".to_owned()) };
    if party.leader() == member {
        return Progress::Done(String::new());
    }
    if elapsed == 0.0 {
        hands.give(Command::Lead { member });
    }
    wait(Err("the game doesn't allow it".to_owned()), elapsed, 1.0)
}

/// Lets the others wait, or follow again.
pub(super) fn go_alone(solo: bool, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
    if sight.world.party.solo == solo {
        return Progress::Done(String::new());
    }
    if elapsed == 0.0 {
        hands.give(Command::SetSolo { solo });
    }
    wait(Err("the game doesn't allow it".to_owned()), elapsed, 1.0)
}

/// Takes every level that the leader has the experience for, with the choices that the game recommends.
pub(super) fn level_up(is_optional: bool, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
    let leader = sight.leader();
    let can = growth::can_level_up(sight.world, sight.content, leader);
    let is_first = elapsed == 0.0;
    if can && is_first {
        hands.give(Command::Party(PartyCommand::LevelUp(leader)));
        return Progress::Going;
    }
    if can {
        return Progress::Failed("the game doesn't give the level".to_owned());
    }
    if is_first && !is_optional {
        return Progress::Failed("the experience isn't enough for a level".to_owned());
    }
    let creature = sight.world.objects.get(leader).and_then(Object::creature);
    Progress::Done(format!("level {}", creature.map_or(0, |creature| creature.sheet.level())))
}

/// The number of a companion with this tag, whether it is here or waits somewhere.
fn number_of(world: &World, tag: &str) -> Option<u8> {
    let has_tag = |object: &Object| object.tag().as_bytes().eq_ignore_ascii_case(tag.as_bytes());
    let is_it = |companion: &Companion| {
        let here = world.objects.get(companion.object);
        here.or(companion.stored.as_ref().map(|stored| &*stored.creature)).is_some_and(has_tag)
    };
    world.party.companions.iter().position(is_it).and_then(|number| u8::try_from(number).ok())
}

/// Chooses who comes along when the game asks for that. Without any names those stay who travel along already.
pub(super) fn choose(tags: &[String], timeout: f32, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
    let Sight { world, content, output } = sight;
    let Some(choice) = view(world, content, output).menu.choice.clone() else {
        return wait(Err("the game doesn't ask who comes along".to_owned()), elapsed, timeout);
    };
    let mut chosen = Vec::new();
    for tag in tags {
        let Some(number) = number_of(world, tag) else { return Progress::Failed(format!("nobody knows {tag}")) };
        chosen.push(number);
    }
    if tags.is_empty() {
        chosen.extend(world.party.joined());
    }
    chosen.extend(choice.required.iter().filter(|number| !chosen.contains(number)).copied().collect::<Vec<_>>());
    let detail = format!("{chosen:?} come along");
    hands.give(Command::Party(PartyCommand::Choose(chosen)));
    Progress::Done(detail)
}

/// Travels to a planet when the map of the galaxy is open, or only lists those that the party can go to.
pub(super) fn travel(planet: Option<i32>, timeout: f32, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> Progress {
    let Sight { world, content, output } = sight;
    let visit = view(world, content, output).visit;
    let Some(VisitView::GalaxyMap(map)) = visit.as_deref() else {
        return wait(Err("the map of the galaxy isn't open".to_owned()), elapsed, timeout);
    };
    let open = map.planets.iter().zip(0..).filter(|(planet, _)| planet.is_known && planet.is_open);
    let open: Vec<u8> = open.map(|(_, row)| row).collect();
    let detail = format!("the party can go to {open:?}");
    let Some(planet) = planet else { return Progress::Done(detail) };
    match u8::try_from(planet).ok().filter(|planet| open.contains(planet)) {
        Some(planet) => {
            hands.give(Command::Planet(PlanetCommand::Choose(planet)));
            hands.give(Command::Planet(PlanetCommand::Travel));
            Progress::Done(String::new())
        }
        None => Progress::Failed(detail),
    }
}
