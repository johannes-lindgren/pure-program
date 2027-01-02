//! What rules can ask about effects, in the words that they report.

use std::rc::Rc;

use pure_analysis::{
    AcceptedImport, Analysis, EFFECTS, EffectNames, Explanation, LeftOut, Location, Missing,
    NarrowedFile, PromiseFrom, RequiredTag, Requirement, Tagged, Widened, code_of, effect_name,
    is_action, is_allowed, meaning_of, mistake_in,
};
use pure_core::{Effect, Outside};
use pure_typescript::{File, Node, SyntaxKind as K};

use crate::rule::Related;

/// An effect that something must not have, and why it has it.
#[derive(Clone, Debug)]
pub struct Doubt {
    /// If this is unknown, the checker could not tell.
    pub effect: Effect,
    /// To use after "it", such as "calls `total` → `Math.random` (src/pricing.ts:20)".
    pub reason: String,
    /// The same without the place.
    pub short_reason: String,
    pub location: Option<Location>,
    /// The import that has the effect by itself, if that is the place.
    pub import: Option<String>,
    /// The library without effects that this is about, if there is one, and what to do about it.
    pub missing: Option<Missing>,
}

/// Why importing a module has effects. The reason is a sentence without its period.
#[derive(Clone, Debug)]
pub struct ImportDoubt {
    pub doubt: Doubt,
    /// All effects that are not accepted.
    pub effects: Vec<Effect>,
    /// What can be done about it.
    pub help: String,
}

impl Doubt {
    pub fn is_certain(&self) -> bool {
        self.effect != Effect::Unknown
    }

    /// The place where it happens, if that is known.
    pub fn related(&self) -> Option<Related> {
        let message = match &self.effect {
            _ if let Some(import) = &self.import => format!("`{import}` is imported here."),
            Effect::SideEffect => "The side effect happens here.".to_owned(),
            Effect::Mutates(target) => code_for(target).map_or_else(
                || "The side effect happens here.".to_owned(),
                |code| format!("`{code}` is changed here."),
            ),
            Effect::Unknown => "This cannot be traced.".to_owned(),
            Effect::ReadsReactive => "The reactive value is read here.".to_owned(),
            Effect::ReadsMutable => "The value that can change is read here.".to_owned(),
            Effect::Throws => "The error comes from here.".to_owned(),
            Effect::Named(name) => match meaning_of(name) {
                Some(meaning) => format!("This {meaning}."),
                None => format!("The effect `{name}` happens here."),
            },
        };
        self.location
            .clone()
            .map(|place| Related { place, message })
    }
}

/// How something is written in code. `None` if only a part of its name is known.
pub fn code_for(target: &Outside) -> Option<String> {
    match target {
        Outside::Global { name } if name.contains('*') => None,
        Outside::Global { name } if !name.contains('.') => Some(format!("window.{name}")),
        Outside::Global { name } | Outside::Variable { name, .. } => Some(name.to_string()),
    }
}

pub struct Restricted<'a> {
    pub argument: Node<'a>,
    pub promise: Option<PromiseFrom>,
    pub allow: Vec<Effect>,
    /// The first of the effects that it has besides those.
    pub other: Option<Doubt>,
}

const NOT_CHECKED: &str = "is not a function that can be checked";

