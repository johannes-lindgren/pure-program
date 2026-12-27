use std::{collections::VecDeque, iter};

use rustc_hash::{FxHashMap, FxHashSet};

use crate::{Effect, Effects, FunctionFacts, FunctionId, Host};

/// Finds the effects of functions, analyzing each function at most once.
pub struct Analyzer<H> {
    host: H,
    answers: FxHashMap<FunctionId, Answer>,
    /// Those that are not kept. See [`Host::is_kept`].
    others: Vec<FunctionId>,
}

struct Answer {
    effects: Effects,
    /// Effects without those of the functions it calls.
    own: Effects,
    callees: Vec<Callee>,
    /// See [`Host::is_kept`]. This is also about the functions that it calls.
    is_kept: bool,
}

#[derive(Clone, Copy)]
struct Callee {
    id: FunctionId,
    is_caught: bool,
}

impl Callee {
    /// Whether an effect of the callee gets to the caller.
    fn passes(self, effect: &Effect) -> bool {
        !(self.is_caught && *effect == Effect::Throws)
    }
}

impl<H: Host> Analyzer<H> {
    pub fn new(host: H) -> Self {
        Self {
            host,
            answers: FxHashMap::default(),
            others: Vec::new(),
        }
    }

    /// Returns the effects of `function`, first analyzing it and everything it
    /// calls if that has not been done yet.
    pub fn effects_of(&mut self, function: FunctionId) -> Result<&Effects, H::Error> {
        if self.answers.contains_key(&function) {
            return Ok(&self.answers[&function].effects);
        }
        let mut walk = Walk {
            host: &self.host,
            done: &mut self.answers,
            others: &mut self.others,
            depth: FxHashMap::default(),
            open: Vec::new(),
        };
        walk.visit(function)?;
        Ok(&self.answers[&function].effects)
    }

    /// Whether everything that the effects of a function depend on is kept.
    pub fn is_kept(&self, function: FunctionId) -> bool {
        let answer = self.answers.get(&function);
        answer.is_some_and(|answer| answer.is_kept)
    }

    /// Forgets the answers that depend on facts that are not kept.
    pub fn forget_others(&mut self) {
        for function in self.others.drain(..) {
            self.answers.remove(&function);
        }
    }

    /// Returns the shortest chain of calls that explains why `function` has an
    /// effect. It starts with `function` and ends with the function that has the
    /// effect by itself. It is empty if `function` does not have the effect.
    pub fn explain(
        &mut self,
        function: FunctionId,
        effect: &Effect,
    ) -> Result<Vec<FunctionId>, H::Error> {
        if !self.effects_of(function)?.contains(effect) {
            return Ok(Vec::new());
        }
        // From each function that was reached, back to the one that called it.
        let mut callers = FxHashMap::from_iter([(function, None)]);
        let mut queue = VecDeque::from([function]);
        while let Some(reached) = queue.pop_front() {
            let answer = &self.answers[&reached];
            if answer.own.contains(effect) {
                let mut path: Vec<_> =
                    iter::successors(Some(reached), |step| callers[step]).collect();
                path.reverse();
                return Ok(path);
            }
            for &callee in &answer.callees {
                let is_passed =
                    callee.passes(effect) && self.answers[&callee.id].effects.contains(effect);
                if is_passed && !callers.contains_key(&callee.id) {
                    callers.insert(callee.id, Some(reached));
                    queue.push_back(callee.id);
                }
            }
        }
        unreachable!("an effect comes from something the function can reach")
    }

    /// Number of functions analyzed so far.
    pub fn analyzed_count(&self) -> usize {
        self.answers.len()
    }
}

/// One depth-first walk over the call graph, using Tarjan's algorithm.
///
/// Functions that call each other in a circle have the same effects, because each
/// reaches all the others. Only errors can be caught on the way. None of them can be answered before all have been
/// seen, so they stay `open` until the walk is back at the first of them.
struct Walk<'a, H> {
    host: &'a H,
    done: &'a mut FxHashMap<FunctionId, Answer>,
    others: &'a mut Vec<FunctionId>,
    /// Position in `open` of each open function.
    depth: FxHashMap<FunctionId, usize>,
    /// Functions without a final answer yet, with their effects as far as known.
    open: Vec<(FunctionId, Answer)>,
}

