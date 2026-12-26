//! Limits what certain functions may do, and what is passed to a function that the settings say needs a pure one.

use std::collections::HashSet;
use std::rc::Rc;

use indexmap::IndexSet;
use pure_analysis::{
    DeclaredEffect, EFFECTS, EffectList, Place, PromiseFrom, Requirement, Tag, effect_name,
    effect_named,
};
use pure_core::Effect;
use pure_typescript::{Node, SyntaxKind as K};
use regress::Regex;
use serde_json::Value;

use crate::names::{is_around, is_function_node, name_of};
use crate::purity::{Purity, names_of};
use crate::rule::{Checked, FileContext, Rule};

/// Which functions this is about, and the only effects that those may have.
struct Allowed {
    /// Functions with these names. Without it, all of them.
    functions: Option<Regex>,
    /// Functions that give the function that they get, or one like it. In
    /// `const Todo = memo(() => ...)`, the inner function has the name `Todo` if `memo` is listed.
    wrappers: Vec<String>,
    /// Effects, and places such as `{ mutates: 0 }` for an argument that may be changed or kept.
    allow: Vec<DeclaredEffect>,
    /// Why, for the error. Without this, it lists what is allowed.
    message: Option<String>,
}

#[derive(Default)]
pub struct AllowedEffects(Vec<Allowed>);

impl AllowedEffects {
    /// Reads the options. They come from a config, which can have anything.
    pub fn read(options: &Value, named_effects: &IndexSet<String>) -> Result<Self, String> {
        let list = options
            .as_array()
            .ok_or("it needs a list, such as [{ functions: /^use/, allow: [] }]")?;
        let entries = list.iter().map(|entry| read_entry(entry, named_effects));
        Ok(Self(entries.collect::<Result<_, _>>()?))
    }
}

fn read_entry(entry: &Value, named_effects: &IndexSet<String>) -> Result<Allowed, String> {
    let functions = entry.get("functions").map(read_expression).transpose()?;
    let is_text = |value: &Value| value.as_str().map(str::to_owned);
    let wrappers = entry.get("wrappers").map_or(Some(vec![]), |wrappers| {
        wrappers.as_array()?.iter().map(is_text).collect()
    });
    let allow = entry.get("allow").and_then(Value::as_array);
    let (wrappers, allow) = (
        wrappers.ok_or("`wrappers` must be a list of names")?,
        allow.ok_or("`allow` must be a list of effects")?,
    );
    let places = allow.iter().filter(|effect| !effect.is_string());
    for effect in places {
        if read_place(effect).is_none() {
            return Err(format!(
                "`allow` has {effect}, but it can only have names of effects, and places such as {{ mutates: 0 }} and {{ escapes: \"this\" }}"
            ));
        }
    }
    let known: Vec<_> = EFFECTS
        .iter()
        .map(effect_name)
        .chain(named_effects.iter().map(String::as_str))
        .collect();
    let mut names = allow.iter().filter_map(Value::as_str);
    if let Some(unknown) = names.find(|name| !known.contains(name)) {
        return Err(format!(
            "it allows the effect \"{unknown}\", but nothing in the settings has it. These exist: {}",
            known.join(", ")
        ));
    }
    let read_effect = |effect: &Value| match effect {
        Value::String(name) => Some(DeclaredEffect::Named(effect_named(name))),
        place => read_place(place),
    };
    Ok(Allowed {
        functions,
        wrappers,
        allow: allow.iter().filter_map(read_effect).collect(),
        message: entry.get("message").and_then(is_text),
    })
}

/// A regular expression comes as its two parts, because JSON has none.
fn read_expression(value: &Value) -> Result<Regex, String> {
    let part = |name: &str| value.get("regExp")?.get(name)?.as_str();
    let (Some(source), Some(flags)) = (part("source"), part("flags")) else {
        return Err("`functions` must be a regular expression, such as /^use/".to_owned());
    };
    Regex::with_flags(source, flags)
        .map_err(|error| format!("`functions` has an expression that cannot be used: {error}"))
}

