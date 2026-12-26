//! Answers that are remembered, also where finding an answer leads back to the same question.
//!
//! Code can go in circles: two functions that call each other, for example. A question
//! that is still open then gets an assumption as its answer, so what is found depends on
//! where the search started. That would give other problems with another number of
//! threads, since each thread asks other questions first.
//!
//! So only answers without a circle are kept for good. They are always the same. The
//! others are kept for one part of the work, such as the check of one file. Each part
//! starts without them, and asks its questions in the same order each time.

use std::cell::{OnceCell, RefCell};
use std::hash::Hash;
use std::rc::Rc;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::stack::check_depth;

/// A question that is being answered.
struct Open {
    /// The moment at which it was asked.
    since: u64,
    /// Whether the answer depends on an assumption, or on an answer that does.
    is_passing: bool,
    /// The questions that are open around it, or are the same, for which the best answer was
    /// assumed. They are known by the moment at which they were asked, and in order.
    relies_on: Vec<u64>,
}

/// Work that starts without the answers that depend on where a search started.
#[derive(Default)]
struct Part {
    id: u64,
    open: Vec<Open>,
    /// The questions for which an assumption turned out to be wrong.
    refuted: FxHashSet<u64>,
}

impl Part {
    fn is_open(&self, question: u64) -> bool {
        let found = self.open.binary_search_by_key(&question, |open| open.since);
        found.is_ok()
    }

    fn mark(&mut self) {
        if let Some(last) = self.open.last_mut() {
            last.is_passing = true;
        }
    }

    /// Adds what the last question relies on, as far as that is not certain by now.
    fn rely_on(&mut self, questions: &[u64]) {
        for &question in questions {
            if !self.is_open(question) {
                continue;
            }
            let last = self.open.last_mut().expect("that one is open");
            if let Err(place) = last.relies_on.binary_search(&question) {
                last.relies_on.insert(place, question);
            }
        }
    }
}

struct Work {
    /// Counts what happens.
    now: u64,
    part: Part,
    /// The parts in which this one started, from the first to the last.
    outer: Vec<Part>,
}

impl Work {
    fn tick(&mut self) -> u64 {
        self.now += 1;
        self.now
    }

    fn is_going_on(&self, id: u64) -> bool {
        self.part.id == id || self.outer.iter().any(|part| part.id == id)
    }
}

thread_local! {
    static WORK: RefCell<Work> = RefCell::new(Work {
        now: 0,
        part: Part::default(),
        outer: vec![],
    });
}

/// Does a part of the work. What it finds does not depend on what was asked before.
pub fn apart<Answer>(work: impl FnOnce() -> Answer) -> Answer {
    struct Done;
    impl Drop for Done {
        fn drop(&mut self) {
            WORK.with_borrow_mut(|work| {
                work.part = work.outer.pop().expect("it was put there");
            });
        }
    }
    WORK.with_borrow_mut(|work| {
        let part = Part {
            id: work.tick(),
            ..Part::default()
        };
        let outer = std::mem::replace(&mut work.part, part);
        work.outer.push(outer);
    });
    let _done = Done;
    work()
}

/// A number for the part that is being done now.
pub fn current_part() -> u64 {
    WORK.with_borrow(|work| work.part.id)
}

/// Tells that something was left out of the answers to all open questions, for a reason
/// that has nothing to do with the code, such as the time. So they are not kept for good.
pub fn leave_out() {
    WORK.with_borrow_mut(|work| work.part.mark());
}

/// Ends a question, also after a panic.
struct Asked;

impl Asked {
    fn new() -> Self {
        WORK.with_borrow_mut(|work| {
            let since = work.tick();
            work.part.open.push(Open {
                since,
                is_passing: false,
                relies_on: vec![],
            });
        });
        Self
    }

    /// What the answer relies on. `None` if it can be kept for good.
    fn relies_on(&self) -> Option<Rc<[u64]>> {
        WORK.with_borrow(|work| {
            let last = work.part.open.last().expect("this one is open");
            last.is_passing.then(|| last.relies_on.as_slice().into())
        })
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        WORK.with_borrow_mut(|work| {
            let ended = work.part.open.pop().expect("this one is open");
            if ended.is_passing {
                work.part.mark();
                work.part.rely_on(&ended.relies_on);
            }
        });
    }
}

struct Passing<Answer> {
    answer: Answer,
    relies_on: Rc<[u64]>,
}

/// What a memory only keeps for one part of the work.
struct InPart<Key, Answer> {
    part: u64,
    /// The questions that are open, and how many were open before each.
    open: FxHashMap<Key, usize>,
    answers: FxHashMap<Key, Passing<Answer>>,
}

/// Answers that are remembered.
pub struct Memory<Key, Answer> {
    answers: RefCell<FxHashMap<Key, Answer>>,
    /// The last one is for the current part, if that has any.
    in_parts: RefCell<Vec<InPart<Key, Answer>>>,
}

impl<Key, Answer> Default for Memory<Key, Answer> {
    fn default() -> Self {
        Self {
            answers: RefCell::default(),
            in_parts: RefCell::default(),
        }
    }
}

impl<Key: Eq + Hash, Answer: Clone> Memory<Key, Answer> {
    pub fn known(&self, key: &Key) -> Option<Answer> {
        check_depth();
        if let Some(answer) = self.answers.borrow().get(key) {
            return Some(answer.clone());
        }
        let in_parts = self.in_parts.borrow();
        let in_part = in_parts.last()?;
        WORK.with_borrow_mut(|work| {
            if in_part.part != work.part.id {
                return None;
            }
            let known = in_part.answers.get(key)?;
            let is_refuted = |question| work.part.refuted.contains(question);
            if known.relies_on.iter().any(is_refuted) {
                return None;
            }
            work.part.mark();
            work.part.rely_on(&known.relies_on);
            Some(known.answer.clone())
        })
    }

