//! Reads the code of several libraries at once while threads check a project.
//!
//! Files of a project mostly use the same libraries, so all threads soon wait for the same one.
//! As soon as one library is missing, this also reads the others that the project imports.

use std::collections::{HashMap, VecDeque};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use pure_analysis::Described;
use serde_json::Value;

use crate::generate::{Processes, read_apart};

/// What reading a library gives, and how long it took.
pub type Reading = (Result<Described, String>, Duration);

enum State {
    Waiting,
    Started,
    Done(Reading),
    /// Somebody has the answer.
    Taken,
}

#[derive(Default)]
struct Content {
    /// By the JavaScript file that the import path leads to.
    libraries: HashMap<String, State>,
    queue: VecDeque<String>,
    is_needed: bool,
    is_over: bool,
}

#[derive(Default)]
pub struct Ahead {
    content: Mutex<Content>,
    changed: Condvar,
    processes: Processes,
}

/// Ends the work, also after an error.
pub struct Ending<'w>(&'w Ahead);

impl Drop for Ending<'_> {
    fn drop(&mut self) {
        self.0.lock().is_over = true;
        self.0.processes.stop();
        self.0.changed.notify_all();
    }
}

impl Ahead {
    fn lock(&self) -> MutexGuard<'_, Content> {
        // Each change is complete, also if a thread stops.
        self.content.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn wait<'c>(&self, content: MutexGuard<'c, Content>) -> MutexGuard<'c, Content> {
        let waited = self.changed.wait(content);
        waited.unwrap_or_else(PoisonError::into_inner)
    }

    /// Everything stops when this is dropped.
    pub fn ending(&self) -> Ending<'_> {
        Ending(self)
    }

    /// Waits until a library is missing. `false` if none was to the end.
    pub fn wait_until_needed(&self) -> bool {
        let mut content = self.lock();
        while !content.is_needed && !content.is_over {
            content = self.wait(content);
        }
        !content.is_over
    }

    /// Reads this file too when there is time.
    pub fn expect(&self, file: &str) {
        let mut content = self.lock();
        if !content.libraries.contains_key(file) {
            content.libraries.insert(file.to_owned(), State::Waiting);
            content.queue.push_back(file.to_owned());
            self.changed.notify_all();
        }
    }

    /// The answer for a file that a thread needs now. `None` if it has to read that itself.
    pub fn read(&self, file: &str) -> Option<Reading> {
        let mut content = self.lock();
        content.is_needed = true;
        match content.libraries.get(file) {
            Some(State::Taken) => return None,
            Some(State::Started | State::Done(_)) => {}
            Some(State::Waiting) | None => {
                content.queue.retain(|other| other != file);
                content.queue.push_front(file.to_owned());
                content.libraries.insert(file.to_owned(), State::Waiting);
            }
        }
        self.changed.notify_all();
        loop {
            if content.is_over {
                return None;
            }
            match content.libraries.get_mut(file) {
                Some(state @ State::Done(_)) => {
                    let State::Done(reading) = std::mem::replace(state, State::Taken) else {
                        return None;
                    };
                    return Some(reading);
                }
                // Another import path leads to the same file.
                Some(State::Taken) | None => return None,
                Some(State::Waiting | State::Started) => content = self.wait(content),
            }
        }
    }

    /// Reads libraries until the check is done. Several threads can do that.
    pub fn work(&self, input: &Value) {
        let mut content = self.lock();
        while !content.is_over {
            let Some(file) = content.queue.pop_front() else {
                content = self.wait(content);
                continue;
            };
            content.libraries.insert(file.clone(), State::Started);
            drop(content);
            let start = Instant::now();
            let answer = read_apart(input, &[&file], Some(&self.processes));
            content = self.lock();
            let done = State::Done((answer, start.elapsed()));
            content.libraries.insert(file, done);
            self.changed.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Ahead, State};

    #[test]
    fn gives_each_answer_once() {
        let ahead = Ahead::default();
        let reading = (Err("no".to_owned()), std::time::Duration::ZERO);
        let done = State::Done(reading);
        ahead.lock().libraries.insert("a.js".to_owned(), done);
        assert!(ahead.read("a.js").is_some());
        assert!(ahead.read("a.js").is_none());
    }

    #[test]
    fn stops_with_the_check() {
        let ahead = Ahead::default();
        std::thread::scope(|scope| {
            let ending = ahead.ending();
            let needed = scope.spawn(|| ahead.wait_until_needed());
            let asked = scope.spawn(|| ahead.read("a.js"));
            assert!(needed.join().expect("it does not panic"));
            drop(ending);
            assert!(asked.join().expect("it does not panic").is_none());
            ahead.work(&json!({}));
        });
        assert!(!ahead.wait_until_needed());
    }
}
