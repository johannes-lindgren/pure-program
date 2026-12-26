//! Answers that are remembered, also where finding an answer leads back to the same question.
//!
//! Code can go in circles: two functions that call each other, for example. A question
//! that is still open then gets an assumption as its answer. Whatever is found with that
//! assumption only counts while the question is open. An answer is only kept for good if it
//! is the one that the question has on its own. So answers never depend on what was
//! asked before, which would be different with another number of threads.

use std::cell::RefCell;
use std::hash::Hash;

use rustc_hash::FxHashMap;

use crate::stack::check_depth;

/// Questions that lead to each other are in one group.
type Group = u32;

/// A question that is being answered.
struct Open {
    /// Tells it apart from others that were at the same depth.
    id: u64,
    /// The depth of the first open question of which the answer was assumed since this one was opened.
    leads_to: usize,
    group: Option<Group>,
    /// Whether something was left out because it took too long or went too deep.
    is_incomplete: bool,
}

#[derive(Default)]
struct Questions {
    open: Vec<Open>,
    next_id: u64,
    /// For each group, the one that it was joined with.
    joined: Vec<Group>,
    /// For each group, how many of its questions are open.
    open_in: Vec<u32>,
    /// The answers that were found between these moments relied on an assumption that was wrong.
    refuted: Vec<(u64, u64)>,
}

impl Questions {
    fn root_of(&mut self, group: Group) -> Group {
        let mut root = group;
        while self.joined[root as usize] != root {
            let next = self.joined[root as usize];
            self.joined[root as usize] = self.joined[next as usize];
            root = next;
        }
        root
    }

    fn is_group_open(&mut self, group: Group) -> bool {
        let root = self.root_of(group);
        self.open_in[root as usize] > 0
    }

    /// The group of an open question, which it gets if it has none.
    fn group_at(&mut self, depth: usize) -> Group {
        if let Some(group) = self.open[depth].group {
            return group;
        }
        let group = self.joined.len() as Group;
        self.joined.push(group);
        self.open_in.push(1);
        self.open[depth].group = Some(group);
        group
    }

    fn join(&mut self, one: Group, other: Group) {
        let (one, other) = (self.root_of(one), self.root_of(other));
        if one != other {
            self.joined[one as usize] = other;
            self.open_in[other as usize] += self.open_in[one as usize];
        }
    }

