//! Answers what a function does, and why.

mod accepted;
mod changes;
mod reasons;
mod tags;
mod words;

use std::rc::Rc;

use pure_core::{Effect, FunctionId, Outside};
use pure_typescript::{Node, SyntaxKind as K, type_flags};
use serde::{Deserialize, Serialize};

use crate::callees::{FunctionTarget, Restricted, Target, Targets};
use crate::context::Context;
use crate::effect_files::{Missing, Problem};
use crate::effect_list::effects_allowed_by;
use crate::effects::{EFFECTS, Reason, effect_name, is_action, is_allowed, is_change};
use crate::errors::may_be_promise;
use crate::facts::{Analyzer, Circumstances, Functions, is_imported};
use crate::modules::{is_inert, top_level_statement};
use crate::react::name_node_of;
use crate::syntax::{arguments_of, assignment_targets, callee_of, is_call, unwrap};
use crate::trust::FunctionList;

pub use accepted::AcceptedImport;
pub use words::meaning_of;

#[derive(Clone, Debug, PartialEq)]
pub struct Explanation {
    pub effect: Effect,
    /// For code that runs on import, the imports that come before the calls.
    pub imports: Vec<String>,
    /// The calls that lead to the cause, as written in the code.
    pub calls: Vec<String>,
    /// Whether the first of those calls, or the cause without one, is in a function that is passed on, and can run later.
    pub is_in_callback: bool,
    /// What the last function does, if it is not the last call itself.
    pub cause: Option<Cause>,
    /// Why it is not known what a package does, as text to go after "which".
    pub problem: Option<String>,
    /// If that is because nothing is known about a library. There can be many functions with the same one, so an app can report it once.
    pub missing: Option<Missing>,
    /// Whether `problem` says where the effect of a library happens, so that the place of its import matters less.
    pub is_placed: bool,
    /// Where the last call or the cause is.
    pub location: Option<Location>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Cause {
    pub effect: Effect,
    pub code: String,
    pub is_import: bool,
    /// Whether a function changes the object, instead of the code itself.
    pub is_change: bool,
    /// Whether it was not analyzed because of the time limit.
    pub is_out_of_time: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Location {
    pub file_name: String,
    /// From 1, as all of these.
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

impl Location {
    pub fn of(node: Node) -> Self {
        let [(line, column), (end_line, end_column)] = node.file.written_lines_and_columns(node);
        Self {
            file_name: node.file.file_name.clone(),
            line,
            column,
            end_line,
            end_column,
        }
    }
}

impl Explanation {
    fn new(effect: Effect) -> Self {
        Self {
            effect,
            imports: vec![],
            calls: vec![],
            is_in_callback: false,
            cause: None,
            problem: None,
            missing: None,
            is_placed: false,
            location: None,
        }
    }

    /// The import that has the effect by itself, instead of the code of a file that is imported: a library, or styles.
    pub fn imported_effect(&self) -> Option<&str> {
        if !self.calls.is_empty() {
            return None;
        }
        match &self.cause {
            Some(cause) => cause.is_import.then_some(cause.code.as_str()),
            None => self.imports.last().map(String::as_str),
        }
    }

    fn about(site: Node, problem: String, effect: Effect) -> Self {
        Self {
            problem: Some(problem),
            location: Some(Location::of(site)),
            ..Self::new(effect)
        }
    }
}

/// What a call passes that may only have some effects, because the settings limit it, and what else it does.
#[derive(Clone, Debug)]
pub struct Exceeded<'a> {
    pub argument: Node<'a>,
    pub promise: Option<PromiseFrom>,
    pub allow: Vec<Effect>,
    pub found: Vec<(Effect, Option<Explanation>)>,
}

/// Where a promise that may not be rejected is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromiseFrom {
    Passed,
    Returned,
}

/// Whether changing what was passed to a function is fine, and changing `this`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MayChange {
    Nothing,
    Arguments,
    AlsoThis,
}

/// Whether this is about an error that is thrown right away, or about a promise that is rejected.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ErrorPart {
    Throws,
    Rejects,
}

/// The code of a node in one line, but not all of it if that is long.
pub fn code_of(node: Node) -> String {
    if is_imported(node) {
        return node.text().to_owned();
    }
    if node.kind().is_function_like() {
        return "callback".to_owned();
    }
    let words: Vec<_> = node.written_code().split_whitespace().collect();
    let code = words.join(" ");
    if code.encode_utf16().count() > 40 {
        let units: Vec<u16> = code.encode_utf16().take(39).collect();
        format!("{}…", String::from_utf16_lossy(&units))
    } else {
        code
    }
}

