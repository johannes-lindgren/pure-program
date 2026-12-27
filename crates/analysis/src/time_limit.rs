//! Keeps code that is too hard to follow from holding up the check.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use pure_typescript::{give_up, leave_out};
use rustc_hash::FxHashMap;

const DEFAULT_LIMIT: f64 = 10_000.0;

/// How many values are worked out for known arguments when a library is described. All of
/// them are remembered. Where functions call the next one twice with other arguments, their
/// number doubles each time, so memory can run out long before the time does. The largest
/// known library that is finished needs about 200,000.
const MOST_VALUES: u64 = 1_000_000;

#[derive(Default)]
pub struct TimeLimit {
    /// What was spent on each file that is checked, including what it imports and calls.
    spent: RefCell<FxHashMap<String, Duration>>,
    deadline: Cell<Option<Instant>>,
    /// `None` if there is no limit.
    values_left: Cell<Option<u64>>,
}

impl TimeLimit {
    /// Runs the analysis for a file, for as long as the limit allows for all of these together. The limit is in milliseconds.
    pub fn run<T>(&self, file_name: &str, limit: Option<f64>, run: impl FnOnce() -> T) -> T {
        if self.deadline.get().is_some() {
            return run();
        }
        let start = Instant::now();
        let before = self
            .spent
            .borrow()
            .get(file_name)
            .copied()
            .unwrap_or_default();
        let limit =
            Duration::from_secs_f64(limit.unwrap_or(DEFAULT_LIMIT).clamp(0.0, 1e9) / 1000.0);
        self.deadline
            .set(Some(start + limit.saturating_sub(before)));
        let _done = OnDrop(|| {
            self.deadline.set(None);
            let mut spent = self.spent.borrow_mut();
            let now = before + start.elapsed();
            if let Some(known) = spent.get_mut(file_name) {
                *known = now;
            } else {
                spent.insert(file_name.to_owned(), now);
            }
        });
        run()
    }

    /// The same for work that starts without any answers, with a limit for the number of values too.
    ///
    /// The files of a project have no such limit: how many values one of them needs depends on
    /// which files the same thread checked before, so it would report other problems with
    /// another number of threads.
    pub fn run_alone<T>(&self, file_name: &str, limit: f64, run: impl FnOnce() -> T) -> T {
        self.values_left.set(Some(MOST_VALUES));
        let _done = OnDrop(|| self.values_left.set(None));
        self.run(file_name, Some(limit), run)
    }

    /// Counts a value that is worked out for known arguments.
    pub fn count_value(&self) {
        if let Some(left) = self.values_left.get() {
            self.values_left.set(Some(left.saturating_sub(1)));
        }
    }

    /// From then on, whatever is not known yet counts as unknown.
    pub fn is_over(&self) -> bool {
        let is_late = |deadline| Instant::now() > deadline;
        let is_over = self.values_left.get() == Some(0) || self.deadline.get().is_some_and(is_late);
        if is_over {
            leave_out();
            give_up();
        }
        is_over
    }
}

/// Runs something at the end, also after a panic.
pub struct OnDrop<F: FnMut()>(pub F);

impl<F: FnMut()> Drop for OnDrop<F> {
    fn drop(&mut self) {
        (self.0)();
    }
}