    fn tick(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn start(&mut self, group: Option<Group>) -> usize {
        if let Some(group) = group {
            let root = self.root_of(group);
            self.open_in[root as usize] += 1;
        }
        let id = self.tick();
        self.open.push(Open {
            id,
            leads_to: usize::MAX,
            group,
            is_incomplete: false,
        });
        self.open.len() - 1
    }

    /// Ends the last question, and tells how long its answer counts.
    fn end(&mut self) -> (Lifetime, Option<Group>) {
        let depth = self.open.len() - 1;
        let is_in_circle = self.open[depth].leads_to < depth;
        if is_in_circle {
            // Everything in between is in the same circle.
            let (own, outer) = (self.group_at(depth), self.group_at(depth - 1));
            self.join(own, outer);
        }
        let ended = self.open.pop().expect("it was opened");
        if let Some(group) = ended.group {
            let root = self.root_of(group);
            self.open_in[root as usize] -= 1;
        }
        let Some(outer) = self.open.last_mut() else {
            self.refuted.clear();
            let lifetime = if ended.is_incomplete {
                Lifetime::None
            } else {
                Lifetime::Forever
            };
            return (lifetime, ended.group);
        };
        outer.is_incomplete |= ended.is_incomplete;
        if is_in_circle {
            outer.leads_to = outer.leads_to.min(ended.leads_to);
        }
        let lifetime = if ended.is_incomplete {
            Lifetime::During(0, self.open[0].id)
        } else if is_in_circle {
            Lifetime::During(ended.leads_to, self.open[ended.leads_to].id)
        } else {
            Lifetime::Forever
        };
        (lifetime, ended.group)
    }
}

#[derive(Clone, Copy)]
enum Lifetime {
    Forever,
    /// Only while the question at this depth is open, which has this id.
    During(usize, u64),
    None,
}

thread_local! {
    static QUESTIONS: RefCell<Questions> = RefCell::default();
}

/// Tells that something was left out of the answers to all open questions, for a reason
/// that has nothing to do with the code, such as the time. So they are not kept.
pub fn leave_out() {
    QUESTIONS.with_borrow_mut(|questions| {
        if let Some(last) = questions.open.last_mut() {
            last.is_incomplete = true;
        }
    });
}

/// Ends a question, also after a panic.
struct Asked {
    is_done: bool,
}

impl Asked {
    fn done(mut self) -> (Lifetime, Option<Group>) {
        self.is_done = true;
        QUESTIONS.with_borrow_mut(Questions::end)
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        if !self.is_done {
            QUESTIONS.with_borrow_mut(Questions::end);
        }
    }
}

struct Passing<Answer> {
    answer: Answer,
    depth: usize,
    id: u64,
    found_at: u64,
}

/// What is only needed where code goes in circles.
struct Circles<Key, Answer> {
    /// The depth of each question that is open now.
    open: FxHashMap<Key, usize>,
    /// The answers that only count while another question is open.
    passing: FxHashMap<Key, Passing<Answer>>,
    groups: FxHashMap<Key, Group>,
}

/// Answers that are remembered.
pub struct Memory<Key, Answer> {
    answers: RefCell<FxHashMap<Key, Answer>>,
    circles: RefCell<Circles<Key, Answer>>,
}

impl<Key, Answer> Default for Memory<Key, Answer> {
    fn default() -> Self {
        Self {
            answers: RefCell::default(),
            circles: RefCell::new(Circles {
                open: FxHashMap::default(),
                passing: FxHashMap::default(),
                groups: FxHashMap::default(),
            }),
        }
    }
}

impl<Key: Eq + Hash, Answer: Clone> Memory<Key, Answer> {
    pub fn known(&self, key: &Key) -> Option<Answer> {
        check_depth();
        let circles = self.circles.borrow();
        if circles.groups.is_empty() && circles.passing.is_empty() {
            return self.answers.borrow().get(key).cloned();
        }
        let group = circles.groups.get(key).copied();
        let is_free = group.is_none_or(|group| {
            !QUESTIONS.with_borrow_mut(|questions| questions.is_group_open(group))
        });
        if is_free && let Some(answer) = self.answers.borrow().get(key) {
            return Some(answer.clone());
        }
        let passing = circles.passing.get(key)?;
        let does_count = QUESTIONS.with_borrow_mut(|questions| {
            let does_count = questions
                .open
                .get(passing.depth)
                .is_some_and(|open| open.id == passing.id)
                && !questions
                    .refuted
                    .iter()
                    .any(|&(from, to)| from < passing.found_at && passing.found_at < to);
            if does_count && let Some(last) = questions.open.last_mut() {
                last.leads_to = last.leads_to.min(passing.depth);
            }
            does_count
        });
        does_count.then(|| passing.answer.clone())
    }

    /// Keeps an answer that does not come from other questions.
    pub fn know(&self, key: Key, answer: Answer) {
        self.answers.borrow_mut().insert(key, answer);
    }

    fn open(&self, key: &Key) -> (Asked, usize) {
        let group = self.circles.borrow().groups.get(key).copied();
        let depth = QUESTIONS.with_borrow_mut(|questions| questions.start(group));
        (Asked { is_done: false }, depth)
    }

    fn close(&self, asked: Asked, key: Key, answer: &Answer)
    where
        Key: Clone,
    {
        let (lifetime, group) = asked.done();
        self.keep(lifetime, group, key, answer);
    }

    /// Puts a question in a group, and in those that it is in already.
    fn join(&self, key: &Key, group: Group)
    where
        Key: Clone,
    {
        let mut circles = self.circles.borrow_mut();
        if let Some(known) = circles.groups.insert(key.clone(), group) {
            QUESTIONS.with_borrow_mut(|questions| questions.join(known, group));
        }
    }

    fn keep(&self, lifetime: Lifetime, group: Option<Group>, key: Key, answer: &Answer)
    where
        Key: Clone,
    {
        if let Some(group) = group {
            self.join(&key, group);
        }
        match lifetime {
            Lifetime::Forever => {
                self.answers.borrow_mut().insert(key, answer.clone());
            }
            Lifetime::During(depth, id) => {
                let passing = Passing {
                    answer: answer.clone(),
                    depth,
                    id,
                    found_at: QUESTIONS.with_borrow_mut(Questions::tick),
                };
                self.circles.borrow_mut().passing.insert(key, passing);
            }
            Lifetime::None => {}
        }
    }