/// Whether this is an iterator that is used up here, as in `[...items]`.
fn is_used_up(node: Node) -> bool {
    let Some(parent) = node.parent() else {
        return false;
    };
    match parent.kind() {
        K::SpreadElement | K::ForOfStatement => parent.expression() == node,
        K::YieldExpression => crate::syntax::optional_expression(parent) == Some(node),
        K::NewExpression => crate::syntax::arguments_of(parent).contains(&node),
        K::VariableDeclaration => parent.initializer() == Some(node),
        K::BinaryExpression => parent.right() == node,
        _ => false,
    }
}

fn is_in_function(node: Node) -> bool {
    std::iter::successors(node.parent(), |outer| outer.parent())
        .any(|outer| outer.kind().is_function_like())
}

fn is_passed(node: Node) -> bool {
    node.parent().is_some_and(|parent| {
        parent.is(K::CallExpression)
            && !node.kind().is_function_like()
            && (parent.expression() == node || parent.arguments().iter().any(|each| each == node))
    })
}

/// What is called, for the callee of a call or one of its arguments.
fn called_at(node: Node) -> Option<Node> {
    let call = node.parent().filter(|parent| is_call(*parent))?;
    let is_part = callee_of(call) == node || arguments_of(call).contains(&node);
    is_part.then(|| callee_of(call))
}

fn is_definition(node: Node) -> bool {
    matches!(
        node.kind(),
        K::FunctionDeclaration
            | K::MethodDeclaration
            | K::GetAccessor
            | K::SetAccessor
            | K::Constructor
    )
}

/// The analysis of a program with some settings.
pub struct Analysis<'a> {
    pub context: Context<'a>,
    functions: Rc<Functions<'a>>,
    analyzer: Analyzer<'a>,
    all_clean: accepted::AllClean,
}

impl<'a> Analysis<'a> {
    pub fn new(context: Context<'a>) -> Self {
        Self::of(context, Rc::new(Functions::new(context)))
    }

    pub(crate) fn of(context: Context<'a>, functions: Rc<Functions<'a>>) -> Self {
        Self {
            context,
            analyzer: Analyzer::new(functions.clone()),
            functions,
            all_clean: accepted::AllClean::default(),
        }
    }

    /// Answers something about a node within the time limit of its file.
    pub(crate) fn limited<T>(&self, node: Node<'a>, answer: impl FnOnce() -> T) -> T {
        let limit = self.context.settings().time_limit;
        let time_limit = &self.context.shared.time_limit;
        time_limit.run(&node.file.file_name, limit, answer)
    }

