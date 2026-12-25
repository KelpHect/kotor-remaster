//! Who is whose friend or enemy.

use ke_formats::{Fac, Game, TwoDa};
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::Action;

use crate::ai;
use crate::combat;
use crate::object::{Object, ObjectType, Objects, by_rules};
use crate::party::Party;
use crate::script::{Ctx, Table};
use crate::world::World;

/// The faction of the player and the party.
pub const PLAYER: i32 = 0;
/// A standing up to this makes an enemy (K1 0x00537ce0).
pub const ENEMY: i32 = 10;
/// A standing from this on makes a friend.
pub const FRIEND: i32 = 90;
/// The standing of those who have nothing to do with each other.
const NEUTRAL: i32 = 50;

/// What the factions think of each other, from 0 to 100.
#[derive(Clone, Debug, Default, PartialEq, Reflect)]
pub struct Factions {
    /// One row for each faction that is judged. It has the opinions of all judges but the player.
    standings: Vec<u8>,
    /// How many factions there are besides the player's.
    others: u32,
    /// The creatures that have changed their faction, the last one last. In their new factions they stand behind those who
    /// were there from the start.
    newcomers: Vec<ObjectId>,
    /// Where `GetNextFactionMember` goes on. The original has one for each faction.
    cursor: u32,
}

impl Factions {
    /// The standings at the start of a campaign, from `repute.2da` (K1 0x0052b9e0). A row says how the others think of a
    /// faction. Its first column has the name, so the player's faction has a row but no column.
    pub fn read(table: &TwoDa) -> Self {
        let columns = &table.columns()[1..];
        let others = columns.len().min(table.rows().saturating_sub(1));
        let standing =
            |row: usize, column: &String| table.int(row, table.column(column)).unwrap_or(100).clamp(0, 100) as u8;
        let rows = 0..=others;
        let standings = rows.flat_map(|row| columns[..others].iter().map(move |column| standing(row, column)));
        Self { standings: standings.collect(), others: others as u32, newcomers: Vec::new(), cursor: 0 }
    }

    /// How many factions there are besides the player's.
    pub(crate) fn others(&self) -> u32 {
        self.others
    }

    /// Whether this is a faction besides the player's.
    fn is_other(&self, faction: i32) -> bool {
        u32::try_from(faction).is_ok_and(|faction| (1..=self.others).contains(&faction))
    }

    /// Changes what the faction `by` thinks of the faction `of` (K1 0x0052b3d0). There is no opinion of the player's to
    /// change: it is the one about the player.
    fn set_standing(&mut self, of: i32, by: i32, standing: i32) {
        if !self.is_other(by) || of != PLAYER && !self.is_other(of) {
            return;
        }
        let place = of as usize * self.others as usize + by as usize - 1;
        if let Some(old) = self.standings.get_mut(place) {
            *old = standing.clamp(0, 100) as u8;
        }
    }

    /// The standings in a saved game, which leaves out everybody who is somebody's best friend (K1 0x0052bbe0).
    pub(crate) fn from_save(file: &Fac) -> Self {
        let others = file.factions.len().saturating_sub(1);
        let mut standings = vec![100; (others + 1) * others];
        for reputation in &file.reputations {
            let (of, by) = (reputation.of as usize, reputation.with as usize);
            if of <= others && (1..=others).contains(&by) {
                standings[of * others + by - 1] = reputation.value;
            }
        }
        Self { standings, others: others as u32, newcomers: Vec::new(), cursor: 0 }
    }

    /// What the faction `by` thinks of the faction `of` (K1 0x0052b420). The player's opinion and the opinion about the
    /// player are the same number.
    pub fn standing(&self, of: i32, by: i32) -> i32 {
        let (row, column) = match (self.is_other(of), self.is_other(by)) {
            (_, true) => (of, by),
            (true, false) => (by, of),
            (false, false) => return NEUTRAL,
        };
        let place = i64::from(row) * i64::from(self.others) + i64::from(column) - 1;
        usize::try_from(place)
            .ok()
            .and_then(|place| self.standings.get(place))
            .map_or(NEUTRAL, |standing| i32::from(*standing))
    }
}

