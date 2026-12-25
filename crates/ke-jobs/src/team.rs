use std::any::Any;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::sync::{Condvar, Mutex, MutexGuard};

const UNPOISONED: &str = "nothing panics while the team is locked";

/// How many workers may be on their way to tasks at once. Each one that arrives calls the next while work is left, so
/// whoever hands out many small tasks doesn't spend its time waking a worker for each.
const ON_THEIR_WAY: usize = 2;

/// Work that several threads can do pieces of at the same time.
pub(crate) trait Work: Sync {
    /// Does one piece after another until none is left to start.
    fn take_part(&self);

    /// Whether every piece was started.
    fn is_used_up(&self) -> bool;
}

/// What the workers and those who hand out work have in common.
#[derive(Debug, Default)]
pub(crate) struct Team {
    state: Mutex<State>,
    /// Workers sleep here while there is nothing to do.
    work_came: Condvar,
    /// Whoever handed out work sleeps here until the last worker has left it.
    worker_left: Condvar,
}

#[derive(Default)]
struct State {
    open: Vec<Open>,
    next_ticket: u64,
    asleep: usize,
    /// Those of the sleeping workers that were called and will wake up.
    called: usize,
    closing: bool,
}

/// Work that its owner shares at the moment.
struct Open {
    ticket: u64,
    work: &'static dyn Work,
    /// Workers inside [`Work::take_part`].
    helpers: usize,
    /// The first panic of a helper.
    panic: Option<Box<dyn Any + Send>>,
}

impl Team {
    /// Lets workers do pieces of `work` while `lead` runs, and returns when none of them is at it any more.
    ///
    /// `helpers` is how many workers to call for it at once.
    ///
    /// # Panics
    ///
    /// Goes on with the panic of `lead` or of a piece that a worker did.
    pub(crate) fn share<R>(&self, work: &dyn Work, helpers: usize, lead: impl FnOnce() -> R) -> R {
        // SAFETY: only the lifetime changes. Workers get the reference from `open` and use it only while they count as
        // helpers. `close` waits until the entry has no helper and takes it out in the same step, and nothing between here
        // and there returns or unwinds. So the reference isn't used after the borrow it was made from.
        let work = unsafe { std::mem::transmute::<&dyn Work, &'static dyn Work>(work) };
        let ticket = self.open(work, helpers);
        let result = catch_unwind(AssertUnwindSafe(lead));
        let panic = self.close(ticket);
        match (result, panic) {
            (Ok(result), None) => result,
            (Err(panic), _) | (Ok(_), Some(panic)) => resume_unwind(panic),
        }
    }

    /// Calls a worker for a new piece of work that is already shared.
    pub(crate) fn call_one(&self) {
        let mut state = self.lock();
        let wake = state.call(1, ON_THEIR_WAY);
        drop(state);
        self.wake(wake);
    }

    /// What a worker does until the team is dismissed.
    pub(crate) fn help(&self) {
        let mut state = self.lock();
        let mut just_woke = false;
        loop {
            // The newest work first: older work may be waiting for it.
            if let Some(open) = state.open.iter_mut().rev().find(|open| !open.work.is_used_up()) {
                open.helpers += 1;
                let (ticket, work) = (open.ticket, open.work);
                let wake = if just_woke { state.call(1, ON_THEIR_WAY) } else { 0 };
                just_woke = false;
                drop(state);
                self.wake(wake);
                let outcome = catch_unwind(AssertUnwindSafe(|| work.take_part()));
                state = self.lock();
                let at = state.find(ticket);
                let open = &mut state.open[at];
                open.helpers -= 1;
                if let Err(panic) = outcome {
                    open.panic.get_or_insert(panic);
                }
                if open.helpers == 0 {
                    self.worker_left.notify_all();
                }
            } else if state.closing {
                return;
            } else {
                state.asleep += 1;
                state = self.work_came.wait(state).expect(UNPOISONED);
                state.asleep -= 1;
                state.called = state.called.saturating_sub(1);
                just_woke = true;
            }
        }
    }

    /// Sends the workers home.
    pub(crate) fn dismiss(&self) {
        self.lock().closing = true;
        self.work_came.notify_all();
    }

    fn open(&self, work: &'static dyn Work, helpers: usize) -> u64 {
        let mut state = self.lock();
        let ticket = state.next_ticket;
        state.next_ticket += 1;
        state.open.push(Open { ticket, work, helpers: 0, panic: None });
        let wake = state.call(helpers, usize::MAX);
        drop(state);
        self.wake(wake);
        ticket
    }

    fn close(&self, ticket: u64) -> Option<Box<dyn Any + Send>> {
        let mut state = self.lock();
        loop {
            let at = state.find(ticket);
            if state.open[at].helpers == 0 {
                return state.open.remove(at).panic;
            }
            state = self.worker_left.wait(state).expect(UNPOISONED);
        }
    }

    fn wake(&self, workers: usize) {
        for _ in 0..workers {
            self.work_came.notify_one();
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect(UNPOISONED)
    }
}

impl State {
    /// Counts up to `wanted` more workers as called, as long as no more than `limit` are on their way, and says how many
    /// to wake for that.
    fn call(&mut self, wanted: usize, limit: usize) -> usize {
        let wake = wanted.min(self.asleep.min(limit).saturating_sub(self.called));
        self.called += wake;
        wake
    }

    fn find(&self, ticket: u64) -> usize {
        let at = self.open.iter().position(|open| open.ticket == ticket);
        at.expect("shared work stays in the list until its owner takes it back")
    }
}

impl std::fmt::Debug for State {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("State").field("open", &self.open.len()).field("asleep", &self.asleep).finish_non_exhaustive()
    }
}