fn read_place(value: &Value) -> Option<DeclaredEffect> {
    let mut entries = value.as_object()?.iter();
    let (Some((name, place)), None) = (entries.next(), entries.next()) else {
        return None;
    };
    let place = match place {
        Value::String(text) if text == "this" => Place::This,
        place => Place::At(usize::try_from(place.as_u64()?).ok()?),
    };
    match name.as_str() {
        "mutates" => Some(DeclaredEffect::Mutates { mutates: place }),
        "escapes" => Some(DeclaredEffect::Escapes { escapes: place }),
        _ => None,
    }
}

impl Rule for AllowedEffects {
    fn name(&self) -> &'static str {
        "allowed-effects"
    }

    fn check_node<'a>(&self, node: Node<'a>, context: &FileContext<'_, 'a>) -> Checked {
        if is_function_node(node) {
            self.check_function(node, context);
        }
        match node.kind() {
            K::CallExpression | K::NewExpression => self.check_passed(node, context),
            K::JsxOpeningElement | K::JsxSelfClosingElement => self.check_rendered(node, context),
            _ => Ok(()),
        }
    }
}

impl AllowedEffects {
    fn check_function<'a>(&self, node: Node<'a>, context: &FileContext<'_, 'a>) {
        // The first ones of an overload have no code.
        if self.0.is_empty() || node.body().is_none() {
            return;
        }
        // More than one entry can be about a function.
        let mut reported = HashSet::new();
        for entry in &self.0 {
            let functions = entry.functions.as_ref();
            if functions.is_some_and(|names| !is_named(node, names, &entry.wrappers)) {
                continue;
            }
            let name = name_of(node);
            for found in problems_of(context.purity, node, &entry.allow) {
                let effect = found.effect.as_ref();
                if !reported.insert(found.effect.clone()) {
                    continue;
                }
                let subject = name.map_or("This".to_owned(), |name| {
                    format!("`{}`", name.written_code())
                });
                let why = entry.message.clone();
                let why = why.unwrap_or_else(|| listed(effect, &entry.allow));
                context.report_unless_missing(
                    self,
                    name.unwrap_or(node),
                    format!("{subject} {}. {why}", found.reason),
                    found.missing.as_ref(),
                );
            }
        }
    }

    fn check_passed<'a>(&self, call: Node<'a>, context: &FileContext<'_, 'a>) -> Checked {
        for restricted in context.purity.restricted_in(call)? {
            let Some(first) = restricted.other else {
                continue;
            };
            let needed = match restricted.promise {
                Some(PromiseFrom::Returned) => {
                    "a function that returns a promise that is never rejected".to_owned()
                }
                Some(PromiseFrom::Passed) => "a promise that is never rejected".to_owned(),
                None => needed_for(&restricted.allow),
            };
            let doubt = if first.effect == Effect::Unknown {
                "that cannot be determined: "
            } else {
                ""
            };
            let callee = call.expression().code();
            context.report_unless_missing(
                self,
                restricted.argument,
                format!(
                    "`{callee}` needs {needed}, but {doubt}this {}.",
                    first.reason
                ),
                first.missing.as_ref(),
            );
        }
        Ok(())
    }

    /// JSX stands for a call.
    fn check_rendered<'a>(&self, element: Node<'a>, context: &FileContext<'_, 'a>) -> Checked {
        let mut seen = HashSet::new();
        for restricted in context.purity.restricted_in(element)? {
            // More than one function of a class can be to blame.
            let Some(first) = restricted
                .other
                .filter(|first| seen.insert(first.reason.clone()))
            else {
                continue;
            };
            let tag = element.tag_name();
            let message = format!(
                "`{}` is used in JSX here, which needs {}, but it {}.",
                tag.written_code(),
                needed_for(&restricted.allow),
                first.reason
            );
            context.report_unless_missing(self, tag, message, first.missing.as_ref());
        }
        Ok(())
    }
}

