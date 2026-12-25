use std::collections::VecDeque;

use ke_reflect::Change;

/// How many steps can be taken back.
const LONGEST: usize = 500;

/// A command with everything it changed.
pub(crate) struct Step {
    pub what: String,
    /// Each with the number of its target, in the order in which they were made.
    pub changes: Vec<(usize, Change)>,
}

/// What was changed, in order, and what was taken back.
#[derive(Default)]
pub(crate) struct History {
    pub done: VecDeque<Step>,
    /// The next one to repeat comes last.
    pub undone: Vec<Step>,
}

impl History {
    pub fn add(&mut self, step: Step) {
        if step.changes.is_empty() {
            return;
        }
        // What was taken back can't follow on something new.
        self.undone.clear();
        self.done.push_back(step);
        if self.done.len() > LONGEST {
            self.done.pop_front();
        }
    }
}