/// What the object `by` thinks of the object `of`, from 0 to 100 (K1 0x0057cb80).
///
/// Among creatures all members of the party count as the player's faction and like each other (K1 0x00513ff0). A door or
/// another thing is judged by the faction that a companion had before.
pub fn reputation(objects: &Objects, party: &Party, factions: &Factions, of: ObjectId, by: ObjectId) -> i32 {
    let find = |id: ObjectId| objects.get(id).filter(|object| has_faction(object.object_type()));
    let (Some(judged), Some(judge)) = (find(of), find(by)) else { return NEUTRAL };
    if of == by {
        return 100;
    }
    if judged.creature().is_none() {
        return factions.standing(judged.faction, judge.faction);
    }
    match (party.contains(of), party.contains(by)) {
        (true, true) => 100,
        (true, false) => factions.standing(PLAYER, judge.faction),
        (false, true) => factions.standing(judged.faction, PLAYER),
        (false, false) => factions.standing(judged.faction, judge.faction),
    }
}

/// The creatures of a faction, in the order in which they joined it.
fn members(world: &World, faction: i32) -> Vec<&Object> {
    let newcomers = &world.factions.newcomers;
    let old = world.objects.of_type(ObjectType::Creature).filter(|creature| !newcomers.contains(&creature.id()));
    let new = newcomers.iter().filter_map(|id| world.objects.get(*id));
    old.chain(new).filter(|creature| creature.faction == faction).collect()
}

/// Puts a creature into another faction (K1 0x005bfa70). Nothing happens when it is there already.
pub fn join(world: &mut World, id: ObjectId, faction: i32) {
    let Some(creature) = world.objects.get_mut(id).filter(|object| object.creature().is_some()) else { return };
    if creature.faction == faction {
        return;
    }
    creature.faction = faction;
    let objects = &world.objects;
    world.factions.newcomers.retain(|other| *other != id && objects.contains(*other));
    world.factions.newcomers.push(id);
}

fn has_faction(kind: ObjectType) -> bool {
    use ObjectType::{Creature, Door, Encounter, Placeable, Trigger};
    matches!(kind, Creature | Door | Encounter | Placeable | Trigger)
}

pub(crate) fn register(table: &mut Table) {
    register_members(table);
    table.add(Action::ChangeFaction, change_faction);
    table.add(Action::ChangeToStandardFaction, change_to_standard_faction);
    table.add(Action::ChangeFactionByFaction, change_faction_by_faction);
    table.add(Action::AdjustReputation, adjust_reputation);
    table.add(Action::GetFactionEqual, |ctx: &mut Ctx<'_>, first: ObjectId, second: ObjectId| {
        let faction = |id: ObjectId| {
            let object = ctx.world.objects.get(id).filter(|object| has_faction(object.object_type()));
            object.map(|object| object.faction)
        };
        faction(first).is_some_and(|first| faction(second) == Some(first))
    });
    table.add(Action::GetIsEnemy, |ctx: &mut Ctx<'_>, target: ObjectId, source: ObjectId| {
        // A footlocker is nobody's enemy, whatever its faction says (K1 0x00537ce0).
        let thing = ctx.world.objects.get(target).and_then(Object::placeable);
        thing.is_none_or(|thing| thing.hostile)
            && asked(ctx, target, source).is_some_and(|reputation| reputation <= ENEMY)
    });
    table.add(Action::GetIsFriend, |ctx: &mut Ctx<'_>, target: ObjectId, source: ObjectId| {
        asked(ctx, target, source).is_some_and(|reputation| reputation >= FRIEND)
    });
    table.add(Action::GetIsNeutral, |ctx: &mut Ctx<'_>, target: ObjectId, source: ObjectId| {
        asked(ctx, target, source).is_some_and(|reputation| (ENEMY + 1..FRIEND).contains(&reputation))
    });
    table.add(Action::GetReputation, |ctx: &mut Ctx<'_>, source: ObjectId, target: ObjectId| {
        asked(ctx, target, source).unwrap_or(-1)
    });
    table.add(Action::GetStandardFaction, |ctx: &mut Ctx<'_>, object: ObjectId| {
        let object = ctx.world.objects.get(object).filter(|object| has_faction(object.object_type()));
        object.map_or(-1, |object| object.faction)
    });
}

/// What `source` thinks of `target`.
fn asked(ctx: &Ctx<'_>, target: ObjectId, source: ObjectId) -> Option<i32> {
    let world = &*ctx.world;
    let is_thing = |object: &&Object| !matches!(object.object_type(), ObjectType::Module | ObjectType::Area);
    world.objects.get(target).filter(is_thing)?;
    Some(reputation(&world.objects, &world.party, &world.factions, target, source))
}

/// Whether the player made this creature. Its faction never changes.
fn is_player(world: &World, id: ObjectId) -> bool {
    world.party.player == id
}