    fn targets_of(&self, node: Node<'a>) -> Targets<'a> {
        if is_definition(node) {
            [Target::of(node)].into()
        } else {
            self.context.functions_of(node, None)
        }
    }

    fn id_of(&self, target: &FunctionTarget<'a>, given: Circumstances<'a>) -> FunctionId {
        let circumstances = Circumstances {
            is_created: target.is_created,
            env: target.env.clone(),
            ..given
        };
        self.functions.id_of(target.declaration, circumstances)
    }

    /// If arguments may be changed, only what else it does counts, which includes changing `this`, unless that is fine too.
    fn target_id(&self, target: &FunctionTarget<'a>, may_change: MayChange) -> FunctionId {
        if may_change == MayChange::Nothing {
            return self.id_of(target, Circumstances::default());
        }
        let may_change_this = may_change == MayChange::AlsoThis;
        let changes_this = || {
            self.context
                .builtin_of(target.declaration)
                .is_some_and(|builtin| builtin.mutates.contains(&crate::effects::Place::This))
        };
        let is_on_own_object =
            target.declaration.body().is_none() && (may_change_this || !changes_this());
        let circumstances = Circumstances {
            is_on_own_object,
            may_change: true,
            may_change_inside: true,
            may_change_this,
            ..Circumstances::default()
        };
        self.id_of(target, circumstances)
    }

    fn effects_of_target(&self, target: &Target<'a>, may_change: MayChange) -> Vec<Effect> {
        match target {
            Target::Function(target) => {
                self.analyzer.effects_of(self.target_id(target, may_change))
            }
            Target::Parameter(parameter) => {
                let allowed = (!parameter.is_inside)
                    .then(|| effects_allowed_by(&self.context.tags_of(parameter.declaration)))
                    .flatten();
                allowed.unwrap_or_else(|| vec![Effect::Unknown])
            }
            Target::Unresolved => vec![Effect::Unknown],
            Target::Pure | Target::Data => vec![],
        }
    }

    fn effects_of_all(&self, targets: &[Target<'a>], may_change: MayChange) -> Vec<Effect> {
        let mut found = vec![];
        for effect in targets
            .iter()
            .flat_map(|target| self.effects_of_target(target, may_change))
        {
            if !found.contains(&effect) {
                found.push(effect);
            }
        }
        found
    }

    pub(crate) fn effects_of_id(&self, id: FunctionId) -> Vec<Effect> {
        self.analyzer.effects_of(id)
    }

    fn problem_at(&self, site: Node<'a>) -> Option<Problem> {
        self.context.context_of(site.file).problem_of(site)
    }

    /// Why importing a library has an effect, if its effect file tells.
    fn reason_at(&self, specifier: Node<'a>, effect: &Effect) -> Option<Reason> {
        let context = self.context.context_of(specifier.file);
        context.find_import_reason(specifier, effect)
    }

    fn explain_id(&self, id: FunctionId, effect: &Effect) -> Option<Explanation> {
        let path = self.analyzer.explain(id, effect);
        let last = self.functions.facts_of(*path.last()?);
        let cause = last.effects.get(effect).copied().flatten();
        self.explain_path(&path, effect, cause)
    }

    /// The path is from a function to the one that has the effect by itself, because of `cause`.
    fn explain_path(
        &self,
        path: &[FunctionId],
        effect: &Effect,
        cause: Option<Node<'a>>,
    ) -> Option<Explanation> {
        let last = self.functions.facts_of(*path.last()?);
        // From a module to one of its statements is not a step in the code.
        let sites: Vec<Node<'a>> = path
            .windows(2)
            .map(|step| {
                let facts = self.functions.facts_of(step[0]);
                let site = facts.calls.get(&step[1]);
                *site.expect("the path only has steps that are in the facts")
            })
            .filter(|site| !site.kind().is_statement())
            .collect();
        let is_late = last.is_out_of_time;
        let site = cause.or(sites.last().copied());
        let is_promise = *effect == Effect::Throws
            && cause.is_some_and(|cause| self.functions.is_foreign_promise(cause));
        let is_imported_cause = cause.is_some_and(is_imported);
        let mut explanation = Explanation::new(effect.clone());
        if let Some(reason) = site.and_then(|site| self.reason_at(site, effect)) {
            let Reason {
                text, file, line, ..
            } = reason;
            explanation.problem = Some(format!("{text} ({file}:{line})"));
            explanation.is_placed = true;
        } else if let Some(cause) = cause.filter(|_| is_promise) {
            let code = code_of(cause);
            explanation.problem = Some(format!("uses `{code}`, a promise that can be rejected"));
        } else if (*effect == Effect::Unknown || is_imported_cause) && !is_late {
            let problem = site
                .filter(|site| site.kind().is_expression())
                .and_then(|site| self.problem_at(site));
            if let Some(Problem { text, missing }) = problem {
                explanation.problem = Some(text);
                explanation.missing = missing;
            }
        }
        let first = sites.first().copied().or(cause);
        explanation.is_in_callback = first.is_some_and(is_in_function);
        // `list.push` changes the list, but it is the call that a reader looks for.
        let called = cause.filter(|_| is_change(effect)).and_then(called_at);
        let cause = cause.filter(|_| called != cause);
        for site in sites.into_iter().chain(called) {
            let code = code_of(site);
            if is_imported(site) {
                explanation.imports.push(code);
            } else {
                explanation.calls.push(code);
            }
        }
        explanation.cause = cause.filter(|_| !is_promise).map(|cause| Cause {
            effect: effect.clone(),
            code: code_of(cause),
            is_import: is_imported_cause,
            is_change: is_passed(cause) || is_used_up(cause),
            is_out_of_time: is_late,
        });
        explanation.location = site.map(Location::of);
        Some(explanation)
    }

    /// Why an expression, or definition, that can be any of these functions has an effect.
    fn explain_targets(
        &self,
        node: Node<'a>,
        targets: &[Target<'a>],
        effect: &Effect,
        may_change: MayChange,
    ) -> Option<Explanation> {
        let index = targets
            .iter()
            .position(|target| self.effects_of_target(target, may_change).contains(effect))?;
        let target = &targets[index];
        if *effect == Effect::Unknown
            && !is_definition(node)
            && !target.has_body()
            && let Some(Problem { text, missing }) = self.context.problem_of(node)
        {
            return Some(Explanation {
                calls: vec![code_of(node)],
                missing,
                ..Explanation::about(node, text, effect.clone())
            });
        }
        // The code of a function that is passed is not known, so its tag tells.
        if let Target::Parameter(parameter) = target
            && *effect != Effect::Unknown
        {
            let (site, name) = (parameter.declaration, tags::name_of(parameter.declaration));
            let what = effect_name(effect);
            let problem = format!("may have the effect `{what}`, according to the tag of `{name}`");
            return Some(Explanation::about(site, problem, effect.clone()));
        }
        let Target::Function(target) = target else {
            return Some(Explanation {
                cause: Some(Cause {
                    effect: effect.clone(),
                    code: code_of(node),
                    is_import: false,
                    is_change: false,
                    is_out_of_time: self.context.is_out_of_time(),
                }),
                ..Explanation::new(effect.clone())
            });
        };
        let mut explanation = self.explain_id(self.target_id(target, may_change), effect)?;
        // For `arrayOf(isText)`, tell which of the two it is about.
        if !node.kind().is_function_like()
            && index > 0
            && let Some(name) = name_node_of(target.declaration)
        {
            explanation.calls.insert(0, name.code().to_owned());
        }
        Some(explanation)
    }

    /// Why a promise can be rejected. A value of another type cannot.
    fn find_reason_for_promise(&self, expression: Node<'a>) -> Option<Explanation> {
        let r#type = self.context.type_at(expression);
        let is_promise = may_be_promise(r#type);
        let is_unclear =
            r#type.has_flags(type_flags::ANY | type_flags::UNKNOWN | type_flags::INSTANTIABLE);
        if !is_promise && !is_unclear {
            return None;
        }
        let circumstances = Circumstances {
            is_throw_caught: true,
            ..Circumstances::default()
        };
        let id = self.functions.id_of(unwrap(expression), circumstances);
        self.explain_id(id, &Effect::Throws)
            .or_else(|| self.explain_id(id, &Effect::Unknown))
            .or_else(|| {
                let code = code_of(expression);
                let problem =
                    format!("is `{code}`, of which the type does not tell whether it is a promise");
                (!is_promise).then(|| Explanation::about(expression, problem, Effect::Unknown))
            })
    }

    /// Why functions throw right away, or why the promise that they return can be rejected. That is not told apart for each function without source.
    fn explain_part(
        &self,
        node: Node<'a>,
        targets: &[Target<'a>],
        part: ErrorPart,
    ) -> Option<Explanation> {
        let is_rejection = part == ErrorPart::Rejects;
        targets.iter().find_map(|target| {
            if let Some(function) = target.function() {
                if function.declaration.body().is_some() {
                    let circumstances = Circumstances {
                        is_promise_caught: !is_rejection,
                        is_throw_caught: is_rejection,
                        ..Circumstances::default()
                    };
                    let id = self.id_of(function, circumstances);
                    return self.explain_id(id, &Effect::Throws).or_else(|| {
                        is_rejection.then(|| self.explain_id(id, &Effect::Unknown))?
                    });
                }
                let errors = self
                    .context
                    .builtin_of(function.declaration)
                    .and_then(|builtin| builtin.errors);
                let can = errors.is_none_or(|errors| {
                    if is_rejection {
                        errors.rejects
                    } else {
                        errors.throws
                    }
                });
                if !can {
                    return None;
                }
            }
            let targets = std::slice::from_ref(target);
            let explain = |effect| self.explain_targets(node, targets, effect, MayChange::Nothing);
            explain(&Effect::Throws).or_else(|| is_rejection.then(|| explain(&Effect::Unknown))?)
        })
    }

    fn exceeded_by(&self, restricted: Restricted<'a>) -> Exceeded<'a> {
        let Restricted {
            argument,
            targets,
            created,
            promise,
            is_promise_apart,
            allow,
        } = restricted;
        if promise.is_some() {
            let explanation = if allow.contains(&Effect::Throws) {
                None
            } else if targets.is_empty() {
                self.find_reason_for_promise(argument)
            } else {
                self.explain_part(argument, &targets, ErrorPart::Rejects)
            };
            return Exceeded {
                argument,
                promise: Some(if targets.is_empty() {
                    PromiseFrom::Passed
                } else {
                    PromiseFrom::Returned
                }),
                allow,
                found: explanation
                    .into_iter()
                    .map(|explanation| (explanation.effect.clone(), Some(explanation)))
                    .collect(),
            };
        }
        let id = created.map(|created| {
            let circumstances = Circumstances {
                is_creation: true,
                ..Circumstances::default()
            };
            self.functions.id_of(created, circumstances)
        });
        let mut effects = match id {
            Some(id) => self.analyzer.effects_of(id),
            None => self.effects_of_all(&targets, MayChange::Nothing),
        };
        effects.retain(|effect| !is_allowed(&allow, effect));
        if is_promise_apart
            && effects.contains(&Effect::Throws)
            && self
                .explain_part(argument, &targets, ErrorPart::Throws)
                .is_none()
        {
            effects.retain(|effect| *effect != Effect::Throws);
        }
        let explain = |effect: Effect| {
            let explanation = match id {
                Some(id) => self.explain_id(id, &effect),
                None => self.explain_targets(argument, &targets, &effect, MayChange::Nothing),
            };
            (effect, explanation)
        };
        Exceeded {
            argument,
            promise: None,
            allow,
            found: effects.into_iter().map(explain).collect(),
        }
    }

    /// The function that stands for the statement at the top level around a node, if it does anything.
    fn import_id_of(&self, node: Node<'a>) -> Option<FunctionId> {
        let statement = top_level_statement(node).filter(|&statement| !is_inert(statement))?;
        Some(self.functions.id_of(statement, Circumstances::default()))
    }

    /// The global variables that a node changes, or what is inside of them, with where it does that.
    pub fn global_changes_at(&self, node: Node<'a>) -> Vec<(Node<'a>, Outside)> {
        // Most nodes are neither, and looking up the time limit takes longer than this.
        if !is_call(node) && assignment_targets(node).is_empty() {
            return vec![];
        }
        self.limited(node, || self.functions.global_changes_at(node))
    }

    /// Whether the expression is a function.
    pub fn is_function(&self, expression: Node<'a>) -> bool {
        self.context.is_callable(expression)
    }

    /// Whether the expression, or the name of its type, refers to one of these.
    pub fn refers_to(&self, expression: Node<'a>, functions: &FunctionList) -> bool {
        self.context.refers_to(expression, Some(functions))
            || self
                .context
                .type_at(expression)
                .alias_symbol()
                .is_some_and(|alias| self.context.is_listed(alias, functions))
    }

    /// Everything that a function, or an expression that gives one, does besides returning a value.
    pub fn effects_of(&self, node: Node<'a>) -> Vec<Effect> {
        self.limited(node, || {
            self.effects_of_all(&self.targets_of(node), MayChange::Nothing)
        })
    }

    /// Why that function has an effect, or `None` if it does not.
    pub fn explain(&self, node: Node<'a>, effect: &Effect) -> Option<Explanation> {
        self.limited(node, || {
            self.explain_targets(node, &self.targets_of(node), effect, MayChange::Nothing)
        })
    }

    /// Why this promise can be rejected, or `None` if it never is.
    pub fn explain_promise(&self, expression: Node<'a>) -> Option<Explanation> {
        self.limited(expression, || self.find_reason_for_promise(expression))
    }

    /// What a call, or JSX, passes that may only have some effects, because the settings limit it, and what else it does.
    pub fn restricted_in(&self, call: Node<'a>) -> Result<Vec<Exceeded<'a>>, String> {
        self.limited(call, || {
            let restricted = if crate::facts::is_jsx(call) {
                self.context.restricted_in_jsx(call, None)?
            } else {
                self.context.restricted_in(call, None)
            };
            Ok(restricted
                .into_iter()
                .map(|each| self.exceeded_by(each))
                .collect())
        })
    }

    /// Everything that the top-level statement around a node does, which runs when its file is imported.
    pub fn effects_of_import(&self, node: Node<'a>) -> Vec<Effect> {
        self.limited(node, || {
            self.import_id_of(node)
                .map(|id| self.analyzer.effects_of(id))
                .unwrap_or_default()
        })
    }

    /// Why that statement has an effect.
    pub fn explain_import(&self, node: Node<'a>, effect: &Effect) -> Option<Explanation> {
        self.limited(node, || self.explain_id(self.import_id_of(node)?, effect))
    }
}

/// Whether one of these is an action, see [`is_action`].
fn has_action(effects: &[Effect]) -> bool {
    effects.iter().any(is_action)
}