/// A function that the walk is in the middle of.
struct Step {
    /// Position in `open` of the function.
    position: usize,
    /// How many of its callees have been handled.
    handled: usize,
    /// The lowest position in `open` that the function can reach.
    lowest: usize,
}

impl<H: Host> Walk<'_, H> {
    /// Finds the answers for `function` and everything it can reach.
    ///
    /// This does not call itself, because a long chain of calls would then use up
    /// the stack.
    fn visit(&mut self, function: FunctionId) -> Result<(), H::Error> {
        let mut steps = vec![self.enter(function)?];
        while let Some(step) = steps.last_mut() {
            let answer = &mut self.open[step.position].1;
            let Some(&callee) = answer.callees.get(step.handled) else {
                let Step {
                    position, lowest, ..
                } = *step;
                steps.pop();
                if lowest == position {
                    self.close(position);
                }
                // The caller looks at this callee once more, now that it is known.
                if let Some(caller) = steps.last_mut() {
                    caller.lowest = caller.lowest.min(lowest);
                }
                continue;
            };
            if let Some(known) = self.done.get(&callee.id) {
                answer.effects.add(&known.effects, callee.is_caught);
                answer.is_kept &= known.is_kept;
                step.handled += 1;
            } else if let Some(&open) = self.depth.get(&callee.id) {
                // It is in a circle with this function.
                step.lowest = step.lowest.min(open);
                step.handled += 1;
            } else {
                steps.push(self.enter(callee.id)?);
            }
        }
        Ok(())
    }

    fn enter(&mut self, function: FunctionId) -> Result<Step, H::Error> {
        let FunctionFacts {
            callees,
            caught,
            effects,
        } = self.host.facts(function)?;
        let with = |is_caught| move |id| Callee { id, is_caught };
        let callees = callees
            .into_iter()
            .map(with(false))
            .chain(caught.into_iter().map(with(true)))
            .collect();
        let own: Effects = effects.into_iter().collect();
        let position = self.open.len();
        self.depth.insert(function, position);
        let answer = Answer {
            effects: own.clone(),
            own,
            callees,
            is_kept: self.host.is_kept(function),
        };
        self.open.push((function, answer));
        Ok(Step {
            position,
            handled: 0,
            lowest: position,
        })
    }

    /// Gives the functions from `position` on, which form a circle, their answer.
    fn close(&mut self, position: usize) {
        let circle = self.open.split_off(position);
        let mut effects = Effects::NONE;
        for (_, answer) in &circle {
            effects.add(&answer.effects, false);
        }
        let throwing = throwing_in(&circle);
        let is_kept = circle.iter().all(|(_, answer)| answer.is_kept);
        for (member, answer) in circle {
            self.depth.remove(&member);
            let effects = match throwing.contains(&member) {
                true => effects.clone(),
                false => effects.clone().without(&Effect::Throws),
            };
            let answer = Answer {
                effects,
                is_kept,
                ..answer
            };
            if !is_kept {
                self.others.push(member);
            }
            self.done.insert(member, answer);
        }
    }
}

