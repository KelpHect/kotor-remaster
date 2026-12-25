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

    /// Notes the numbers that somebody's items have in the file. Here they were made one after the other, from `first` on.
    pub(crate) fn note_items(&mut self, first: ObjectId, numbers: &[u32]) {
        let here = (first.raw()..).map(ObjectId::new);
        self.items.extend(numbers.iter().copied().map(ObjectId::new).zip(here));
    }

    /// The object that a number in the file means. Nobody, when it isn't one of this module.
    pub(crate) fn find(&self, number: ObjectId) -> ObjectId {
        match self.player {
            Some((in_file, here)) if number == in_file => here,
            _ if number.raw() >= self.count => ObjectId::INVALID,
            _ => self.items.get(&number).copied().unwrap_or(ObjectId::new(self.first + number.raw())),
        }
    }

    /// Finds the objects that a piece of a script knows.
    pub(super) fn find_in_script(&self, mut piece: Continuation) -> Continuation {
        for value in &mut piece.stack {
            match value {
                Value::Object(id) => *id = self.find(*id),
                Value::Effect(effect) => self.find_in_effect(Arc::make_mut(effect)),
                Value::Event(event) => self.find_all(&mut Arc::make_mut(event).objects),
                Value::Talent(talent) => {
                    let item = &mut Arc::make_mut(talent).item;
                    *item = self.find(*item);
                }
                Value::Int(_) | Value::Float(_) | Value::String(_) | Value::Location(_) => {}
            }
        }
        piece
    }

    /// Finds the objects that an effect knows.
    fn find_in_effect(&self, effect: &mut Effect) {
        effect.creator = self.find(effect.creator);
        self.find_all(&mut effect.objects);
    }

    fn find_all(&self, ids: &mut [ObjectId]) {
        ids.iter_mut().for_each(|id| *id = self.find(*id));
    }
}
