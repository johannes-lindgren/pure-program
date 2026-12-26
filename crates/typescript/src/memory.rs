//! Answers that are remembered, also where finding an answer leads back to the same question.
//!
//! Code can go in circles: two functions that call each other, for example. A question
//! that is still open then gets an assumption as its answer, so what is found depends on
//! where the search started. That would give other problems with another number of
//! threads, since each thread asks other questions first. So this is what is kept:
//!
//! - An answer without a circle is kept for good. It is always the same.
//! - So is the answer to the question where a circle was entered and left again. It counts
//!   where no question of that circle is open, or has another answer. For those, a new
//!   search starts, so that each has the answer that it would have as the first question.
//! - In a large circle, that would take too long. All of its answers are kept, but only
//!   for one part of the work, such as the check of one file. Each part starts without
//!   them, and asks its questions in the same order each time.

use std::cell::{OnceCell, RefCell};
use std::hash::Hash;
use std::rc::Rc;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::stack::check_depth;

/// How many other questions a circle can have to start a new search for each of them.
const MAX_SMALL: usize = 10;

/// The same each time that a question is asked, unlike its id.
type Number = u32;

/// A small circle of questions that lead to each other.
type Circle = u32;

/// A question that is being answered.
struct Open {
    /// The moment at which it was asked, which tells it apart from all others.
    id: u64,
    /// The place of the first open question for which something was assumed.
    leads_to: usize,
    /// Whether the answer depends on something that is only kept for this part.
    is_for_part: bool,
    /// `None` if its answer is never assumed.
    number: Option<Number>,
    /// The questions inside of this one that lead to one that is open. There is no need to
    /// know more of them than a small circle has.
    in_circle: Vec<Number>,
    /// The questions that are open around it, or are the same, for which the best answer was
    /// assumed, in order.
    relies_on: Vec<u64>,
    /// The circles that were needed to find the answer.
    circles: Vec<Circle>,
    /// How many questions were in [`Part::closed`] when it was asked.
    closed_before: usize,
}

/// Work that starts without the answers that depend on where a search started.
#[derive(Default)]
struct Part {
    id: u64,
    open: Vec<Open>,
    /// The questions for which an assumption turned out to be wrong.
    refuted: FxHashSet<u64>,
    /// What the answers rely on that were the same as what was assumed.
    confirmed: FxHashMap<u64, Rc<[u64]>>,
    /// For questions that led to one before it, which one that was.
    led_to: FxHashMap<u64, u64>,
    /// The questions where a large circle was entered.
    large: FxHashSet<u64>,
    /// The questions that led to one that is still open.
    closed: Vec<Number>,
    /// The questions that are open, or have an answer that is only for this part, with how
    /// often that is so.
    busy: FxHashMap<Number, usize>,
    /// For each circle that has some of those, how many.
    blocked: FxHashMap<Circle, usize>,
}

impl Part {
    fn place_of(&self, question: u64) -> Option<usize> {
        let found = self.open.binary_search_by_key(&question, |open| open.id);
        found.ok()
    }

    fn mark(&mut self) {
        if let Some(last) = self.open.last_mut() {
            last.is_for_part = true;
        }
    }

    fn lead_to(&mut self, place: usize) {
        if let Some(last) = self.open.last_mut() {
            last.leads_to = last.leads_to.min(place);
        }
    }

    /// Adds what the last question relies on, as far as that is not certain by now.
    /// `false` if it was wrong.
    fn rely_on(&mut self, questions: &[u64]) -> bool {
        let mut open = vec![];
        let mut seen = FxHashSet::default();
        let mut next = questions.to_vec();
        while let Some(question) = next.pop() {
            if !seen.insert(question) {
                continue;
            }
            if self.refuted.contains(&question) {
                return false;
            }
            if self.place_of(question).is_some() {
                open.push(question);
            } else if let Some(others) = self.confirmed.get(&question) {
                next.extend(others.iter());
            }
        }
        if let Some(last) = self.open.last_mut() {
            for question in open {
                if let Err(place) = last.relies_on.binary_search(&question) {
                    last.relies_on.insert(place, question);
                }
            }
        }
        true
    }

