//! Answers of TypeScript itself.

use std::cell::RefCell;
use std::hash::Hash;

use rustc_hash::FxHashMap;

use crate::stack::check_depth;

/// Does the same as a [`Memory`](crate::Memory) for questions that only TypeScript answers. None of those leads to
/// a question of the analysis, so there are no circles to look for, which makes this much faster.
pub(crate) struct Table<Key, Answer>(RefCell<FxHashMap<Key, Answer>>);

impl<Key, Answer> Default for Table<Key, Answer> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<Key: Eq + Hash, Answer: Clone> Table<Key, Answer> {
    pub fn known(&self, key: &Key) -> Option<Answer> {
        check_depth();
        self.0.borrow().get(key).cloned()
    }

    /// `ask` can ask other questions of the same kind.
    pub fn get(&self, key: Key, ask: impl FnOnce() -> Answer) -> Answer {
        if let Some(known) = self.known(&key) {
            return known;
        }
        let answer = ask();
        self.0.borrow_mut().insert(key, answer.clone());
        answer
    }
}
