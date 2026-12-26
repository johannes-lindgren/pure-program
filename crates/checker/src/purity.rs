//! What rules can ask about effects, in the words that they report.

use std::rc::Rc;

use indexmap::IndexSet;
use pure_analysis::{
    AcceptedImport, Analysis, EFFECTS, Explanation, Missing, NarrowedFile, PromiseFrom,
    RequiredTag, Requirement, Tagged, Widened, code_of, effect_name, is_action, is_allowed,
    mistake_in,
};
use pure_core::{Effect, Outside};
use pure_typescript::{File, Node, SyntaxKind as K};

/// Why something is not what it has to be.
#[derive(Clone, Debug)]
pub struct Doubt {
    /// To use after "it", such as "calls `total` → `Math.random` (src/pricing.ts:20)".
    pub reason: String,
    /// Otherwise, the checker could not tell.
    pub is_certain: bool,
    /// The library without effects that this is about, if there is one, and what to do about it.
    pub missing: Option<Missing>,
}

/// An effect of a function, and why it has it.
#[derive(Clone, Debug)]
pub struct Reason {
    pub effect: Effect,
    pub reason: String,
    pub missing: Option<Missing>,
}

pub struct Restricted<'a> {
    pub argument: Node<'a>,
    pub promise: Option<PromiseFrom>,
    pub allow: Vec<Effect>,
    /// The first of the effects that it has besides those.
    pub other: Option<Reason>,
}

const NOT_CHECKED: &str = "is not a function that can be checked";

/// Puts what says most about a function first.
fn in_order(effects: &[Effect]) -> Vec<&Effect> {
    let mut sorted: Vec<_> = effects.iter().collect();
    // The names that settings give come right after side effects.
    sorted.sort_by_key(|&effect| {
        EFFECTS
            .iter()
            .position(|known| known == effect)
            .map_or(1, |index| index * 2)
    });
    sorted
}

/// A place that can be a function by itself, or an expression that gives one.
fn is_function_place(node: Node) -> bool {
    node.kind().is_expression()
        || matches!(
            node.kind(),
            K::FunctionDeclaration
                | K::MethodDeclaration
                | K::GetAccessor
                | K::SetAccessor
                | K::Constructor
        )
}

pub struct Purity<'a> {
    analysis: Analysis<'a>,
    /// Reasons name files from there.
    folder: String,
    /// The names that the settings give to effects, such as `react:hook`.
    pub named_effects: IndexSet<String>,
    has_limit: bool,
    has_limit_inside: bool,
}

impl<'a> Purity<'a> {
    pub fn new(analysis: Analysis<'a>, folder: &str) -> Self {
        let settings = analysis.context.settings();
        Self {
            folder: folder.to_owned(),
            named_effects: settings.names(),
            has_limit: settings.has_limit(),
            has_limit_inside: settings.has_limit_inside(),
            analysis,
        }
    }

    fn doubt(&self, explanation: Explanation) -> Doubt {
        let reason = self.analysis.describe(&explanation, &self.folder);
        let is_certain = explanation.effect != Effect::Unknown;
        let missing = explanation.missing.clone().map(|missing| {
            // The message already says what the problem is.
            let short = Explanation {
                problem: Some(String::new()),
                ..explanation
            };
            let code = self.analysis.describe(&short, &self.folder);
            Missing {
                message: format!("{} The code here {code}.", missing.message),
                ..missing
            }
        });
        Doubt {
            reason,
            is_certain,
            missing,
        }
    }

    fn reason(&self, effect: &Effect, explanation: Option<Explanation>) -> Reason {
        let doubt = explanation.map(|explanation| self.doubt(explanation));
        let (reason, missing) = doubt.map_or((NOT_CHECKED.to_owned(), None), |doubt| {
            (doubt.reason, doubt.missing)
        });
        Reason {
            effect: effect.clone(),
            reason,
            missing,
        }
    }

    /// The effects of a function that are not among these.
    pub fn effects_besides(&self, node: Node<'a>, allowed: &[Effect]) -> Vec<Reason> {
        let is_place = is_function_place(node);
        let mut effects = if is_place {
            self.analysis.effects_of(node)
        } else {
            vec![Effect::Unknown]
        };
        effects.retain(|effect| !is_allowed(allowed, effect));
        in_order(&effects)
            .into_iter()
            .map(|effect| {
                let explanation = is_place
                    .then(|| self.analysis.explain(node, effect))
                    .flatten();
                self.reason(effect, explanation)
            })
            .collect()
    }

    /// Why importing a module has effects, for a statement at the top level of it.
    pub fn import_reason(&self, statement: Node<'a>) -> Option<Doubt> {
        let mut effects = self.analysis.effects_of_import(statement);
        effects.retain(is_action);
        let effect = *in_order(&effects).first()?;
        let explanation = self.analysis.explain_import(statement, effect)?;
        Some(self.doubt(explanation))
    }