/// Lets a creature join the faction of another (K1 0x0052f2f0).
fn change_faction(ctx: &mut Ctx<'_>, id: ObjectId, member: ObjectId) {
    let world = &mut *ctx.world;
    let faction = world.objects.get(member).filter(|member| member.creature().is_some()).map(|member| member.faction);
    if let Some(faction) = faction.filter(|_| !is_player(world, id) && !is_player(world, member)) {
        join(world, id, faction);
    }
}

/// Lets a creature or placeable join a faction besides the player's. In K2 a trigger can, too, so that a mine changes
/// sides (K1 0x0052f2f0, K2 0x0066f0a0).
fn change_to_standard_faction(ctx: &mut Ctx<'_>, id: ObjectId, faction: i32) {
    let world = &mut *ctx.world;
    if !world.factions.is_other(faction) || is_player(world, id) {
        return;
    }
    let Some(object) = world.objects.get_mut(id) else { return };
    match object.object_type() {
        ObjectType::Creature => join(world, id, faction),
        ObjectType::Placeable => object.faction = faction,
        ObjectType::Trigger if ctx.content.game() == Game::K2 => object.faction = faction,
        _ => {}
    }
}

/// Moves all creatures of a faction that stand in the area to another one. Each forgets whom it has noticed and looks
/// around anew (K1 0x00546340).
fn change_faction_by_faction(ctx: &mut Ctx<'_>, from: i32, to: i32) {
    let caller = ctx.caller();
    let world = &mut *ctx.world;
    if !world.objects.get(caller).is_some_and(|caller| caller.object_type() != ObjectType::Module) {
        return;
    }
    let placed = world.objects.placed().iter().filter_map(|id| world.objects.get(*id));
    let creatures = placed.filter(|object| object.creature().is_some() && object.faction == from);
    let creatures: Vec<ObjectId> = creatures.map(Object::id).collect();
    // It goes through the area with the same cursor as GetFirstObjectInArea.
    world.area.cursor = world.objects.placed().len() as u32;
    for id in creatures {
        join(world, id, to);
        ai::look_anew(world, ctx.content, id);
    }
}

/// Changes what the faction of a creature thinks of that of the target (K1 0x0052e1a0, 0x00514070). The original starts from
/// the opposite opinion, what the target's faction thinks of the other, and nothing happens when the creature is
/// protected by the story.
fn adjust_reputation(ctx: &mut Ctx<'_>, target: ObjectId, member: ObjectId, adjustment: i32) {
    let world = &mut *ctx.world;
    let (Some(target), Some(member)) = (world.objects.get(target), world.objects.get(member)) else { return };
    let is_protected = member.creature().is_some() && member.plot;
    if target.creature().is_none() || is_protected || !has_faction(member.object_type()) {
        return;
    }
    let (judged, judge) = (target.faction, member.faction);
    if judged != judge && world.factions.is_other(judge) {
        let standing = world.factions.standing(judge, judged);
        world.factions.set_standing(judged, judge, standing.wrapping_add(adjustment));
    }
}

fn register_members(table: &mut Table) {
    // Without the second argument these look for creatures that the first one sees.
    table.add(Action::GetFactionWeakestMember, |ctx: &mut Ctx<'_>, of: ObjectId, visible: bool| {
        best(ctx, of, visible, |_, member| Some(999 - level(member)))
    });
    table.add(Action::GetFactionStrongestMember, |ctx: &mut Ctx<'_>, of: ObjectId, visible: bool| {
        best(ctx, of, visible, |_, member| Some(level(member)))
    });
    table.add(Action::GetFactionMostDamagedMember, |ctx: &mut Ctx<'_>, of: ObjectId, visible: bool| {
        best(ctx, of, visible, damage)
    });
    table.add(Action::GetFactionLeastDamagedMember, |ctx: &mut Ctx<'_>, of: ObjectId, visible: bool| {
        best(ctx, of, visible, |ctx, member| Some(999 - damage(ctx, member)?))
    });
    table.add(Action::GetFactionWorstAC, |ctx: &mut Ctx<'_>, of: ObjectId, visible: bool| {
        best(ctx, of, visible, |ctx, member| Some(999 - defence(ctx, member)?))
    });
    table.add(Action::GetFactionBestAC, |ctx: &mut Ctx<'_>, of: ObjectId, visible: bool| {
        best(ctx, of, visible, defence)
    });
    // The original counts, but gives nothing back (K1 0x005befe0).
    table
        .add(Action::GetFactionGold, |ctx: &mut Ctx<'_>, of: ObjectId| if fellows(ctx, of).is_some() { 0 } else { -1 });
    table.add(Action::GetFactionAverageReputation, get_faction_average_reputation);
    table.add(Action::GetFactionAverageGoodEvilAlignment, get_faction_average_alignment);
    table.add(Action::GetFactionAverageLevel, |ctx: &mut Ctx<'_>, of: ObjectId| average(ctx, of, level));
    table.add(Action::GetFactionAverageXP, |ctx: &mut Ctx<'_>, of: ObjectId| {
        average(ctx, of, |member| member.creature().map_or(0, |creature| creature.sheet.experience as i32))
    });
    table.add(Action::GetFactionMostFrequentClass, get_faction_most_frequent_class);
    table.add(Action::GetFirstFactionMember, |ctx: &mut Ctx<'_>, of: ObjectId, players: bool| {
        ctx.world.factions.cursor = 0;
        next_member(ctx, of, players)
    });
    table.add(Action::GetNextFactionMember, next_member);
    table.add(Action::GetFactionLeader, get_faction_leader);
}