    /// `ask` can ask other questions of the same kind.
    pub fn get(&self, key: Key, ask: impl FnOnce() -> Answer) -> Answer
    where
        Key: Clone,
    {
        if let Some(known) = self.known(&key) {
            return known;
        }
        let (asked, _) = self.open(&key);
        let answer = ask();
        self.close(asked, key, &answer);
        answer
    }

    /// Whether a question is open. What is found by that only counts while it is.
    pub fn is_open(&self, key: &Key) -> bool {
        let Some(depth) = self.circles.borrow().open.get(key).copied() else {
            return false;
        };
        QUESTIONS.with_borrow_mut(|questions| {
            if let Some(last) = questions.open.last_mut() {
                last.leads_to = last.leads_to.min(depth);
            }
        });
        true
    }

    /// The same as `get`, for questions that can lead to themselves. `assumed` has to be the
    /// worst answer: without knowing anything, it is right.
    pub fn get_or(
        &self,
        key: Key,
        assumed: impl FnOnce() -> Answer,
        ask: impl FnOnce() -> Answer,
    ) -> Answer
    where
        Key: Clone,
    {
        self.get_in_circles(key, assumed, ask, |_| false)
    }

    /// The same, but `assumed` is the best answer: what leads back to the question adds
    /// nothing to it. If something else does, what was found with the assumption does not count.
    pub fn get_unless(
        &self,
        key: Key,
        assumed: impl Fn() -> Answer,
        ask: impl FnOnce() -> Answer,
    ) -> Answer
    where
        Key: Clone,
        Answer: PartialEq,
    {
        self.get_in_circles(key, &assumed, ask, |answer| *answer != assumed())
    }

    /// The same as `get`, where finding the answer also gives those of other questions.
    /// Those have to depend on the same things.
    pub fn get_with_others(
        &self,
        key: Key,
        ask: impl FnOnce() -> (Answer, Vec<(Key, Answer)>),
    ) -> Answer
    where
        Key: Clone,
    {
        if let Some(known) = self.known(&key) {
            return known;
        }
        let (asked, _) = self.open(&key);
        let (answer, others) = ask();
        let (lifetime, group) = asked.done();
        if let Lifetime::Forever = lifetime {
            let mut answers = self.answers.borrow_mut();
            for (other, answer) in others {
                if let Some(group) = group {
                    self.join(&other, group);
                }
                answers.insert(other, answer);
            }
        }
        self.keep(lifetime, group, key, &answer);
        answer
    }

    /// Looks for the answer with `ask`, and gives `assumed` where that leads back to the
    /// same question. `is_refuted` tells whether what was found with that is wrong.
    pub fn get_in_circles(
        &self,
        key: Key,
        assumed: impl FnOnce() -> Answer,
        ask: impl FnOnce() -> Answer,
        is_refuted: impl FnOnce(&Answer) -> bool,
    ) -> Answer
    where
        Key: Clone,
    {
        if self.is_open(&key) {
            return assumed();
        }
        if let Some(known) = self.known(&key) {
            return known;
        }
        let (asked, depth) = self.open(&key);
        self.circles.borrow_mut().open.insert(key.clone(), depth);
        let answer = {
            let _done = Closing {
                memory: self,
                key: &key,
            };
            ask()
        };
        QUESTIONS.with_borrow_mut(|questions| {
            let open = &questions.open[depth];
            if open.leads_to <= depth && is_refuted(&answer) {
                let from = open.id;
                let to = questions.tick();
                questions.refuted.retain(|&(start, _)| start < from);
                questions.refuted.push((from, to));
            }
        });
        self.close(asked, key, &answer);
        answer
    }
}

struct Closing<'m, Key: Eq + Hash, Answer> {
    memory: &'m Memory<Key, Answer>,
    key: &'m Key,
}

impl<Key: Eq + Hash, Answer> Drop for Closing<'_, Key, Answer> {
    fn drop(&mut self) {
        self.memory.circles.borrow_mut().open.remove(self.key);
    }
}