fn is_named(node: Node, names: &Regex, wrappers: &[String]) -> bool {
    let has = |name: Option<Node>| {
        name.is_some_and(|name| name.is(K::Identifier) && names.find(name.text()).is_some())
    };
    if is_function_node(node) && !node.is(K::ArrowFunction) && has(node.name()) {
        return true;
    }
    let Some(parent) = node.parent() else {
        return false;
    };
    if parent.is(K::VariableDeclaration) {
        return parent.initializer() == Some(node) && has(parent.name());
    }
    if is_around(parent) {
        return is_named(parent, names, wrappers);
    }
    if !parent.is(K::CallExpression) || parent.expression() == node {
        return false;
    }
    let callee = parent.expression();
    let callee = if callee.is(K::PropertyAccessExpression) {
        callee.name()
    } else {
        Some(callee)
    };
    let is_wrapper = |callee: Node| {
        callee.is(K::Identifier) && wrappers.iter().any(|wrapper| wrapper == callee.text())
    };
    callee.is_some_and(is_wrapper) && is_named(parent, names, wrappers)
}

fn needed_for(allow: &[Effect]) -> String {
    if allow.is_empty() {
        "a pure function".to_owned()
    } else {
        format!("a function with no other effects than {}", names_of(allow))
    }
}

struct Found {
    /// `None` if it is about an argument.
    effect: Option<Effect>,
    reason: String,
    missing: Option<pure_analysis::Missing>,
}

/// Without places, any change of an argument is a side effect. With them, each argument is looked at.
fn problems_of<'a>(purity: &Purity<'a>, node: Node<'a>, allow: &[DeclaredEffect]) -> Vec<Found> {
    let (mut names, mut mutates, mut escapes) = (vec![], vec![], vec![]);
    for effect in allow {
        match effect {
            DeclaredEffect::Named(effect) => names.push(effect.clone()),
            DeclaredEffect::Mutates { mutates: place } => mutates.push(*place),
            DeclaredEffect::Escapes { escapes: place } => escapes.push(*place),
        }
    }
    if names.len() == allow.len() {
        let others = purity.effects_besides(node, &names).into_iter();
        return others
            .map(|other| Found {
                effect: Some(other.effect),
                reason: other.reason,
                missing: other.missing,
            })
            .collect();
    }
    let list = EffectList {
        text: String::new(),
        names: names
            .iter()
            .map(|name| effect_name(name).to_owned())
            .collect(),
        mutates,
        escapes,
        count: 0,
        mistake: None,
    };
    let required = Requirement {
        tag: Tag::Effects,
        list: Some(Rc::new(list)),
    };
    let problem = purity.tag_problem(node, &required);
    let found = problem.map(|problem| Found {
        effect: None,
        reason: problem.reason,
        missing: problem.missing,
    });
    found.into_iter().collect()
}

fn text_of(effect: &DeclaredEffect) -> String {
    let place = |place: &Place| match place {
        Place::At(index) => index.to_string(),
        Place::This => "this".to_owned(),
        Place::Every => "*".to_owned(),
    };
    match effect {
        DeclaredEffect::Named(effect) => effect_name(effect).to_owned(),
        DeclaredEffect::Mutates { mutates } => format!("mutates({})", place(mutates)),
        DeclaredEffect::Escapes { escapes } => format!("escapes({})", place(escapes)),
    }
}

/// What is allowed, for an error about an effect or an argument.
fn listed(effect: Option<&Effect>, allow: &[DeclaredEffect]) -> String {
    let allowed: Vec<_> = allow
        .iter()
        .map(|effect| format!("`{}`", text_of(effect)))
        .collect();
    let allowed = allowed.join(", ");
    match effect {
        None => format!("Only {allowed} is allowed here."),
        Some(effect) => {
            let only = if allow.is_empty() {
                String::new()
            } else {
                format!(", only {allowed}")
            };
            format!(
                "The effect `{}` is not allowed here{only}.",
                effect_name(effect)
            )
        }
    }
}
