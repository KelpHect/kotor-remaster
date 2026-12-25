//! Who is whose friend or enemy.

use ke_formats::TwoDa;
use ke_frame::ObjectId;
use ke_reflect::Reflect;
use ke_script::Action;

use crate::object::{Object, ObjectType, Objects};
use crate::party::Party;
use crate::script::{Ctx, Table};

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
    /// The opinion of each faction about each other than the player's, one faction after the other.
    standings: Vec<u8>,
    /// How many factions there are besides the player's.
    others: u32,
}

impl Factions {
    /// The standings at the start of a campaign, from `repute.2da` (K1 0x0052b9e0). A row says what a faction thinks of
    /// the others. Its first column has the name, so the player's faction has a row but no column.
    pub fn read(table: &TwoDa) -> Self {
        let columns = &table.columns()[1..];
        let others = columns.len().min(table.rows().saturating_sub(1));
        let standing =
            |row: usize, column: &String| table.int(row, table.column(column)).unwrap_or(100).clamp(0, 100) as u8;
        let rows = 0..=others;
        let standings = rows.flat_map(|row| columns[..others].iter().map(move |column| standing(row, column)));
        Self { standings: standings.collect(), others: others as u32 }
    }

    /// What one faction thinks of another (K1 0x0052b420). The player's opinion and the opinion about the player are the
    /// same number.
    pub fn standing(&self, of: i32, towards: i32) -> i32 {
        let is_other = |faction: i32| u32::try_from(faction).is_ok_and(|faction| (1..=self.others).contains(&faction));
        let (row, column) = match (is_other(of), is_other(towards)) {
            (_, true) => (of, towards),
            (true, false) => (towards, of),
            (false, false) => return NEUTRAL,
        };
        let place = i64::from(row) * i64::from(self.others) + i64::from(column) - 1;
        usize::try_from(place)
            .ok()
            .and_then(|place| self.standings.get(place))
            .map_or(NEUTRAL, |standing| i32::from(*standing))
    }
}

/// What one object thinks of another, from 0 to 100 (K1 0x0057cb80). All members of the party count as the player's faction
/// and like each other.
pub fn reputation(objects: &Objects, party: &Party, factions: &Factions, of: ObjectId, towards: ObjectId) -> i32 {
    let faction = |id: ObjectId| {
        let object = objects.get(id).filter(|object| has_faction(object.object_type()))?;
        Some(if party.contains(id) { PLAYER } else { object.faction })
    };
    let (Some(mine), Some(theirs)) = (faction(of), faction(towards)) else { return NEUTRAL };
    if of == towards || party.contains(of) && party.contains(towards) {
        return 100;
    }
    factions.standing(mine, theirs)
}

fn has_faction(kind: ObjectType) -> bool {
    use ObjectType::{Creature, Door, Encounter, Placeable, Trigger};
    matches!(kind, Creature | Door | Encounter | Placeable | Trigger)
}

pub(crate) fn register(table: &mut Table) {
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

/// What `target` thinks of `source`. The original asks the target, not the source.
fn asked(ctx: &Ctx<'_>, target: ObjectId, source: ObjectId) -> Option<i32> {
    let world = &*ctx.world;
    let is_thing = |object: &&Object| !matches!(object.object_type(), ObjectType::Module | ObjectType::Area);
    world.objects.get(target).filter(is_thing)?;
    Some(reputation(&world.objects, &world.party, &world.factions, target, source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::Kind;

    /// Three factions besides the player's. Every number says who thinks it: the row, then the column.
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
        let think = |of, towards| reputation(&objects, &party, &factions(), of, towards);
        assert_eq!(think(companion, player), 100);
        assert_eq!((think(companion, stranger), think(stranger, companion)), (1, 1), "not its own faction's");
        assert_eq!((think(stranger, other), think(other, stranger)), (12, 21));
        assert_eq!((think(other, other), think(other, ObjectId::INVALID)), (100, NEUTRAL));
    }
}