/// The members of a creature's faction, itself included.
fn fellows<'a>(ctx: &'a Ctx<'_>, of: ObjectId) -> Option<Vec<&'a Object>> {
    let creature = ctx.world.objects.get(of).filter(|object| object.creature().is_some())?;
    Some(members(ctx.world, creature.faction))
}

/// The first member with the highest score. `of` has to see it, when the script asks for that.
fn best(ctx: &Ctx<'_>, of: ObjectId, visible: bool, score: impl Fn(&Ctx<'_>, &Object) -> Option<i32>) -> ObjectId {
    let Some(from) = ctx.world.objects.get(of).map(Object::position) else { return ObjectId::INVALID };
    let mut best = (0, ObjectId::INVALID);
    for member in fellows(ctx, of).unwrap_or_default() {
        let Some(score) = score(ctx, member).filter(|score| !best.1.is_valid() || *score > best.0) else { continue };
        let is_seen = || ctx.content.ground().is_none_or(|ground| ground.view_ends(member.position(), from).is_none());
        if !visible || is_seen() {
            best = (score, member.id());
        }
    }
    best.1
}

fn level(member: &Object) -> i32 {
    member.creature().map_or(0, |creature| creature.sheet.level().into())
}

/// How many hit points it has lost. The dead don't count, nor do members of the party who lie on the ground.
fn damage(ctx: &Ctx<'_>, member: &Object) -> Option<i32> {
    let is_up = !ctx.world.is_dead(member.id()) && !combat::is_down(ctx.world, member.id());
    is_up.then(|| member.max_hit_points - member.hit_points)
}

fn defence(ctx: &Ctx<'_>, member: &Object) -> Option<i32> {
    by_rules(ctx.world, ctx.content, member.id(), |creature| creature.defence().total())
}

/// The average of a number of the members, without what comes behind the point.
fn average(ctx: &Ctx<'_>, of: ObjectId, number: impl Fn(&Object) -> i32) -> i32 {
    let Some(members) = fellows(ctx, of) else { return -1 };
    members.iter().fold(0_i32, |sum, member| sum.wrapping_add(number(member))) / members.len() as i32
}

/// What the members of a creature's faction think of the target on average (K1 0x005bf020).
fn get_faction_average_reputation(ctx: &mut Ctx<'_>, of: ObjectId, target: ObjectId) -> i32 {
    let Some(members) = fellows(ctx, of) else { return -1 };
    if ctx.world.objects.get(target).and_then(Object::creature).is_none() {
        return 0;
    }
    let world = &*ctx.world;
    let opinions =
        members.iter().map(|member| reputation(&world.objects, &world.party, &world.factions, target, member.id()));
    opinions.sum::<i32>() / members.len() as i32
}

/// 1 neutral, 2 light, 3 dark. The original adds up these numbers and cuts the average to a whole one, so a faction is dark
/// only when all its members are (K1 0x005bf090). Nor is a larger one ever neutral.
fn get_faction_average_alignment(ctx: &mut Ctx<'_>, of: ObjectId) -> i32 {
    let Some(members) = fellows(ctx, of) else { return -1 };
    let sides = members.iter().filter_map(|member| Some(member.creature()?.sheet.alignment.group() as i32));
    match (members.len() as i32, sides.sum::<i32>()) {
        (1, side) => side,
        (count, sum) if sum / count >= 3 => 3,
        _ => 2,
    }
}