    /// Whether an answer still counts. If so, the last question depends on the same.
    fn uses(&mut self, relies_on: &[u64], until: Until) -> bool {
        if let Until::Closed(mut question) = until {
            while let Some(&next) = self.led_to.get(&question) {
                question = next;
            }
            if let Some(place) = self.place_of(question) {
                let does_count = self.rely_on(relies_on);
                if does_count {
                    self.lead_to(place);
                }
                return does_count;
            }
            if !self.large.contains(&question) {
                return false;
            }
        }
        let does_count = self.rely_on(relies_on);
        if does_count {
            self.mark();
        }
        does_count
    }
}

/// The small circles that were found.
#[derive(Default)]
struct Circles {
    /// By their questions, in order.
    known: FxHashMap<Rc<[Number]>, Circle>,
    /// The circles that each question is in.
    with: FxHashMap<Number, Vec<Circle>>,
}

impl Part {
    fn add_busy(&mut self, question: Number, circles: &Circles) {
        let times = self.busy.entry(question).or_default();
        *times += 1;
        if *times == 1 {
            for &circle in circles.with.get(&question).into_iter().flatten() {
                *self.blocked.entry(circle).or_default() += 1;
            }
        }
    }

    fn remove_busy(&mut self, question: Number, circles: &Circles) {
        let times = self.busy.get_mut(&question).expect("it was added");
        *times -= 1;
        if *times > 0 {
            return;
        }
        self.busy.remove(&question);
        for circle in circles.with.get(&question).into_iter().flatten() {
            let blocking = self.blocked.get_mut(circle).expect("it was added too");
            *blocking -= 1;
            if *blocking == 0 {
                self.blocked.remove(circle);
            }
        }
    }

    /// Whether an answer that needed these circles can be different now, because one of their
    /// questions is open, or has another answer in this part.
    fn is_any_blocked(&self, circles: &[Circle]) -> bool {
        !self.blocked.is_empty()
            && circles
                .iter()
                .any(|circle| self.blocked.contains_key(circle))
    }
}

struct Work {
    /// Counts what happens.
    now: u64,
    part: Part,
    /// The parts in which this one started, from the first to the last.
    outer: Vec<Part>,
    circles: Circles,
    /// How many questions have a number.
    numbers: Number,
}

impl Work {
    fn tick(&mut self) -> u64 {
        self.now += 1;
        self.now
    }

    fn is_going_on(&self, id: u64) -> bool {
        self.part.id == id || self.outer.iter().any(|part| part.id == id)
    }

    /// Adds circles to those of the last question.
    fn need(&mut self, circles: &[Circle]) {
        let Some(last) = self.part.open.last_mut() else {
            return;
        };
        for circle in circles {
            if let Err(place) = last.circles.binary_search(circle) {
                last.circles.insert(place, *circle);
            }
        }
    }

    fn start(&mut self, number: Option<Number>) {
        if let Some(number) = number {
            self.part.add_busy(number, &self.circles);
        }
        let id = self.tick();
        self.part.open.push(Open {
            id,
            leads_to: usize::MAX,
            is_for_part: false,
            number,
            in_circle: vec![],
            relies_on: vec![],
            circles: vec![],
            closed_before: self.part.closed.len(),
        });
    }

    fn circle_of(&mut self, mut questions: Vec<Number>) -> Circle {
        questions.sort_unstable();
        let Self {
            circles,
            part,
            outer,
            ..
        } = self;
        let questions: Rc<[Number]> = questions.into();
        if let Some(&known) = circles.known.get(&questions) {
            return known;
        }
        let circle = Circle::try_from(circles.known.len()).expect("there are not that many");
        for &question in &*questions {
            circles.with.entry(question).or_default().push(circle);
        }
        for part in outer.iter_mut().chain([part]) {
            let busy = questions
                .iter()
                .filter(|question| part.busy.contains_key(question))
                .count();
            if busy > 0 {
                part.blocked.insert(circle, busy);
            }
        }
        circles.known.insert(questions, circle);
        circle
    }

