//! Keeps code that is too hard to follow from holding up the check.

use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};

use pure_typescript::leave_out;
use rustc_hash::FxHashMap;

const DEFAULT_LIMIT: f64 = 10_000.0;

#[derive(Default)]
pub struct TimeLimit {
    /// What was spent on each file that is checked, including what it imports and calls.
    spent: RefCell<FxHashMap<String, Duration>>,
    deadline: Cell<Option<Instant>>,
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
            spent.insert(file_name.to_owned(), before + start.elapsed());
        });
        run()
    }

    /// From then on, whatever is not known yet counts as unknown.
    pub fn is_over(&self) -> bool {
        let is_over = self
            .deadline
            .get()
            .is_some_and(|deadline| Instant::now() > deadline);
        if is_over {
            leave_out();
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