    /// Whether an answer is known that is kept for good.
    pub fn is_kept(&self, key: &Key) -> bool {
        self.answers.borrow().contains_key(key)
    }

    /// Keeps an answer that does not come from other questions.
    pub fn know(&self, key: Key, answer: Answer) {
        self.answers.borrow_mut().insert(key, answer);
    }

    fn with_part<Found>(&self, change: impl FnOnce(&mut InPart<Key, Answer>) -> Found) -> Found {
        let mut in_parts = self.in_parts.borrow_mut();
        let part = WORK.with_borrow(|work| {
            while in_parts
                .last()
                .is_some_and(|last| !work.is_going_on(last.part))
            {
                in_parts.pop();
            }
            work.part.id
        });
        if in_parts.last().is_none_or(|last| last.part != part) {
            in_parts.push(InPart {
                part,
                open: FxHashMap::default(),
                answers: FxHashMap::default(),
            });
        }
        change(in_parts.last_mut().expect("it was just added"))
    }

    fn keep(&self, relies_on: Option<Rc<[u64]>>, key: Key, answer: Answer) {
        if let Some(relies_on) = relies_on {
            self.with_part(|part| part.answers.insert(key, Passing { answer, relies_on }));
        } else {
            self.know(key, answer);
        }
    }

    /// `ask` can ask other questions of the same kind, but not this one.
    pub fn get(&self, key: Key, ask: impl FnOnce() -> Answer) -> Answer {
        self.get_with_others(key, || (ask(), vec![]))
    }

    /// The same, where finding the answer also gives those to other questions.
    pub fn get_with_others(
        &self,
        key: Key,
        ask: impl FnOnce() -> (Answer, Vec<(Key, Answer)>),
    ) -> Answer {
        if let Some(known) = self.known(&key) {
            return known;
        }
        let asked = Asked::new();
        let (answer, others) = ask();
        let relies_on = asked.relies_on();
        for (other, answer) in others {
            self.keep(relies_on.clone(), other, answer);
        }
        self.keep(relies_on, key, answer.clone());
        answer
    }

    /// Whether the answer to a question is being looked for. What is found by that is not kept for good.
    pub fn is_asked(&self, key: &Key) -> bool {
        self.is_open(key, false)
    }

    /// Whether a question is open. What is found by that is not kept for good, and with
    /// `can_be_refuted` not at all if the answer is not what was assumed.
    fn is_open(&self, key: &Key, can_be_refuted: bool) -> bool {
        let in_parts = self.in_parts.borrow();
        let Some(in_part) = in_parts.last() else {
            return false;
        };
        WORK.with_borrow_mut(|work| {
            if in_part.part != work.part.id {
                return false;
            }
            let Some(&place) = in_part.open.get(key) else {
                return false;
            };
            work.part.mark();
            if can_be_refuted {
                work.part.rely_on(&[work.part.open[place].since]);
            }
            true
        })
    }

    /// The same as `get`, for questions that can lead to themselves. `worst` is what counts
    /// where they do, so it has to be right without knowing anything.
    pub fn get_or(
        &self,
        key: Key,
        worst: impl FnOnce() -> Answer,
        ask: impl FnOnce() -> Answer,
    ) -> Answer
    where
        Key: Clone,
    {
        if self.is_open(&key, false) {
            return worst();
        }
        self.find(key, ask, |_| false)
    }

    /// The same, but where the question leads to itself, that adds nothing to `best`. If
    /// something else does, what was found with that assumption does not count.
    pub fn get_unless(
        &self,
        key: Key,
        best: impl Fn() -> Answer,
        ask: impl FnOnce() -> Answer,
    ) -> Answer
    where
        Key: Clone,
        Answer: PartialEq,
    {
        if self.is_open(&key, true) {
            return best();
        }
        self.find(key, ask, |answer| *answer != best())
    }

    fn find(
        &self,
        key: Key,
        ask: impl FnOnce() -> Answer,
        is_refuted: impl FnOnce(&Answer) -> bool,
    ) -> Answer
    where
        Key: Clone,
    {
        if let Some(known) = self.known(&key) {
            return known;
        }
        let asked = Asked::new();
        let place = WORK.with_borrow(|work| work.part.open.len() - 1);
        self.with_part(|part| part.open.insert(key.clone(), place));
        let answer = {
            let _closing = Closing {
                memory: self,
                key: &key,
            };
            ask()
        };
        WORK.with_borrow_mut(|work| {
            let own = &mut work.part.open[place];
            // Its own answer is right either way.
            if own.relies_on.last() == Some(&own.since) {
                own.relies_on.pop();
                if is_refuted(&answer) {
                    work.part.refuted.insert(own.since);
                }
            }
        });
        self.keep(asked.relies_on(), key, answer.clone());
        answer
    }
}

struct Closing<'m, Key: Eq + Hash, Answer: Clone> {
    memory: &'m Memory<Key, Answer>,
    key: &'m Key,
}

impl<Key: Eq + Hash, Answer: Clone> Drop for Closing<'_, Key, Answer> {
    fn drop(&mut self) {
        self.memory.with_part(|part| part.open.remove(self.key));
    }
}

/// Something about the whole program, which is found once.
pub struct Once<Answer>(OnceCell<Answer>);

impl<Answer> Default for Once<Answer> {
    fn default() -> Self {
        Self(OnceCell::new())
    }
}

impl<Answer> Once<Answer> {
    pub fn get(&self, find: impl FnOnce() -> Answer) -> &Answer {
        self.0.get_or_init(|| apart(find))
    }
}