/// The original never starts its count anew, so every class it looks at seems more frequent than the one before, and the
/// last class of the last member wins (K1 0x005bf1f0).
fn get_faction_most_frequent_class(ctx: &mut Ctx<'_>, of: ObjectId) -> i32 {
    let Some(members) = fellows(ctx, of) else { return -1 };
    let classes = members.iter().rev().filter_map(|member| member.creature()?.sheet.classes.last());
    classes.map(|entry| i32::from(entry.class.0)).next().unwrap_or(0)
}

/// Goes on through the members of an object's faction: the characters of players, or all others (K1 0x005bf6e0).
fn next_member(ctx: &mut Ctx<'_>, of: ObjectId, players: bool) -> ObjectId {
    let world = &*ctx.world;
    let object = world.objects.get(of).filter(|object| has_faction(object.object_type()));
    let Some(object) = object else { return ObjectId::INVALID };
    let members = members(world, object.faction);
    let rest = members.iter().zip(0..).skip(world.factions.cursor as usize);
    let found = rest
        .filter(|(member, _)| is_player(world, member.id()) == players)
        .map(|(member, at)| (member.id(), at))
        .next();
    if let Some((_, at)) = found {
        ctx.world.factions.cursor = at + 1;
    }
    found.map_or(ObjectId::INVALID, |(id, _)| id)
}

/// The member that is hardest to beat. The player leads the player's faction (K1 0x005bf5c0).
fn get_faction_leader(ctx: &mut Ctx<'_>, of: ObjectId) -> ObjectId {
    let world = &*ctx.world;
    let Some(creature) = world.objects.get(of).filter(|object| object.creature().is_some()) else {
        return ObjectId::INVALID;
    };
    let members = members(world, creature.faction);
    if !world.factions.is_other(creature.faction) {
        return members.iter().map(|member| member.id()).find(|id| is_player(world, *id)).unwrap_or_default();
    }
    let mut leader = (0.0, ObjectId::INVALID);
    for member in members {
        let rating = member.creature().map_or(0.0, |creature| creature.challenge_rating);
        if rating > leader.0 {
            leader = (rating, member.id());
        }
    }
    leader.1
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::Kind;

    /// Three factions besides the player's. Every number says who is judged, the row, and who judges, the column.
    fn factions() -> Factions {
        let table = "2DA V2.0\n\nlabel a b c\n0 Player 1 2 3\n1 a 11 12 13\n2 b 21 22 23\n3 c 31 32 33\n";
        Factions::read(&TwoDa::read(table.as_bytes()).expect("a table"))
    }

    #[test]
    fn opinions_have_a_direction_except_the_player_s() {
        let factions = factions();
        assert_eq!((factions.standing(1, 2), factions.standing(2, 1)), (12, 21));
        assert_eq!((factions.standing(PLAYER, 3), factions.standing(3, PLAYER)), (3, 3));
        assert_eq!((factions.standing(PLAYER, PLAYER), factions.standing(9, 9)), (NEUTRAL, NEUTRAL));
    }

    #[test]
    fn the_party_shares_the_player_s_standing() {
        let mut objects = Objects::default();
        let mut add = |faction: i32| {
            let mut object = Object::new(Kind::Creature(Box::default()), "creature");
            object.faction = faction;
            objects.add(object)
        };
        let [player, companion, stranger, other] = [0, 2, 1, 2].map(&mut add);
        let mut party = Party::default();
        [player, companion].iter().for_each(|id| party.join(*id));
        let think = |of, by| reputation(&objects, &party, &factions(), of, by);
        assert_eq!(think(companion, player), 100);
        assert_eq!((think(companion, stranger), think(stranger, companion)), (1, 1), "not its own faction's");
        assert_eq!((think(stranger, other), think(other, stranger)), (12, 21));
        assert_eq!((think(other, other), think(other, ObjectId::INVALID)), (100, NEUTRAL));
    }

    #[test]
    fn a_companion_looks_at_things_with_the_eyes_of_its_own_faction() {
        let mut objects = Objects::default();
        let mut add = |kind: Kind, faction: i32| {
            let mut object = Object::new(kind, "object");
            object.faction = faction;
            objects.add(object)
        };
        let player = add(Kind::Creature(Box::default()), 0);
        let companion = add(Kind::Creature(Box::default()), 2);
        let door = add(Kind::Door(Box::default()), 3);
        let mut party = Party::default();
        [player, companion].iter().for_each(|id| party.join(*id));
        let think = |of, by| reputation(&objects, &party, &factions(), of, by);
        assert_eq!((think(door, player), think(door, companion)), (3, 32));
        assert_eq!(think(companion, door), 3, "the door sees a member of the party");
    }
}