    /// Ends the last question.
    fn end(&mut self) -> Ended {
        let place = self.part.open.len() - 1;
        let mut ended = self.part.open.pop().expect("this one is open");
        let relies_on: Rc<[u64]> = ended.relies_on.as_slice().into();
        if ended.leads_to < place {
            self.need(&ended.circles);
            // It stays busy until the circle is left.
            self.part.closed.extend(ended.number);
            let first = self.part.open[ended.leads_to].id;
            self.part.led_to.insert(ended.id, first);
            self.part.lead_to(ended.leads_to);
            self.part.rely_on(&ended.relies_on);
            let outer = self.part.open.last_mut().expect("it is not the first");
            for each in ended.in_circle.iter().copied().chain(ended.number) {
                if outer.in_circle.len() <= MAX_SMALL && !outer.in_circle.contains(&each) {
                    outer.in_circle.push(each);
                }
            }
            outer.is_for_part |= ended.is_for_part;
            return Ended {
                kept: Some((relies_on, Until::Closed(first))),
                circles: ended.circles.into(),
            };
        }
        let is_entry = ended.leads_to == place;
        let is_large = is_entry && ended.in_circle.len() > MAX_SMALL;
        let closed = self.part.closed.split_off(ended.closed_before);
        if !is_large {
            for question in closed {
                self.part.remove_busy(question, &self.circles);
            }
        }
        if ended.is_for_part || is_large {
            // It stays busy, because it has an answer that is only for this part.
            self.need(&ended.circles);
            if is_large {
                self.part.large.insert(ended.id);
            }
            self.part.mark();
            self.part.rely_on(&ended.relies_on);
            return Ended {
                kept: Some((relies_on, Until::EndOfPart)),
                circles: ended.circles.into(),
            };
        }
        if let Some(number) = ended.number {
            self.part.remove_busy(number, &self.circles);
        }
        if is_entry {
            let questions = ended.in_circle.iter().copied().chain(ended.number);
            let circle = self.circle_of(questions.collect());
            if let Err(place) = ended.circles.binary_search(&circle) {
                ended.circles.insert(place, circle);
            }
        }
        self.need(&ended.circles);
        Ended {
            kept: None,
            circles: ended.circles.into(),
        }
    }
}

/// How long an answer counts that is not kept for good.
#[derive(Clone, Copy)]
enum Until {
    /// Until this question is answered, or to the end of the part if its circle is large.
    Closed(u64),
    EndOfPart,
}

type ForPart = (Rc<[u64]>, Until);

struct Ended {
    /// `None` if the answer is kept for good.
    kept: Option<ForPart>,
    circles: Rc<[Circle]>,
}