/// The functions of a circle that an error can leave.
fn throwing_in(circle: &[(FunctionId, Answer)]) -> FxHashSet<FunctionId> {
    let mut throwing: FxHashSet<_> = circle
        .iter()
        .filter(|(_, answer)| answer.effects.contains(&Effect::Throws))
        .map(|&(id, _)| id)
        .collect();
    if throwing.is_empty() {
        return throwing;
    }
    let mut callers: FxHashMap<FunctionId, Vec<FunctionId>> = FxHashMap::default();
    for (caller, answer) in circle {
        for callee in answer.callees.iter().filter(|callee| !callee.is_caught) {
            callers.entry(callee.id).or_default().push(*caller);
        }
    }
    let mut queue: Vec<_> = throwing.iter().copied().collect();
    while let Some(id) = queue.pop() {
        for &caller in callers.get(&id).into_iter().flatten() {
            if throwing.insert(caller) {
                queue.push(caller);
            }
        }
    }
    throwing
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Purity;
    use std::cell::RefCell;

    /// A call graph where the index is the function and the value its callees.
    /// Functions in `impure` have side effects of their own.
    struct FakeHost {
        calls: &'static [&'static [u32]],
        impure: &'static [u32],
        asked: RefCell<Vec<u32>>,
    }

    fn analyzer(calls: &'static [&'static [u32]], impure: &'static [u32]) -> Analyzer<FakeHost> {
        Analyzer::new(FakeHost {
            calls,
            impure,
            asked: RefCell::default(),
        })
    }

    impl Host for FakeHost {
        type Error = String;

        fn facts(&self, FunctionId(id): FunctionId) -> Result<FunctionFacts, String> {
            self.asked.borrow_mut().push(id);
            let callees = self
                .calls
                .get(id as usize)
                .ok_or_else(|| format!("no function {id}"))?;
            Ok(FunctionFacts {
                callees: callees.iter().copied().map(FunctionId).collect(),
                caught: vec![],
                effects: match self.impure.contains(&id) {
                    true => vec![Effect::SideEffect],
                    false => vec![],
                },
            })
        }
    }

    #[test]
    fn visits_only_what_is_reachable_and_only_once() {
        // 0 calls 1 and 2, which both call 3. Nothing calls 4.
        let mut analyzer = analyzer(&[&[1, 2], &[3], &[3], &[], &[]], &[]);

        assert_eq!(analyzer.analyzed_count(), 0);
        analyzer.effects_of(FunctionId(0)).unwrap();
        analyzer.effects_of(FunctionId(0)).unwrap();

        assert_eq!(*analyzer.host.asked.borrow(), [0, 1, 3, 2]);
        assert_eq!(analyzer.analyzed_count(), 4);
    }

    #[test]
    fn a_side_effect_reaches_every_caller_but_no_callee() {
        // 0 -> 1 -> 2 -> 3, and 2 has the side effect.
        let mut analyzer = analyzer(&[&[1], &[2], &[3], &[]], &[2]);

        let purity = [0, 1, 2, 3].map(|id| analyzer.effects_of(FunctionId(id)).unwrap().purity());

        use Purity::*;
        assert_eq!(purity, [Impure, Impure, Impure, Pure]);
    }

    #[test]
    fn recursion_alone_is_pure() {
        let mut analyzer = analyzer(&[&[0, 1], &[0]], &[]);
        assert_eq!(analyzer.effects_of(FunctionId(0)), Ok(&Effects::NONE));
    }

    #[test]
    fn a_side_effect_reaches_the_whole_circle() {
        // 0 -> 1 -> 2 -> 0. The walk leaves 2 before it sees the side effect,
        // which 0 only calls afterwards. 4 is called from the circle.
        let calls: &[&[u32]] = &[&[1, 3], &[2], &[0, 4], &[], &[]];
        for first in 0..3 {
            let mut analyzer = analyzer(calls, &[3]);
            analyzer.effects_of(FunctionId(first)).unwrap();
            for id in 0..3 {
                assert_eq!(
                    analyzer.effects_of(FunctionId(id)),
                    Ok(&Effect::SideEffect.into())
                );
            }
            assert_eq!(analyzer.effects_of(FunctionId(4)), Ok(&Effects::NONE));
        }
    }

    #[test]
    fn explains_with_the_shortest_path() {
        // 0 reaches the side effect in 3 through 1 and 2, or through 2 alone.
        let calls: &[&[u32]] = &[&[0, 4, 1, 2], &[2], &[3], &[], &[]];
        let mut analyzer = analyzer(calls, &[3]);

        let mut explain = |id| {
            let path = analyzer
                .explain(FunctionId(id), &Effect::SideEffect)
                .unwrap();
            path.iter().map(|id| id.0).collect::<Vec<_>>()
        };
        assert_eq!(explain(0), [0, 2, 3]);
        assert_eq!(explain(3), [3]);
        assert_eq!(explain(4), []);
    }

    #[test]
    fn does_not_remember_a_failed_analysis() {
        let mut analyzer = analyzer(&[&[9]], &[]);

        assert_eq!(
            analyzer.effects_of(FunctionId(0)),
            Err("no function 9".into())
        );
        assert_eq!(analyzer.analyzed_count(), 0);
    }

    /// A call graph that is made up by the test.
    struct Graph(Vec<Vec<u32>>, u32);

    impl Host for Graph {
        type Error = ();

        fn facts(&self, FunctionId(id): FunctionId) -> Result<FunctionFacts, ()> {
            Ok(FunctionFacts {
                callees: self.0[id as usize]
                    .iter()
                    .copied()
                    .map(FunctionId)
                    .collect(),
                caught: vec![],
                effects: if id == self.1 {
                    vec![Effect::SideEffect]
                } else {
                    vec![]
                },
            })
        }
    }

    /// For each function, its callees with whether it catches their errors. The
    /// last function throws.
    struct Catching(Vec<Vec<(u32, bool)>>);

    impl Host for Catching {
        type Error = ();

        fn facts(&self, FunctionId(id): FunctionId) -> Result<FunctionFacts, ()> {
            let calls = &self.0[id as usize];
            let callees = |is_caught| {
                let meant = calls.iter().filter(|call| call.1 == is_caught);
                meant.map(|call| FunctionId(call.0)).collect()
            };
            Ok(FunctionFacts {
                callees: callees(false),
                caught: callees(true),
                effects: match id as usize == self.0.len() - 1 {
                    true => vec![Effect::Throws, Effect::ReadsMutable],
                    false => vec![],
                },
            })
        }
    }

    #[test]
    fn errors_only_reach_callers_that_do_not_catch_them() {
        let mut state = 7_u32;
        let mut random = |below: u32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 16) % below
        };
        for _ in 0..3_000 {
            let size = 1 + random(8);
            let calls: Vec<Vec<(u32, bool)>> = (0..size)
                .map(|_| {
                    let mut calls: Vec<_> = (0..random(4))
                        .map(|_| (random(size), random(2) == 0))
                        .collect();
                    calls.sort_unstable();
                    calls.dedup_by_key(|call| call.0);
                    calls
                })
                .collect();
            let mut analyzer = Analyzer::new(Catching(calls.clone()));
            for start in 0..size {
                let reaches = |only_uncaught: bool| {
                    let mut reached = vec![start];
                    let mut next = 0;
                    while let Some(&function) = reached.get(next) {
                        for &(callee, is_caught) in &calls[function as usize] {
                            if !(only_uncaught && is_caught) && !reached.contains(&callee) {
                                reached.push(callee);
                            }
                        }
                        next += 1;
                    }
                    reached.contains(&(size - 1))
                };
                let effects = analyzer.effects_of(FunctionId(start)).unwrap();
                assert_eq!(
                    effects.contains(&Effect::Throws),
                    reaches(true),
                    "{calls:?} from {start}"
                );
                assert_eq!(effects.contains(&Effect::ReadsMutable), reaches(false));
                let path = analyzer
                    .explain(FunctionId(start), &Effect::Throws)
                    .unwrap();
                assert_eq!(!path.is_empty(), reaches(true));
            }
        }
    }

    #[test]
    fn follows_a_very_long_chain_of_calls() {
        let last = 200_000;
        let calls = (1..=last).map(|callee| vec![callee]).chain([vec![]]);
        let mut analyzer = Analyzer::new(Graph(calls.collect(), last));

        let path = analyzer
            .explain(FunctionId(0), &Effect::SideEffect)
            .unwrap();
        assert_eq!(path.len(), last as usize + 1);
    }

    #[test]
    fn agrees_with_a_simple_search_on_random_graphs() {
        let mut state = 1_u32;
        let mut random = |below: u32| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 16) % below
        };
        for _ in 0..2_000 {
            let size = 1 + random(9);
            let calls: Vec<Vec<u32>> = (0..size)
                .map(|_| (0..random(3)).map(|_| random(size)).collect())
                .collect();
            let impure = random(size);
            let mut analyzer = Analyzer::new(Graph(calls.clone(), impure));
            for start in 0..size {
                let mut reached = vec![start];
                let mut next = 0;
                while let Some(&function) = reached.get(next) {
                    for &callee in &calls[function as usize] {
                        if !reached.contains(&callee) {
                            reached.push(callee);
                        }
                    }
                    next += 1;
                }
                let effects = analyzer.effects_of(FunctionId(start)).unwrap();
                assert_eq!(
                    effects.contains(&Effect::SideEffect),
                    reached.contains(&impure),
                    "{calls:?} from {start} to {impure}"
                );
            }
        }
    }
}
