//! Which models a creature, a door or a placeable is made of.

use ke_formats::{ResRef, TwoDa};

use crate::animation::{Stance, Wield};
use crate::content::Content;
use crate::object::{Creature, Door, Placeable};

/// What the tables say about looks, by row.
#[derive(Clone, Debug, Default)]
pub(crate) struct Looks {
    creatures: Vec<Look>,
    heads: Vec<Option<ResRef>>,
    doors: Vec<Option<ResRef>>,
    placeables: Vec<Option<ResRef>>,
}

/// A row of `appearance.2da`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Look {
    pub kind: Kind,
    /// The model of a creature in one piece.
    model: Option<ResRef>,
    /// The models of a creature with a separate head, by what it wears: `modela` first.
    bodies: Vec<Option<ResRef>>,
    /// The row of `heads.2da`.
    head: Option<i32>,
    /// How many metres one round of its clip for walking covers, and one for running.
    pub strides: [f32; 2],
    /// Whether it doesn't show that it is wounded.
    pub hides_wounds: bool,
}

/// How the model of a creature is made (K1 0x00696d40, K2 0x0085c150).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Kind {
    /// In one piece, without hooks for weapons.
    #[default]
    Simple,
    /// In one piece, and it can hold weapons.
    Armed,
    /// In one piece, holds weapons and moves like a person.
    Person,
    /// A body for each kind of clothes and a separate head. It moves like a person.
    PersonWithHead,
}

impl Kind {
    /// The kind by `modeltype`. The original looks for letters in it, in this order.
    fn of(name: &str) -> Self {
        let kinds = [('S', Self::Simple), ('B', Self::PersonWithHead), ('L', Self::Armed), ('F', Self::Person)];
        kinds.into_iter().find(|(letter, _)| name.contains(*letter)).map(|(_, kind)| kind).unwrap_or_default()
    }

    /// Whether it has the clips of a person. All others have those of a creature (K1 0x00698b10).
    pub fn is_person(self) -> bool {
        matches!(self, Self::Person | Self::PersonWithHead)
    }
}

impl Looks {
    /// Reads the tables that `find` gives by their names. One that is missing has no rows.
    pub fn read<'a>(find: impl Fn(&str) -> Option<&'a TwoDa>) -> Self {
        let models = |table: &str, column: &str| {
            let Some(table) = find(table) else { return Vec::new() };
            let column = table.column(column);
            (0..table.rows()).map(|row| table.text(row, column).and_then(ResRef::new)).collect()
        };
        Self {
            creatures: find("appearance").map(Self::creatures).unwrap_or_default(),
            heads: models("heads", "head"),
            doors: models("genericdoors", "modelname"),
            placeables: models("placeables", "modelname"),
        }
    }

    fn creatures(table: &TwoDa) -> Vec<Look> {
        let kind = table.column("modeltype");
        let model = table.column("race");
        // K2 has more bodies than K1.
        let bodies: Vec<_> = ('a'..='n').map(|letter| table.column(&format!("model{letter}"))).collect();
        let head = table.column("normalhead");
        let strides = ["driveanimwalk", "driveanimrun"].map(|name| table.column(name));
        // K2 has a column each for the two machines it was made for.
        let run_in_k2 = table.column("driveanimrun_pc");
        let hides_wounds = table.column("disableinjuredanim");
        let look = |row: usize| {
            let name = |column| table.text(row, column).and_then(ResRef::new);
            let [walk, run] = strides.map(|column| table.float(row, column));
            Look {
                kind: Kind::of(table.text(row, kind).unwrap_or_default()),
                model: name(model),
                bodies: bodies.iter().map(|column| name(*column)).collect(),
                head: table.int(row, head),
                strides: [walk.unwrap_or(0.0), run.or_else(|| table.float(row, run_in_k2)).unwrap_or(0.0)],
                hides_wounds: table.int(row, hides_wounds).is_some_and(|value| value != 0),
            }
        };
        (0..table.rows()).map(look).collect()
    }

    /// The look of an appearance.
    pub fn creature(&self, row: i32) -> Option<&Look> {
        self.creatures.get(usize::try_from(row).ok()?)
    }

    fn head(&self, row: i32) -> Option<ResRef> {
        *self.heads.get(usize::try_from(row).ok()?)?
    }

    fn door(&self, row: i32) -> Option<ResRef> {
        *self.doors.get(usize::try_from(row).ok()?)?
    }

    fn placeable(&self, row: i32) -> Option<ResRef> {
        *self.placeables.get(usize::try_from(row).ok()?)?
    }

    /// Every model that a table names, with clips for the simulation to know.
    pub fn models(&self) -> impl Iterator<Item = ResRef> {
        let creatures = self.creatures.iter().flat_map(|look| match look.kind {
            Kind::PersonWithHead => look.bodies.clone(),
            _ => vec![look.model],
        });
        creatures.chain(self.doors.iter().copied()).chain(self.placeables.iter().copied()).flatten()
    }
}

/// The model of a creature's body. One with a separate head has a body for each kind of clothes (K1 0x00698a40).
pub(crate) fn body_model(creature: &Creature, content: &Content) -> Option<ResRef> {
    let look = content.looks().creature(creature.appearance)?;
    match look.kind {
        Kind::PersonWithHead => *look.bodies.first()?,
        _ => look.model,
    }
}

/// The model of a creature's head, when that is a separate one.
pub(crate) fn head_model(creature: &Creature, content: &Content) -> Option<ResRef> {
    let look = content.looks().creature(creature.appearance)?;
    look.head.filter(|_| look.kind == Kind::PersonWithHead).and_then(|row| content.looks().head(row))
}

/// The model of a door.
pub(crate) fn door_model(door: &Door, content: &Content) -> Option<ResRef> {
    content.looks().door(door.appearance)
}

/// The model of a placeable.
pub(crate) fn placeable_model(placeable: &Placeable, content: &Content) -> Option<ResRef> {
    content.looks().placeable(placeable.appearance)
}

/// What decides which clips a creature has for what it does.
pub(crate) fn stance(creature: &Creature, content: &Content) -> Stance {
    let kind = content.looks().creature(creature.appearance).map(|look| look.kind).unwrap_or_default();
    Stance { person: kind.is_person(), wield: Wield::Unarmed, ..Stance::default() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_say_how_a_model_is_made() {
        use Kind::{Armed, Person, PersonWithHead, Simple};
        let kinds = ["S", "L", "F", "B", "FL", "SB", ""].map(Kind::of);
        assert_eq!(kinds, [Simple, Armed, Person, PersonWithHead, Armed, Simple, Simple]);
    }
}