thread_local! {
    static WORK: RefCell<Work> = RefCell::new(Work {
        now: 0,
        part: Part::default(),
        outer: vec![],
        circles: Circles::default(),
        numbers: 0,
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

/// Whether some question is being answered in this part.
pub fn is_asking() -> bool {
    WORK.with_borrow(|work| !work.part.open.is_empty())
}

/// Tells that something was left out of the answers to all open questions, for a reason
/// that has nothing to do with the code, such as the time. So they are not kept for good.
pub fn leave_out() {
    WORK.with_borrow_mut(|work| work.part.mark());
}

/// Ends a question, also after a panic.
struct Asked {
    is_ended: bool,
}

impl Asked {
    fn new(number: Option<Number>) -> Self {
        WORK.with_borrow_mut(|work| work.start(number));
        Self { is_ended: false }
    }

    fn end(mut self) -> Ended {
        self.is_ended = true;
        WORK.with_borrow_mut(Work::end)
    }
}

impl Drop for Asked {
    fn drop(&mut self) {
        if !self.is_ended {
            WORK.with_borrow_mut(Work::end);
        }
    }
}

struct Passing<Answer> {
    answer: Answer,
    relies_on: Rc<[u64]>,
    until: Until,
    circles: Rc<[Circle]>,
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
    numbers: RefCell<FxHashMap<Key, Number>>,
    /// For the answers that are kept for good, the circles that were needed to find them. A
    /// question of those could lead to this one, and has to find that itself.
    circles: RefCell<FxHashMap<Key, Rc<[Circle]>>>,
}

impl<Key, Answer> Default for Memory<Key, Answer> {
    fn default() -> Self {
        Self {
            answers: RefCell::default(),
            in_parts: RefCell::default(),
            numbers: RefCell::default(),
            circles: RefCell::default(),
        }
    }
}

impl<Key: Eq + Hash, Answer: Clone> Memory<Key, Answer> {
    pub fn known(&self, key: &Key) -> Option<Answer> {
        check_depth();
        if let Some(answer) = self.answers.borrow().get(key) {
            let Some(circles) = self.circles_of(key) else {
                return Some(answer.clone());
            };
            let does_count = WORK.with_borrow_mut(|work| {
                let does_count = !work.part.is_any_blocked(&circles);
                if does_count {
                    work.need(&circles);
                }
                does_count
            });
            if does_count {
                return Some(answer.clone());
            }
        }
        let in_parts = self.in_parts.borrow();
        let in_part = in_parts.last()?;
        WORK.with_borrow_mut(|work| {
            let known = (in_part.part == work.part.id).then(|| in_part.answers.get(key))??;
            let does_count = work.part.uses(&known.relies_on, known.until);
            if does_count {
                work.need(&known.circles);
            }
            does_count.then(|| known.answer.clone())
        })
    }

    fn circles_of(&self, key: &Key) -> Option<Rc<[Circle]>> {
        let circles = self.circles.borrow();
        if circles.is_empty() {
            return None;
        }
        circles.get(key).cloned()
    }

    fn number_of(&self, key: &Key) -> Number
    where
        Key: Clone,
    {
        let mut numbers = self.numbers.borrow_mut();
        if let Some(&number) = numbers.get(key) {
            return number;
        }
        let number = WORK.with_borrow_mut(|work| {
            work.numbers += 1;
            work.numbers
        });
        numbers.insert(key.clone(), number);
        number
    }

    /// Whether an answer is known that is kept for good, and counts now.
    pub fn is_kept(&self, key: &Key) -> bool {
        let is_open =
            |circles: Rc<[Circle]>| WORK.with_borrow_mut(|work| work.part.is_any_blocked(&circles));
        self.answers.borrow().contains_key(key) && !self.circles_of(key).is_some_and(is_open)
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

    fn keep(&self, ended: &Ended, key: Key, answer: Answer)
    where
        Key: Clone,
    {
        let circles = ended.circles.clone();
        let Some((relies_on, until)) = ended.kept.clone() else {
            if !circles.is_empty() {
                self.circles.borrow_mut().insert(key.clone(), circles);
            }
            return self.know(key, answer);
        };
        let passing = Passing {
            answer,
            relies_on,
            until,
            circles,
        };
        self.with_part(|part| part.answers.insert(key, passing));
    }

    /// `ask` can ask other questions of the same kind, but not this one.
    pub fn get(&self, key: Key, ask: impl FnOnce() -> Answer) -> Answer
    where
        Key: Clone,
    {
        self.get_with_others(key, || (ask(), vec![]))
    }

    /// The same, where finding the answer also gives those to other questions.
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
        let asked = Asked::new(None);
        let (answer, others) = ask();
        let ended = asked.end();
        // In a circle, the others may not depend on the same questions as this one. If they
        // counted as if they do, what is in the circle would depend on what was known before.
        if ended.kept.is_none() {
            for (other, answer) in others {
                self.keep(&ended, other, answer);
            }
        }
        self.keep(&ended, key, answer.clone());
        answer
    }

    /// Whether the answer to a question is being looked for. What is found by that is not kept for good.
    pub fn is_asked(&self, key: &Key) -> bool {
        self.is_open(key, false)
    }

    /// Whether a question is open. What is found by that only counts until it is
    /// answered, and with `can_be_refuted` not even that long if the answer is not what
    /// was assumed.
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
            work.part.lead_to(place);
            if can_be_refuted {
                work.part.rely_on(&[work.part.open[place].id]);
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
        let asked = Asked::new(Some(self.number_of(&key)));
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
            if own.relies_on.last() == Some(&own.id) {
                own.relies_on.pop();
                if is_refuted(&answer) {
                    work.part.refuted.insert(own.id);
                } else if !own.relies_on.is_empty() {
                    let others = own.relies_on.as_slice().into();
                    work.part.confirmed.insert(own.id, others);
                }
            }
        });
        let ended = asked.end();
        self.keep(&ended, key, answer.clone());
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

#[cfg(test)]
mod tests {
    use super::{MAX_SMALL, Memory, apart};

    /// Questions that lead to each other.
    struct Graph {
        /// Whether a question that is bad anyway does not ask the others.
        stops_early: bool,
        next: Vec<Vec<usize>>,
        is_bad: Vec<bool>,
        /// Whether what leads back to a question adds nothing to its answer.
        is_best: Vec<bool>,
        answers: Memory<usize, bool>,
        /// For questions that are only remembered.
        plain: Memory<usize, Vec<bool>>,
    }

    impl Graph {
        /// The same questions, of which none was asked.
        fn again(&self) -> Self {
            Self {
                stops_early: self.stops_early,
                next: self.next.clone(),
                is_bad: self.is_bad.clone(),
                is_best: self.is_best.clone(),
                answers: Memory::default(),
                plain: Memory::default(),
            }
        }

        fn all_after(&self, question: usize) -> Vec<bool> {
            self.plain.get(question, || {
                let next = self.next[question].iter();
                next.map(|&next| self.is_bad(next)).collect()
            })
        }

        /// Whether a question is bad, or one that it leads to.
        fn is_bad(&self, question: usize) -> bool {
            let find = || {
                let mut next = self.next[question].iter();
                self.is_bad[question]
                    || if self.stops_early {
                        next.any(|&next| self.is_bad(next))
                    } else {
                        self.all_after(question).contains(&true)
                    }
            };
            if self.is_best[question] {
                self.answers.get_unless(question, || false, find)
            } else {
                self.answers.get_or(question, || true, find)
            }
        }

        fn ask(&self, questions: &[usize]) -> Vec<bool> {
            apart(|| questions.iter().map(|&each| self.is_bad(each)).collect())
        }
    }

    fn random_from(seed: u32) -> impl FnMut(usize) -> usize {
        let mut state = seed;
        move |below| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 16) as usize % below
        }
    }

    fn graph(random: &mut impl FnMut(usize) -> usize, is_best: impl Fn(usize) -> bool) -> Graph {
        let size = 1 + random(4 * MAX_SMALL);
        Graph {
            stops_early: random(2) == 0,
            next: (0..size)
                .map(|_| (0..random(4)).map(|_| random(size)).collect())
                .collect(),
            is_bad: (0..size).map(|_| random(12) == 0).collect(),
            is_best: (0..size).map(|_| is_best(random(2))).collect(),
            answers: Memory::default(),
            plain: Memory::default(),
        }
    }

    #[test]
    fn what_was_asked_before_does_not_matter() {
        let mut random = random_from(3);
        for _ in 0..3_000 {
            let graph = graph(&mut random, |half| half == 0);
            let size = graph.next.len();
            for _ in 0..5 {
                let questions: Vec<_> = (0..1 + random(size)).map(|_| random(size)).collect();
                assert_eq!(
                    graph.ask(&questions),
                    graph.again().ask(&questions),
                    "{questions:?} in {:?}",
                    graph.next
                );
            }
        }
    }

    #[test]
    fn what_leads_back_to_a_question_adds_nothing_to_the_best_answer() {
        let mut random = random_from(5);
        for _ in 0..3_000 {
            let graph = graph(&mut random, |_| true);
            for question in 0..graph.next.len() {
                let mut reached = vec![question];
                let mut index = 0;
                while let Some(&each) = reached.get(index) {
                    for &next in &graph.next[each] {
                        if !reached.contains(&next) {
                            reached.push(next);
                        }
                    }
                    index += 1;
                }
                let is_bad = reached.iter().any(|&each| graph.is_bad[each]);
                assert_eq!(graph.ask(&[question]), [is_bad], "{:?}", graph.next);
            }
        }
    }

    #[test]
    fn a_failed_question_is_no_longer_open() {
        let memory = Memory::<u32, bool>::default();
        let fail = || memory.get_or(1, || true, || panic!("no answer"));
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(fail)).is_err());
        assert!(!memory.get_or(1, || true, || false));
        assert!(memory.is_kept(&1));
    }
}