    /// The same for the effects besides those that are accepted, with what those are. The
    /// ones for `imports` are only accepted from there.
    pub fn import_reason_besides(
        &self,
        statement: Node<'a>,
        accepted: &[Effect],
        imports: &Rc<[AcceptedImport]>,
    ) -> Option<(Doubt, Vec<Effect>)> {
        let found = self
            .analysis
            .import_effects_besides(statement, accepted, imports);
        let effects: Vec<_> = found.iter().map(|(effect, _)| effect.clone()).collect();
        let effects: Vec<_> = in_order(&effects).into_iter().cloned().collect();
        let first = effects.first()?;
        let (_, explanation) = found.into_iter().find(|(effect, _)| effect == first)?;
        Some((self.doubt(explanation?), effects))
    }

    /// What a call or JSX passes to where only some effects are allowed.
    pub fn restricted_in(&self, call: Node<'a>) -> Result<Vec<Restricted<'a>>, String> {
        if !self.has_limit {
            return Ok(vec![]);
        }
        let context = self.analysis.context;
        let is_function_or_class =
            |node: Node<'a>| context.is_callable(node) || context.is_class(node);
        let is_worth_it = if matches!(call.kind(), K::CallExpression | K::NewExpression) {
            self.has_limit_inside || call.arguments().iter().any(is_function_or_class)
        } else {
            context.settings().jsx.is_some()
        };
        if !is_worth_it {
            return Ok(vec![]);
        }
        let exceeded = self.analysis.restricted_in(call)?;
        let restricted = exceeded.into_iter().map(|exceeded| {
            let effects: Vec<_> = exceeded
                .found
                .iter()
                .map(|(effect, _)| effect.clone())
                .collect();
            let first = in_order(&effects).first().copied();
            let other = first.map(|effect| {
                let mut found = exceeded.found.iter();
                let explanation = found.find(|(other, _)| other == effect);
                self.reason(effect, explanation.and_then(|(_, found)| found.clone()))
            });
            Restricted {
                argument: exceeded.argument,
                promise: exceeded.promise,
                allow: exceeded.allow,
                other,
            }
        });
        Ok(restricted.collect())
    }

    /// Why a function is not what a tag such as `@noThrow` says.
    pub fn tag_problem(&self, node: Node<'a>, required: &Requirement) -> Option<Doubt> {
        let explanation = is_function_place(node)
            .then(|| self.analysis.explain_tag(node, required))
            .flatten()?;
        Some(self.doubt(explanation))
    }

    /// Why a promise can be rejected.
    pub fn promise_problem(&self, node: Node<'a>) -> Option<Doubt> {
        Some(self.doubt(self.analysis.explain_promise(node)?))
    }

    /// The tags in a file that are at a place where they mean something, and what is wrong with each.
    pub fn tags(&self, file: &'a File) -> Vec<(Tagged<'a>, Option<String>)> {
        let named: Vec<_> = self.named_effects.iter().cloned().collect();
        let tagged = self.analysis.context.tagged_in(file).into_iter();
        tagged
            .map(|tagged| {
                let list = tagged.requirement.list.as_ref();
                let mistake = list.and_then(|list| mistake_in(list, &named));
                (tagged, mistake)
            })
            .collect()
    }

    /// The arguments of a call that must be functions with a tag, or promises that are never rejected.
    pub fn tags_required_by(&self, call: Node<'a>) -> Vec<RequiredTag<'a>> {
        self.analysis.context.tags_required_by(call)
    }

    /// The tags on parameters of a function that its callers cannot see, because of the type that is expected here.
    pub fn tags_lost_at(&self, node: Node<'a>) -> Vec<Requirement> {
        self.analysis.context.tags_lost_at(node)
    }

    /// What goes wrong because of the wider types that a call, JSX or a variable gives to values.
    pub fn widened_in(&self, node: Node<'a>) -> Vec<Widened<'a>> {
        self.analysis.widened_in(node)
    }

    /// The uses of values that a call has changed since they were checked.
    pub fn narrowed_in(
        &self,
        file: &'a File,
        conditions: &[std::ops::Range<u32>],
    ) -> NarrowedFile<'a> {
        self.analysis.narrowed_in(file, conditions)
    }

    /// Some code and where it is, for a message about other code.
    pub fn code_at(&self, site: Node<'a>) -> String {
        let place = self.analysis.place_of(site, &self.folder);
        format!("`{}` ({place})", code_of(site))
    }

    /// The global variables that a node changes, or what is inside of them, with where it does that.
    pub fn global_changes_at(&self, node: Node<'a>) -> Vec<(Node<'a>, Outside)> {
        self.analysis.global_changes_at(node)
    }

    /// Whether a statement of a module runs when it is imported. Some code of a component runs later.
    pub fn runs_on_import(&self, statement: Node<'a>) -> bool {
        self.analysis.context.runs_on_import(statement)
    }
}

/// For a message, such as "`throws`, `react:hook`".
pub fn names_of<'e>(effects: impl IntoIterator<Item = &'e Effect>) -> String {
    let quoted = |effect| format!("`{}`", effect_name(effect));
    effects
        .into_iter()
        .map(quoted)
        .collect::<Vec<_>>()
        .join(", ")
}
