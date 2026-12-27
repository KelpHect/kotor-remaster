//! The party: who leads it, whether the others follow, who comes along, what they learn and where they go.

use ke_frame::{Command, ObjectId, PartyCommand, PlanetCommand, VisitView};
use ke_game::object::Object;
use ke_game::party::Companion;
use ke_game::{World, combat, growth, view};
use ke_math::Vec3;

use super::walk::{Stride, Walk};
use super::{Hands, Progress, Sight, wait};

/// Fetches a companion who doesn't come along. In the original somebody who stands around can keep a companion where it is
/// for as long as both stay there, and a person has to lead it past him.
#[derive(Debug, Default)]
pub(super) struct Fetching {
    /// The companions who stay behind, where that is, and since when, in seconds.
    behind: Vec<(ObjectId, Vec3, f32)>,
    /// Who led the party, and the way of the one who leads it meanwhile.
    walk: Option<(ObjectId, Box<Walk>)>,
    /// When that began, in seconds.
    since: f32,
    /// Whom the player has fetched.
    fetched: Vec<ObjectId>,
}

impl Fetching {
    /// Whether somebody is being fetched now.
    pub(super) fn go_on(&mut self, sight: Sight<'_>, hands: &mut Hands, elapsed: f32) -> bool {
        /// How near the companion comes to the others, in metres.
        const NEAR: f32 = 5.0;
        /// How long the game may take to change the leader, and the player to bring the companion, in seconds.
        const CHANGE: f32 = 1.0;
        const PATIENCE: f32 = 120.0;
        if let Some((leader, walk)) = &mut self.walk {
            let spent = elapsed - self.since;
            if sight.leader() == *leader {
                if spent > CHANGE {
                    // The game doesn't allow it.
                    self.walk = None;
                }
                return self.walk.is_some();
            }
            if spent <= PATIENCE && walk.go_on(sight, hands, elapsed) == Stride::Going {
                return true;
            }
            hands.give(Command::Lead { member: *leader });
            (self.walk, self.behind) = (None, Vec::new());
            return true;
        }
        let Some(straggler) = self.straggler(sight, elapsed) else { return false };
        self.fetched.push(straggler);
        self.since = elapsed;
        self.walk = Some((sight.leader(), Box::new(Walk::to(sight.place(), NEAR))));
        hands.give(Command::Lead { member: straggler });
        true
    }

    /// Whom the player has fetched, for the report.
    pub(super) fn report(&self, sight: Sight<'_>) -> String {
        let tags =
            self.fetched.iter().filter_map(|id| sight.world.objects.get(*id)).map(|object| object.tag().to_string());
        let tags = tags.collect::<Vec<_>>().join(", ");
        if tags.is_empty() { tags } else { format!("fetched {tags}") }
    }

    /// Somebody who has been far away for a while without coming any nearer.
    fn straggler(&mut self, sight: Sight<'_>, elapsed: f32) -> Option<ObjectId> {
        /// How far away, in metres, and for how long, in seconds.
        const FAR: f32 = 25.0;
        const PATIENCE: f32 = 8.0;
        let Sight { world, .. } = sight;
        let place = |id: ObjectId| world.objects.get(id).map(Object::position);
        let is_behind = |id: &ObjectId| {
            let is_far = place(*id).is_some_and(|place| place.distance(sight.place()) > FAR);
            is_far && !world.party.solo && !self.fetched.contains(id) && !combat::is_out(world, *id)
        };
        let behind: Vec<ObjectId> = world.party.members().iter().copied().filter(is_behind).collect();
        self.behind.retain(|(id, at, _)| behind.contains(id) && place(*id).is_some_and(|now| now.distance(*at) < 1.0));
        for id in behind {
            if !self.behind.iter().any(|(known, ..)| *known == id) {
                self.behind.extend(place(id).map(|place| (id, place, elapsed)));
            }
        }
        self.behind.iter().find(|(.., since)| elapsed - since > PATIENCE).map(|(id, ..)| *id)
    }
}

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
