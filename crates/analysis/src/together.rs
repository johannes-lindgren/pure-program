//! What threads that check the same program find out for each other. Each has a
//! TypeScript of its own, so they can only tell each other about places in the code.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use pure_typescript::{Node, Program, ResolvedModules, apart};

use crate::callees::{MembersInFiles, WritesInFiles};
use crate::effect_files::Generator;
use crate::portable::Search;
use crate::reads::UsesInFile;

/// A place that means the same for all threads.
#[derive(Clone, Debug)]
pub struct Address {
    file: Arc<str>,
    index: u32,
}

impl Address {
    pub fn of(node: Node) -> Self {
        Self {
            file: node.file.file_name.as_str().into(),
            index: node.index(),
        }
    }

    pub fn find<'a>(&self, program: &'a Program<'a>) -> Node<'a> {
        let file = program.file(&self.file);
        file.expect("all threads have the same files")
            .node_at(self.index)
    }
}

/// One for all threads of a check.
#[derive(Default)]
pub struct Together {
    pub other_files: Parts<Vec<UsesInFile>>,
    pub writes: Search<WritesInFiles>,
    pub members: Search<MembersInFiles>,
    pub modules: Arc<ResolvedModules>,
}

/// One of the threads.
#[derive(Clone, Default)]
pub struct Worker {
    pub together: Arc<Together>,
    /// Works out the effects of libraries that have none yet.
    pub generator: Option<Arc<dyn Generator>>,
    /// Which one it is, and how many there are.
    pub index: usize,
    pub count: usize,
}

impl Worker {
    /// Where to start with a number of parts, so that threads do not all want the same.
    pub fn first_of(&self, parts: usize) -> usize {
        parts * self.index / self.count.max(1)
    }
}

/// Work that threads divide. Each part is done once, by the first that comes to it.
pub struct Parts<Answer> {
    parts: Mutex<Vec<Part<Answer>>>,
    changed: Condvar,
}

enum Part<Answer> {
    Free,
    Taken,
    Done(Arc<Answer>),
}

impl<Answer> Default for Parts<Answer> {
    fn default() -> Self {
        Self {
            parts: Mutex::default(),
            changed: Condvar::new(),
        }
    }
}

/// Gives a part back that was not finished, so that no other thread waits forever.
struct Taken<'p, Answer> {
    parts: &'p Parts<Answer>,
    index: usize,
}

impl<Answer> Drop for Taken<'_, Answer> {
    fn drop(&mut self) {
        let part = &mut self.parts.lock()[self.index];
        if matches!(part, Part::Taken) {
            *part = Part::Free;
        }
        self.parts.changed.notify_all();
    }
}

impl<Answer> Parts<Answer> {
    fn lock(&self) -> MutexGuard<'_, Vec<Part<Answer>>> {
        // Nothing panics while it has the lock.
        self.parts.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The answers for all parts. The thread that asks does those that are left, starting with
    /// `first`, and then waits for the others. `work` must not ask for this again.
    pub fn all(
        &self,
        count: usize,
        first: usize,
        work: impl Fn(usize) -> Answer,
    ) -> Vec<Arc<Answer>> {
        let mut parts = self.lock();
        if parts.is_empty() {
            parts.extend((0..count).map(|_| Part::Free));
        }
        loop {
            let is_free = |index: &usize| matches!(parts[*index], Part::Free);
            let mut order = (first..count).chain(0..first.min(count));
            if let Some(index) = order.find(is_free) {
                parts[index] = Part::Taken;
                drop(parts);
                let taken = Taken { parts: self, index };
                let answer = Arc::new(apart(|| work(index)));
                self.lock()[index] = Part::Done(answer);
                drop(taken);
                parts = self.lock();
                continue;
            }
            let done = parts.iter().map(|part| match part {
                Part::Done(answer) => Some(answer.clone()),
                _ => None,
            });
            if let Some(answers) = done.collect() {
                return answers;
            }
            let waited = self.changed.wait(parts);
            parts = waited.unwrap_or_else(PoisonError::into_inner);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::Parts;

    #[test]
    fn does_each_part_once() {
        let parts = Parts::default();
        let count = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for first in 0..4 {
                let (parts, count) = (&parts, &count);
                scope.spawn(move || {
                    let answers = parts.all(20, first * 5, |index| {
                        count.fetch_add(1, Ordering::Relaxed);
                        index * 2
                    });
                    let answers: Vec<_> = answers.iter().map(|answer| **answer).collect();
                    let expected: Vec<_> = (0..20).map(|index| index * 2).collect();
                    assert_eq!(answers, expected);
                });
            }
        });
        assert_eq!(count.into_inner(), 20);
    }

    #[test]
    fn gives_back_what_failed() {
        let parts = Parts::default();
        let fail = || parts.all(2, 0, |_| -> usize { panic!("no") });
        assert!(catch_unwind(AssertUnwindSafe(fail)).is_err());
        assert_eq!(parts.all(2, 1, |index| index).len(), 2);
    }
}