/// Puts what says most about a function first.
fn in_order(effects: &[Effect]) -> Vec<&Effect> {
    let mut sorted: Vec<_> = effects.iter().collect();
    // The names that settings give come right after side effects.
    sorted.sort_by_key(|&effect| {
        if matches!(effect, Effect::Mutates(_)) {
            return 0;
        }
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
    pub named_effects: EffectNames,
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

    fn with_place(&self, text: &str, explanation: &Explanation) -> String {
        match self.analysis.place_in(explanation, &self.folder) {
            Some(place) => format!("{text} ({place})"),
            None => text.to_owned(),
        }
    }

    fn doubt(&self, explanation: Explanation) -> Doubt {
        let reason = self.analysis.describe(&explanation);
        self.doubt_with(reason, explanation)
    }

    fn doubt_with(&self, short_reason: String, explanation: Explanation) -> Doubt {
        let reason = self.with_place(&short_reason, &explanation);
        let (effect, location) = (explanation.effect.clone(), explanation.location.clone());
        let import = explanation.imported_effect().map(str::to_owned);
        let missing = explanation.missing.clone().map(|missing| {
            // The message already says what the problem is.
            let short = Explanation {
                problem: Some(String::new()),
                ..explanation
            };
            let code = self.with_place(&self.analysis.describe(&short), &short);
            Missing {
                message: format!("{} The code here {code}.", missing.message),
                ..missing
            }
        });
        Doubt {
            effect,
            reason,
            short_reason,
            location,
            import,
            missing,
        }
    }

    fn reason(&self, effect: &Effect, explanation: Option<Explanation>) -> Doubt {
        let doubt = explanation.map(|explanation| self.doubt(explanation));
        let doubt = doubt.unwrap_or_else(|| Doubt {
            effect: effect.clone(),
            reason: NOT_CHECKED.to_owned(),
            short_reason: NOT_CHECKED.to_owned(),
            location: None,
            import: None,
            missing: None,
        });
        Doubt {
            effect: effect.clone(),
            ..doubt
        }
    }

    fn import_doubt(&self, explanation: Explanation, effects: Vec<Effect>) -> ImportDoubt {
        let help = help_for_import(&explanation, &effects);
        let sentence = self.analysis.describe_import(&explanation);
        ImportDoubt {
            doubt: self.doubt_with(sentence, explanation),
            effects,
            help,
        }
    }

    /// The effects of a function that are not among these.
    pub fn effects_besides(&self, node: Node<'a>, allowed: &[Effect]) -> Vec<Doubt> {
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
    pub fn import_reason(&self, statement: Node<'a>) -> Option<ImportDoubt> {
        let mut effects = self.analysis.effects_of_import(statement);
        effects.retain(is_action);
        let effects: Vec<_> = in_order(&effects).into_iter().cloned().collect();
        let explanation = self.analysis.explain_import(statement, effects.first()?)?;
        Some(self.import_doubt(explanation, effects))
    }

    /// The same for the effects besides those that are accepted. The ones for `imports` are
    /// only accepted from there.
    pub fn import_reason_besides(
        &self,
        statement: Node<'a>,
        accepted: &[Effect],
        imports: &Rc<[AcceptedImport]>,
    ) -> Option<ImportDoubt> {
        let found = self
            .analysis
            .import_effects_besides(statement, accepted, imports);
        let effects: Vec<_> = found.iter().map(|(effect, _)| effect.clone()).collect();
        let effects: Vec<_> = in_order(&effects).into_iter().cloned().collect();
        let first = effects.first()?;
        let (_, explanation) = found.into_iter().find(|(effect, _)| effect == first)?;
        Some(self.import_doubt(explanation?, effects))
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

    /// Why a function is not what a tag such as `@pure` says.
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
        let tagged = self.analysis.context.tagged_in(file).into_iter();
        tagged
            .map(|tagged| {
                let list = tagged.requirement.list.as_ref();
                let mistake =
                    list.and_then(|list| self.named_effects.check(|named| mistake_in(list, named)));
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

    /// Whether the effects of an import are those that its package names itself.
    pub fn uses_shipped(&self, specifier: Node<'a>) -> bool {
        self.analysis.context.uses_shipped(specifier)
    }

    /// The effects of an import that the file of its package leaves out.
    pub fn left_out_of_import(&self, specifier: Node<'a>) -> Vec<LeftOut> {
        self.analysis.context.left_out_of_import(specifier)
    }

    /// The same for a function of a package, with the import path and the name of the function.
    pub fn left_out_of(&self, expression: Node<'a>) -> Option<(String, String, Vec<LeftOut>)> {
        self.analysis.context.left_out_of(expression)
    }

    /// Whether a statement of a module runs when it is imported. Some code of a component runs later.
    pub fn runs_on_import(&self, statement: Node<'a>) -> bool {
        self.analysis.context.runs_on_import(statement)
    }
}

/// What to do about code that has effects on import.
fn help_for_import(explanation: &Explanation, effects: &[Effect]) -> String {
    if let Some(path) = explanation.imported_effect() {
        // Another file can also import others.
        let is_all = explanation.imports.len() + usize::from(explanation.cause.is_some()) == 1;
        let effects = if is_all {
            effects
        } else {
            std::slice::from_ref(&explanation.effect)
        };
        let names: Vec<_> = effects
            .iter()
            .map(|effect| match effect {
                Effect::Mutates(_) => effect_name(effect).into_owned(),
                _ => format!("\"{}\"", effect_name(effect)),
            })
            .collect();
        return format!(
            "Import it in the file that starts the program instead, or accept it in the config: add `{{ path: \"{path}\", effects: [{}] }}` to `allow` of `pure-modules`.",
            names.join(", ")
        );
    }
    let loads_module = explanation.effect == Effect::Unknown
        && explanation
            .cause
            .as_ref()
            .is_some_and(|cause| cause.code == "import");
    let example = if loads_module {
        ", such as `() => import(\"./module.js\")`"
    } else {
        ""
    };
    let code = if explanation.imports.is_empty() {
        "this"
    } else {
        "that code"
    };
    format!(
        "Importing a file should only define things. Move {code} into a function{example}, and call it where it is needed."
    )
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
