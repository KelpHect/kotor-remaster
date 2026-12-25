use std::collections::BTreeMap;
use std::sync::Arc;

use ke_frame::ObjectId;
use ke_script::{Continuation, Effect, Value};

/// Which objects of the world the numbers in the files of a saved module mean.
///
/// Every module of the original counts for itself: the module is 0, its area 1, and the characters of players count down
/// from the highest number, one for each visit (K1 0x004d80e0). In a world no number is given twice, so every module gets a
/// range of its own.
#[derive(Clone, Debug)]
pub(crate) struct Numbers {
    /// The number of the module here. Those of its objects follow.
    first: u32,
    /// How many numbers the module has given away.
    count: u32,
    /// The number of the player's character in the file and here, in the module where the player is. Everywhere else it is
    /// that of an earlier visit, and nobody has it any more.
    player: Option<(ObjectId, ObjectId)>,
    /// Items get a new number when somebody is given what he has.
    items: BTreeMap<ObjectId, ObjectId>,
}

impl Numbers {
    /// For a module that has given away `count` numbers. They begin with `first` here.
    pub(super) fn new(first: ObjectId, count: u32, player: Option<(ObjectId, ObjectId)>) -> Self {
        Self { first: first.raw(), count, player, items: BTreeMap::new() }
    }

    /// The number of the player's character in the file.
    pub(super) fn player_in_file(&self) -> Option<ObjectId> {
        self.player.map(|(in_file, _)| in_file)
    }

    /// The same numbers for a file in which the player's character has this number.
    pub(super) fn with_player(self, in_file: ObjectId, here: ObjectId) -> Self {
        Self { player: Some((in_file, here)), ..self }
    }

    /// Notes the numbers that somebody's items have in the file. Here they were made one after the other, from `first` on.
    pub(crate) fn note_items(&mut self, first: ObjectId, numbers: &[u32]) {
        let here = (first.raw()..).map(ObjectId::new);
        self.items.extend(numbers.iter().copied().map(ObjectId::new).zip(here));
    }

    /// The object that a number in the file means. Nobody, when it isn't one of this module.
    pub(crate) fn find(&self, number: ObjectId) -> ObjectId {
        match self.player {
            Some((in_file, here)) if number == in_file => return here,
            _ => {}
        }
        let is_known = number.raw() < self.count;
        let here = is_known.then(|| ObjectId::new(self.first + number.raw()));
        self.items.get(&number).copied().or(here).unwrap_or(ObjectId::INVALID)
    }

    /// The number that an object gets when the module is written. Those that came from a file get theirs again, and all
    /// others lie above them.
    pub(super) fn in_file(&self, id: ObjectId) -> ObjectId {
        match self.player {
            Some((in_file, here)) if id == here => return in_file,
            _ if !id.is_valid() => return id,
            _ => {}
        }
        if let Some((in_file, _)) = self.items.iter().find(|(_, here)| **here == id) {
            return *in_file;
        }
        match id.raw().checked_sub(self.first).filter(|number| *number < self.count) {
            Some(number) => ObjectId::new(number),
            None => ObjectId::new(id.raw() + self.count),
        }
    }
}

/// Changes the numbers of all objects that a piece of a script knows.
pub(super) fn change_script(mut piece: Continuation, change: &dyn Fn(ObjectId) -> ObjectId) -> Continuation {
    for value in &mut piece.stack {
        match value {
            Value::Object(id) => *id = change(*id),
            Value::Effect(effect) => change_effect(Arc::make_mut(effect), change),
            Value::Event(event) => change_all(&mut Arc::make_mut(event).objects, change),
            Value::Talent(talent) => {
                let item = &mut Arc::make_mut(talent).item;
                *item = change(*item);
            }
            Value::Int(_) | Value::Float(_) | Value::String(_) | Value::Location(_) => {}
        }
    }
    piece
}

/// Changes the numbers of all objects that an effect knows.
pub(super) fn change_effect(effect: &mut Effect, change: &dyn Fn(ObjectId) -> ObjectId) {
    effect.creator = change(effect.creator);
    change_all(&mut effect.objects, change);
}

fn change_all(ids: &mut [ObjectId], change: &dyn Fn(ObjectId) -> ObjectId) {
    ids.iter_mut().for_each(|id| *id = change(*id));
}
