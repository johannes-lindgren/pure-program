//! What the functions of a library do, as `.d.ts` files say what their types are.
//! `effects` in the config has this for each library, and `pure-program generate`
//! writes it. The types in `packages/analysis/src/effects.ts` explain every field.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::sync::Arc;

use indexmap::IndexMap;
use pure_core::{Effect, Outside};
use rustc_hash::FxHashMap;
use serde::de::value::MapDeserializer;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::digest::digest_of_all;
use crate::platform::Platforms;

/// An argument of a function, by its position.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Place {
    At(usize),
    This,
    /// `"*"`, which stands for all of them.
    Every,
}

impl<'de> Deserialize<'de> for Place {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            At(usize),
            Name(String),
        }
        match Written::deserialize(deserializer)? {
            Written::At(position) => Ok(Self::At(position)),
            Written::Name(name) if name == "this" => Ok(Self::This),
            Written::Name(name) if name == "*" => Ok(Self::Every),
            Written::Name(name) => Err(serde::de::Error::custom(format!("{name} is no place"))),
        }
    }
}

/// Something that a function does. Most effects are only a name, and two are about an argument.
/// A change of something that is not an argument is one of the others.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum DeclaredEffect {
    Mutates(Place),
    Escapes(Place),
    Named(Effect),
}

/// How [`DeclaredEffect::Mutates`] and [`DeclaredEffect::Escapes`] are written:
/// `{ "kind": "mutates", "target": { "kind": "param", "index": 0 } }`.
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "target",
    rename_all = "camelCase",
    deny_unknown_fields
)]
enum AboutArgument {
    Mutates(Argument),
    Escapes(Argument),
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Argument {
    Param { index: usize },
    This {},
}

impl From<Argument> for Place {
    fn from(argument: Argument) -> Self {
        match argument {
            Argument::Param { index } => Self::At(index),
            Argument::This {} => Self::This,
        }
    }
}

impl<'de> Deserialize<'de> for DeclaredEffect {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Written {
            AboutArgument(AboutArgument),
            Other(Effect),
        }
        Ok(match Written::deserialize(deserializer)? {
            Written::AboutArgument(AboutArgument::Mutates(target)) => Self::Mutates(target.into()),
            Written::AboutArgument(AboutArgument::Escapes(target)) => Self::Escapes(target.into()),
            Written::Other(effect) => Self::Named(effect),
        })
    }
}

impl Serialize for DeclaredEffect {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let argument = |place: &Place| match place {
            Place::At(index) => Ok(Argument::Param { index: *index }),
            Place::This => Ok(Argument::This {}),
            Place::Every => Err(serde::ser::Error::custom("an effect is about one argument")),
        };
        match self {
            Self::Mutates(place) => AboutArgument::Mutates(argument(place)?).serialize(serializer),
            Self::Escapes(place) => AboutArgument::Escapes(argument(place)?).serialize(serializer),
            Self::Named(effect) => effect.serialize(serializer),
        }
    }
}

/// When a function that is passed runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Moment {
    Now,
    Later,
}

/// What a promise does to who waits for it. That can only be that it is rejected.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PromiseEffects {
    pub effects: Vec<Effect>,
}

impl PromiseEffects {
    pub fn can_reject(&self) -> bool {
        self.effects.contains(&Effect::Throws)
    }
}

/// Things by position, and under `"*"`, all others.
#[derive(Clone, Debug, PartialEq)]
pub struct Positions<Item>(pub BTreeMap<Place, Item>);

impl<Item> Default for Positions<Item> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<'de, Item: Deserialize<'de>> Deserialize<'de> for Positions<Item> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let all = BTreeMap::<String, Item>::deserialize(deserializer)?;
        let positions = all.into_iter().map(|(key, item)| {
            let place = if key == "*" {
                Place::Every
            } else {
                Place::At(key.parse().map_err(serde::de::Error::custom)?)
            };
            Ok((place, item))
        });
        positions.collect::<Result<_, _>>().map(Self)
    }
}

impl<Item> Positions<Item> {
    /// What is said about a position. `rest` is that of the parameter that takes all further arguments.
    fn at(&self, index: usize, rest: Option<usize>) -> Option<&Item> {
        let of_rest = rest.filter(|&rest| index > rest).map(Place::At);
        self.0
            .get(&Place::At(index))
            .or_else(|| self.0.get(&of_rest?))
            .or_else(|| self.0.get(&Place::Every))
    }
}

pub type Inside<Item> = IndexMap<String, Item>;

/// What a function does with an argument from its caller.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ParameterEffects {
    pub runs: Option<Moment>,
    /// The only effects that it may have.
    pub effects: Option<Vec<Effect>>,
    pub promise: Option<PromiseEffects>,
    pub params: Option<Positions<ValueEffects>>,
    pub returns: Option<Rc<ParameterEffects>>,
    pub inside: Option<Inside<Rc<ParameterEffects>>>,
    /// Whether nothing at all is said about it. See [`undescribed`].
    #[serde(skip)]
    pub is_undescribed: bool,
}

/// A value that a library gives.
#[derive(Clone, Debug, PartialEq)]
pub enum ValueEffects {
    /// It was created in the call.
    New,
    /// It is a text, a number or the like.
    Primitive,
    /// With `effects`, it is a function.
    Object(Rc<FunctionEffects>),
}

impl<'de> Deserialize<'de> for ValueEffects {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        match value.as_str() {
            Some("new") => Ok(Self::New),
            Some("primitive") => Ok(Self::Primitive),
            _ => FunctionEffects::deserialize(value)
                .map(|object| Self::Object(Rc::new(object)))
                .map_err(serde::de::Error::custom),
        }
    }
}

impl ValueEffects {
    pub fn object(&self) -> Option<&Rc<FunctionEffects>> {
        match self {
            Self::Object(object) => Some(object),
            _ => None,
        }
    }

    /// What is known about calling it.
    pub fn function(&self) -> Option<&Rc<FunctionEffects>> {
        self.object().filter(|object| object.effects.is_some())
    }
}

/// What a function or another value does. An entry that a person wrote can leave things out.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FunctionEffects {
    /// Everything that it does besides returning a value. Without this, that is not known: see [`FunctionEffects::effects`].
    pub effects: Option<Vec<DeclaredEffect>>,
    pub params: Option<Positions<Rc<ParameterEffects>>>,
    /// The arguments that it passes on to a function that is passed to it.
    pub passes_on: Option<Vec<Place>>,
    pub passes_on_inside: Option<Vec<Place>>,
    /// The position of the parameter that takes all further arguments.
    pub rest: Option<usize>,
    pub returns: Option<ValueEffects>,
    pub reviewed: Option<Reviewed>,
    pub optional: Option<bool>,
    /// What `pure-program generate` found for the same function.
    pub generated: Option<Rc<FunctionEffects>>,

    /// For a value: it is the argument at this position, or if there are `effects`, a part of it.
    pub param: Option<Place>,
    pub new: Option<bool>,
    pub promise: Option<PromiseEffects>,
    pub inside: Option<Inside<ValueEffects>>,
    /// For a function: the arguments of the function that gave it which it can call.
    pub keeps: Option<Vec<Place>>,
    pub keeps_inside: Option<Vec<Place>>,
}

const UNKNOWN: &[DeclaredEffect] = &[DeclaredEffect::Named(Effect::Unknown)];

impl FunctionEffects {
    /// One that only has these effects.
    pub fn of(effects: Vec<DeclaredEffect>) -> Self {
        Self {
            effects: Some(effects),
            ..Self::default()
        }
    }

    pub fn unknown() -> Self {
        Self::of(UNKNOWN.to_vec())
    }

    /// Everything that it does. If nothing says that, it is unknown.
    pub fn effects(&self) -> &[DeclaredEffect] {
        self.effects.as_deref().unwrap_or(UNKNOWN)
    }

    pub fn has(&self, effect: &Effect) -> bool {
        has_effect(self.effects(), effect)
    }

    /// The arguments that it changes.
    pub fn mutated(&self) -> Vec<Place> {
        mutated_by(self.effects())
    }

    /// The arguments that something keeps after the call.
    pub fn escaping(&self) -> Vec<Place> {
        escaping_in(self.effects())
    }

    /// What is said about the promise that it returns.
    pub fn promise_returned(&self) -> Option<&PromiseEffects> {
        self.returns.as_ref()?.object()?.promise.as_ref()
    }

    /// What is said about the value that it returns, besides that it is a promise.
    pub fn result(&self) -> Option<&ValueEffects> {
        self.returns.as_ref().filter(|returns| {
            returns.object().is_none_or(|object| {
                let others = Self {
                    promise: None,
                    ..(**object).clone()
                };
                others != Self::default()
            })
        })
    }

    /// The effects that are only a name. If it does not say where an argument is kept, that is a side effect.
    pub fn names(&self) -> Vec<Effect> {
        let mut names = names_among(self.effects());
        // For the function as a whole, an error is an error, also if it comes later.
        if self
            .promise_returned()
            .is_some_and(PromiseEffects::can_reject)
            && !names.contains(&Effect::Throws)
        {
            names.push(Effect::Throws);
        }
        add_escaping(names, self.effects())
    }

    /// What it says about the argument at this position.
    pub fn parameter_at(&self, index: usize) -> Option<&Rc<ParameterEffects>> {
        self.params.as_ref()?.at(index, self.rest)
    }

    /// Whether something is said about it that only a function has.
    fn says_of_calling(&self) -> bool {
        let others = Self {
            param: None,
            new: None,
            inside: None,
            optional: None,
            promise: None,
            ..self.clone()
        };
        others != Self::default()
    }

    fn is_run(
        &self,
        index: Option<usize>,
        moment_of: impl Fn(&ParameterEffects) -> IsRun,
    ) -> IsRun {
        if let Some(index) = index {
            return self
                .parameter_at(index)
                .map_or(IsRun::Maybe, |parameter| moment_of(parameter));
        }
        let Some(Positions(params)) = &self.params else {
            return IsRun::Maybe;
        };
        any_of(
            params.values().map(|parameter| moment_of(parameter)),
            params.contains_key(&Place::Every),
        )
    }

    /// Whether it calls the argument at this position, or if that is not known, any argument.
    pub fn is_run_at(&self, index: Option<usize>) -> IsRun {
        self.is_run(index, |parameter| {
            IsRun::from(parameter.runs == Some(Moment::Now))
        })
    }

    /// The same for functions inside of the argument.
    pub fn is_inside_run_at(&self, index: Option<usize>) -> IsRun {
        self.is_run(index, ParameterEffects::is_inside_run)
    }
}

/// Whether something is said about a parameter, or it only runs now because nothing is. Then, maybe it is no function at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IsRun {
    No,
    Maybe,
    Yes,
}

impl From<bool> for IsRun {
    fn from(is_run: bool) -> Self {
        if is_run { Self::Yes } else { Self::No }
    }
}

/// What is not described can run.
fn any_of(all: impl Iterator<Item = IsRun>, is_complete: bool) -> IsRun {
    let all: Vec<_> = all.collect();
    if all.contains(&IsRun::Yes) {
        IsRun::Yes
    } else if all.contains(&IsRun::Maybe) || !is_complete {
        IsRun::Maybe
    } else {
        IsRun::No
    }
}

/// For a function about which nothing is said. It runs, and so does a function that it returns.
///
/// It is the same object each time, by which answers are remembered.
pub fn undescribed() -> Rc<ParameterEffects> {
    thread_local! {
        static UNDESCRIBED: Rc<ParameterEffects> = Rc::new(ParameterEffects {
            runs: Some(Moment::Now),
            is_undescribed: true,
            ..ParameterEffects::default()
        });
    }
    UNDESCRIBED.with(Rc::clone)
}

impl ParameterEffects {
    /// What happens to a function that a callback returns.
    pub fn returned(self: &Rc<Self>) -> Option<Rc<ParameterEffects>> {
        if self.is_undescribed {
            Some(self.clone())
        } else {
            self.returns.clone()
        }
    }

    /// What a function that is passed gets at this position.
    pub fn given_at(&self, index: usize) -> Option<&ValueEffects> {
        self.params.as_ref()?.at(index, None)
    }

    /// What happens to something inside of an argument. `None` if nothing does.
    pub fn part(&self, name: Option<&str>) -> Option<Rc<ParameterEffects>> {
        let Some(inside) = &self.inside else {
            return (self.runs == Some(Moment::Now)).then(undescribed);
        };
        // Without a name, it can be any of them.
        if name.is_none() && inside.keys().any(|key| key != "*") {
            return Some(undescribed());
        }
        Some(
            inside_at(Some(inside), name)
                .cloned()
                .unwrap_or_else(undescribed),
        )
    }

    /// Whether something inside of an argument runs.
    pub fn is_inside_run(&self) -> IsRun {
        let Some(inside) = &self.inside else {
            return if self.runs == Some(Moment::Now) {
                IsRun::Maybe
            } else {
                IsRun::No
            };
        };
        let moments = inside.values().map(|item| {
            if item.runs == Some(Moment::Now) {
                IsRun::Yes
            } else {
                item.is_inside_run()
            }
        });
        any_of(moments, inside.contains_key("*"))
    }

    /// Whether some function in it may only have some effects.
    pub fn has_limit(&self) -> bool {
        self.effects.is_some()
            || self.promise.is_some()
            || self
                .returns
                .as_ref()
                .is_some_and(|returns| returns.has_limit())
            || self
                .inside
                .iter()
                .flat_map(|inside| inside.values())
                .any(|item| item.has_limit())
    }
}

/// What is said about something inside, by its name.
pub fn inside_at<'e, Item>(
    inside: Option<&'e Inside<Item>>,
    name: Option<&str>,
) -> Option<&'e Item> {
    let inside = inside?;
    name.and_then(|name| inside.get(name))
        .or_else(|| inside.get("*"))
}

pub fn has_effect(effects: &[DeclaredEffect], effect: &Effect) -> bool {
    effects
        .iter()
        .any(|each| matches!(each, DeclaredEffect::Named(name) if name == effect))
}

pub fn mutated_by(effects: &[DeclaredEffect]) -> Vec<Place> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            DeclaredEffect::Mutates(place) => Some(*place),
            _ => None,
        })
        .collect()
}

pub fn escaping_in(effects: &[DeclaredEffect]) -> Vec<Place> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            DeclaredEffect::Escapes(place) => Some(*place),
            _ => None,
        })
        .collect()
}

fn names_among(effects: &[DeclaredEffect]) -> Vec<Effect> {
    effects
        .iter()
        .filter_map(|effect| match effect {
            DeclaredEffect::Named(name) => Some(name.clone()),
            _ => None,
        })
        .collect()
}

/// Whether an effect says that something outside changes, so that an argument can be kept there.
fn is_outside(effect: &Effect) -> bool {
    !matches!(
        effect,
        Effect::Throws | Effect::ReadsMutable | Effect::ReadsReactive
    )
}

/// Whether an argument that escapes can end up somewhere else than in the arguments that the function changes.
pub fn keeps_outside(effects: &[DeclaredEffect]) -> bool {
    mutated_by(effects).is_empty() || names_among(effects).iter().any(is_outside)
}

fn add_escaping(mut names: Vec<Effect>, effects: &[DeclaredEffect]) -> Vec<Effect> {
    if !escaping_in(effects).is_empty() && keeps_outside(effects) && !names.iter().any(is_outside) {
        names.push(Effect::SideEffect);
    }
    names
}

/// The effects of a list that are only a name. See [`FunctionEffects::names`].
pub fn names_of(effects: &[DeclaredEffect]) -> Vec<Effect> {
    add_escaping(names_among(effects), effects)
}

/// Those that have a meaning for the checker.
pub const EFFECTS: [Effect; 5] = [
    Effect::SideEffect,
    Effect::Throws,
    Effect::ReadsMutable,
    Effect::ReadsReactive,
    Effect::Unknown,
];

/// How it is written, for a message. For a change, that is how a config can write it.
pub fn effect_name(effect: &Effect) -> Cow<'_, str> {
    Cow::Borrowed(match effect {
        Effect::SideEffect => "sideEffect",
        Effect::Throws => "throws",
        Effect::ReadsMutable => "readsMutable",
        Effect::ReadsReactive => "readsReactive",
        Effect::Unknown => "unknown",
        Effect::Mutates(Outside::Global { name }) => {
            return format!("mutates(global(\"{name}\"))").into();
        }
        Effect::Mutates(Outside::Variable { name, file }) => {
            return format!("mutates(variable(\"{name}\", \"{file}\"))").into();
        }
        Effect::Named(name) => name,
    })
}

/// The same for all effects.
pub fn declared_name(effect: &DeclaredEffect) -> Cow<'_, str> {
    let target = |place: &Place| match place {
        Place::At(index) => format!("param({index})"),
        Place::This => "thisObject".to_owned(),
        Place::Every => "*".to_owned(),
    };
    match effect {
        DeclaredEffect::Named(effect) => effect_name(effect),
        DeclaredEffect::Mutates(place) => format!("mutates({})", target(place)).into(),
        DeclaredEffect::Escapes(place) => format!("escapes({})", target(place)).into(),
    }
}

/// Whether it changes something outside, with or without a name for what that is.
pub fn is_change(effect: &Effect) -> bool {
    matches!(effect, Effect::SideEffect | Effect::Mutates(_))
}

/// Whether a list allows an effect. `sideEffect` stands for every change of something outside.
pub fn is_allowed(allowed: &[Effect], effect: &Effect) -> bool {
    allowed.iter().any(|allowed| match (allowed, effect) {
        (Effect::SideEffect, effect) => is_change(effect),
        (Effect::Mutates(pattern), Effect::Mutates(target)) => pattern.covers(target, false),
        _ => allowed == effect,
    })
}

/// With more changes than these, naming each says little, and makes effect files large.
const MOST_VARIABLES: usize = 8;
const MOST_GLOBALS: usize = 16;

/// Shortens a list for an effect file: many variables are only a side effect, and many
/// globals are `**`.
pub fn summarized(mut effects: Vec<Effect>) -> Vec<Effect> {
    let is_global = |effect: &Effect| matches!(effect, Effect::Mutates(Outside::Global { .. }));
    let is_variable = |effect: &Effect| matches!(effect, Effect::Mutates(Outside::Variable { .. }));
    let count =
        |is_one: &dyn Fn(&Effect) -> bool| effects.iter().filter(|each| is_one(each)).count();
    let (globals, variables) = (count(&is_global), count(&is_variable));
    if variables > MOST_VARIABLES {
        effects.retain(|effect| !is_variable(effect));
        if !effects.contains(&Effect::SideEffect) {
            effects.push(Effect::SideEffect);
        }
    }
    if globals > MOST_GLOBALS {
        effects.retain(|effect| !is_global(effect));
        effects.push(Effect::Mutates(Outside::Global { name: "**".into() }));
    }
    effects
}

pub fn effect_named(name: &str) -> Effect {
    EFFECTS
        .into_iter()
        .find(|effect| effect_name(effect) == name)
        .unwrap_or_else(|| Effect::Named(name.to_owned()))
}

/// Whether this is more than reading something or throwing an error. Those two do
/// not matter for importing a module, and every effect that has a name does.
pub fn is_action(effect: &Effect) -> bool {
    is_outside(effect)
}

/// Why an import has an effect. It explains errors, and never changes what is accepted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Reason {
    pub effect: Effect,
    /// What the code does, to use after "which", such as "assigns to `window.fetch`".
    pub text: String,
    /// The file with that code, starting with the name of its package.
    pub file: String,
    pub line: usize,
}

/// The code that a person checked an entry for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Reviewed {
    /// A version, or `"*"` for all of them. In a declaration that was made, a version stands for the code
    /// that the declaration is about.
    Version(String),
    /// The digest of that code, by [`LibraryEffects::digest`]. The version is only there for people.
    #[serde(rename_all = "camelCase")]
    Code { version: String, digest: String },
}

/// What importing a module does.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ImportEffects {
    pub effects: Vec<Effect>,
    /// The names of functions with an effect, such as `toString`, that the import leaves behind.
    #[serde(default)]
    pub hidden: Vec<String>,
    /// At most one for each effect.
    #[serde(default)]
    pub reasons: Vec<Reason>,
    #[serde(default)]
    pub reviewed: Option<Reviewed>,
}

impl ImportEffects {
    pub fn unknown() -> Self {
        Self {
            effects: vec![Effect::Unknown],
            hidden: vec![],
            reasons: vec![],
            reviewed: None,
        }
    }
}

/// The files of one package that were read.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct ReadFiles {
    pub digest: String,
    /// From the folder of the package.
    pub names: Vec<String>,
}

/// The declaration for one import path of a library.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LibraryEffects {
    pub import: Option<ImportEffects>,
    pub common_js: Option<bool>,
    pub functions: Option<IndexMap<String, Rc<FunctionEffects>>>,
    pub package: Option<String>,
    pub version: Option<String>,
    /// The version of pure-program that made it.
    pub checker: Option<String>,
    pub format: Option<i64>,
    pub production_only: Option<bool>,
    pub platform: Option<Platforms>,
    pub dependencies: IndexMap<String, String>,
    pub files: IndexMap<String, ReadFiles>,
    /// If it is read as it is needed, `functions` has none.
    #[serde(skip)]
    pub(crate) unread: Option<UnreadFunctions>,
}

/// A program calls few of the functions of a library, and a library can have thousands.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UnreadFunctions {
    content: Arc<Value>,
    read: RefCell<FxHashMap<String, Rc<FunctionEffects>>>,
}

impl UnreadFunctions {
    fn get(&self, name: &str) -> Option<Rc<FunctionEffects>> {
        if let Some(known) = self.read.borrow().get(name) {
            return Some(known.clone());
        }
        let entry = FunctionEffects::deserialize(self.content["functions"].get(name)?);
        let entry = Rc::new(entry.expect("it was checked before"));
        self.read
            .borrow_mut()
            .insert(name.to_owned(), entry.clone());
        Some(entry)
    }
}

impl LibraryEffects {
    /// Reads only what is needed of a declaration without mistakes. Threads can share the `content`.
    pub fn from_checked(content: Arc<Value>) -> Result<Self, serde_json::Error> {
        let fields = content.as_object().into_iter().flatten();
        let others = fields
            .filter(|(name, _)| *name != "functions")
            .map(|(name, value)| (name.as_str(), value));
        let library = Self::deserialize(MapDeserializer::new(others))?;
        let read = RefCell::default();
        Ok(Self {
            unread: Some(UnreadFunctions { content, read }),
            ..library
        })
    }

    /// Of all the code that it is about, if it was made.
    pub fn digest(&self) -> Option<String> {
        let files = self.files.iter();
        let digests = files.map(|(path, files)| (path.as_str(), files.digest.as_str()));
        // Of some dependencies, no file was read.
        let others = self.dependencies.iter();
        let others = others.filter(|(path, _)| !self.files.contains_key(*path));
        let versions = others.map(|(path, version)| (path.as_str(), version.as_str()));
        (!self.files.is_empty()).then(|| digest_of_all(digests.chain(versions)))
    }

    /// Whether `pure-program generate` made it, and not a person.
    pub fn is_made(&self) -> bool {
        self.checker.is_some()
    }

    pub fn function(&self, name: &str) -> Option<Rc<FunctionEffects>> {
        match &self.unread {
            Some(unread) => unread.get(name),
            None => self.functions.as_ref()?.get(name).cloned(),
        }
    }
}

/// Goes up when declarations say more than before, so that the old ones have to be made again.
pub const FORMAT: i64 = 13;

/// Something that is the same only if it is the very same object.
#[derive(Debug)]
pub struct Same<T>(pub Rc<T>);

impl<T> Clone for Same<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> PartialEq for Same<T> {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl<T> Eq for Same<T> {}

impl<T> Hash for Same<T> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Rc::as_ptr(&self.0).hash(state);
    }
}

/// An entry without gaps.
#[derive(Clone, Debug)]
pub struct Completed {
    pub entry: Rc<FunctionEffects>,
    /// What nothing is known about, such as `effects` or `returns.effects`. Because of that, `unknown` is among the effects.
    pub missing: Rc<[String]>,
}

/// Entries that were completed. The same ones always give the same object, by which answers are remembered.
type Entries = FxHashMap<(Same<FunctionEffects>, Option<Same<FunctionEffects>>), Completed>;

#[derive(Default)]
pub struct EffectMemory(RefCell<Entries>);

impl EffectMemory {
    /// Fills in what a person left out from what was made for the same function.
    pub fn complete(
        &self,
        written: &Rc<FunctionEffects>,
        made: Option<&Rc<FunctionEffects>>,
    ) -> Completed {
        let key = (Same(written.clone()), made.cloned().map(Same));
        if let Some(known) = self.0.borrow().get(&key) {
            return known.clone();
        }
        let own = FunctionEffects {
            reviewed: None,
            optional: None,
            generated: None,
            ..(**written).clone()
        };
        let mut missing = vec![];
        let entry = complete_function(&own, made.map(|made| &**made), "", &mut missing);
        let result = Completed {
            entry: Rc::new(entry),
            missing: missing.into(),
        };
        self.0.borrow_mut().insert(key, result.clone());
        result
    }
}

fn path_to(path: &str, part: &str) -> String {
    if path.is_empty() {
        part.to_owned()
    } else {
        format!("{path}.{part}")
    }
}

fn place_name(place: Place) -> String {
    match place {
        Place::At(index) => index.to_string(),
        Place::This => "this".to_owned(),
        Place::Every => "*".to_owned(),
    }
}

fn complete_function(
    written: &FunctionEffects,
    made: Option<&FunctionEffects>,
    path: &str,
    missing: &mut Vec<String>,
) -> FunctionEffects {
    // If a part of it is unknown, what it does not say can happen too.
    let known = made.filter(|made| !made.has(&Effect::Unknown));
    let own = written.clone();
    let mut all = match known {
        None => own,
        Some(known) => {
            let known = known.clone();
            FunctionEffects {
                effects: own.effects.or(known.effects),
                params: own.params.or(known.params),
                passes_on: own.passes_on.or(known.passes_on),
                passes_on_inside: own.passes_on_inside.or(known.passes_on_inside),
                rest: own.rest.or(known.rest),
                returns: own.returns.or(known.returns),
                reviewed: own.reviewed.or(known.reviewed),
                optional: own.optional.or(known.optional),
                generated: own.generated.or(known.generated),
                param: own.param.or(known.param),
                new: own.new.or(known.new),
                promise: own.promise.or(known.promise),
                inside: own.inside.or(known.inside),
                keeps: own.keeps.or(known.keeps),
                keeps_inside: own.keeps_inside.or(known.keeps_inside),
            }
        }
    };
    if written.effects.is_none() && known.is_none() {
        missing.push(path_to(path, "effects"));
    }
    all.effects = written
        .effects
        .clone()
        .or_else(|| made?.effects.clone())
        .or(Some(UNKNOWN.to_vec()));
    let returned = made.and_then(|made| made.returns.as_ref());
    all.returns = match &written.returns {
        None => returned.cloned(),
        Some(returns) => Some(complete_value(
            returns,
            returned,
            &path_to(path, "returns"),
            missing,
        )),
    };
    all.params = complete_positions(
        written.params.as_ref(),
        known.and_then(|known| known.params.as_ref()),
        |place| match place {
            Place::At(index) => known?.parameter_at(index),
            place => known?.params.as_ref()?.0.get(&place),
        },
        |parameter, other, place| {
            let path = path_to(&path_to(path, "params"), &place_name(place));
            Rc::new(complete_parameter(
                parameter,
                other.map(|other| &**other),
                &path,
                missing,
            ))
        },
    );
    all
}

fn complete_parameter(
    written: &ParameterEffects,
    made: Option<&ParameterEffects>,
    path: &str,
    missing: &mut Vec<String>,
) -> ParameterEffects {
    let runs = written
        .runs
        .or(made.and_then(|made| made.runs))
        .unwrap_or(Moment::Now);
    let returns = match (&written.returns, made) {
        (Some(returns), made) => {
            let made = made.and_then(|made| made.returns.as_deref());
            let path = path_to(path, "returns");
            Some(Rc::new(complete_parameter(returns, made, &path, missing)))
        }
        (None, Some(made)) => made.returns.clone(),
        (None, None) => (runs == Moment::Now).then(undescribed),
    };
    let params = complete_positions(
        written.params.as_ref(),
        made.and_then(|made| made.params.as_ref()),
        |place| match place {
            Place::At(index) => made?.given_at(index),
            place => made?.params.as_ref()?.0.get(&place),
        },
        |value, other, place| {
            let path = path_to(&path_to(path, "params"), &place_name(place));
            complete_value(value, other, &path, missing)
        },
    );
    let inside = complete_inside(
        written.inside.as_ref(),
        made.and_then(|made| made.inside.as_ref()),
        |parameter, other, key| {
            let path = path_to(&path_to(path, "inside"), key);
            Rc::new(complete_parameter(
                parameter,
                other.map(|other| &**other),
                &path,
                missing,
            ))
        },
    );
    ParameterEffects {
        runs: Some(runs),
        effects: written.effects.clone(),
        promise: written.promise.clone(),
        params,
        returns,
        inside,
        is_undescribed: false,
    }
}

fn complete_value(
    written: &ValueEffects,
    made: Option<&ValueEffects>,
    path: &str,
    missing: &mut Vec<String>,
) -> ValueEffects {
    let is_new = || FunctionEffects {
        new: Some(true),
        ..FunctionEffects::default()
    };
    let own = match written {
        ValueEffects::Primitive => return ValueEffects::Primitive,
        ValueEffects::New => is_new(),
        ValueEffects::Object(object) => (**object).clone(),
    };
    // Only that it is a promise does not say what is in there.
    let is_only_promise = own.promise.is_some()
        && own
            == FunctionEffects {
                promise: own.promise.clone(),
                ..FunctionEffects::default()
            };
    if is_only_promise {
        let other = match made {
            Some(ValueEffects::New) => is_new(),
            Some(ValueEffects::Object(object)) => (**object).clone(),
            _ => FunctionEffects::default(),
        };
        return ValueEffects::Object(Rc::new(FunctionEffects {
            promise: own.promise,
            ..other
        }));
    }
    // What a person says that it is goes before what was found.
    let other = made
        .and_then(ValueEffects::object)
        .filter(|_| own.param.is_none());
    let inside = complete_inside(
        own.inside.as_ref(),
        other.and_then(|other| other.inside.as_ref()),
        |value, found, key| {
            let path = path_to(&path_to(path, "inside"), key);
            complete_value(value, found, &path, missing)
        },
    );
    let called = other.filter(|other| other.effects.is_some());
    if !own.says_of_calling() && called.is_none() {
        if inside.is_none() && *written == ValueEffects::New {
            return ValueEffects::New;
        }
        return ValueEffects::Object(Rc::new(FunctionEffects { inside, ..own }));
    }
    let every = || Some(vec![Place::Every]);
    let keeps = own.keeps.clone().or_else(|| match called {
        Some(called) => called.keeps.clone(),
        None => every(),
    });
    let keeps_inside = own.keeps_inside.clone().or_else(|| match called {
        Some(called) => called.keeps_inside.clone(),
        None => every(),
    });
    let whole = complete_function(&own, called.map(|called| &**called), path, missing);
    ValueEffects::Object(Rc::new(FunctionEffects {
        keeps: keeps.or(whole.keeps),
        keeps_inside: keeps_inside.or(whole.keeps_inside),
        inside: inside.or(whole.inside),
        ..whole
    }))
}

/// Fills in each item, and adds those that only `made` has.
fn complete_positions<'e, Item: Clone>(
    written: Option<&Positions<Item>>,
    made: Option<&'e Positions<Item>>,
    made_at: impl Fn(Place) -> Option<&'e Item>,
    mut change: impl FnMut(&Item, Option<&Item>, Place) -> Item,
) -> Option<Positions<Item>> {
    let Some(Positions(own)) = written else {
        return made.cloned();
    };
    let mut all: BTreeMap<_, _> = own
        .iter()
        .map(|(&place, item)| (place, change(item, made_at(place), place)))
        .collect();
    for (&place, item) in made.iter().flat_map(|made| &made.0) {
        if !own.contains_key(&place) {
            let item = match own.get(&Place::Every) {
                Some(every) => change(every, Some(item), place),
                None => item.clone(),
            };
            all.insert(place, item);
        }
    }
    Some(Positions(all))
}

/// The same by name.
fn complete_inside<Item: Clone>(
    written: Option<&Inside<Item>>,
    made: Option<&Inside<Item>>,
    mut change: impl FnMut(&Item, Option<&Item>, &str) -> Item,
) -> Option<Inside<Item>> {
    let Some(own) = written else {
        return made.cloned();
    };
    let mut all: Inside<Item> = own
        .iter()
        .map(|(key, item)| {
            let found = inside_at(made, Some(key));
            (key.clone(), change(item, found, key))
        })
        .collect();
    for (key, item) in made.into_iter().flatten() {
        if !own.contains_key(key) {
            let item = match own.get("*") {
                Some(every) => change(every, Some(item), key),
                None => item.clone(),
            };
            all.insert(key.clone(), item);
        }
    }
    Some(all)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(text: &str) -> Rc<FunctionEffects> {
        Rc::new(serde_json::from_str(text).expect("it is an entry"))
    }

    #[test]
    fn long_lists_of_changes_become_short() {
        let variable = |index: usize| {
            let (name, file) = (format!("v{index}").into(), "a.js".into());
            Effect::Mutates(Outside::Variable { name, file })
        };
        let global = |name: &str| Effect::Mutates(Outside::Global { name: name.into() });
        let few: Vec<_> = (0..MOST_VARIABLES).map(variable).collect();
        assert_eq!(summarized(few.clone()), few);
        let many = (0..=MOST_VARIABLES).map(variable).chain([global("a")]);
        assert_eq!(
            summarized(many.collect()),
            [global("a"), Effect::SideEffect]
        );
        let many = (0..=MOST_GLOBALS).map(|index| global(&index.to_string()));
        assert_eq!(summarized(many.collect()), [global("**")]);
    }

    #[test]
    fn fills_in_what_a_person_left_out() {
        let written = entry(r#"{ "effects": ["log"], "params": { "0": { "effects": [] } } }"#);
        let made = entry(
            r#"{ "effects": ["throws", { "kind": "mutates", "target": { "kind": "param", "index": 1 } }], "params": { "0": { "runs": "later" }, "*": { "runs": "now" } }, "returns": "new" }"#,
        );
        let memory = EffectMemory::default();
        let Completed { entry, missing } = memory.complete(&written, Some(&made));
        assert!(missing.is_empty());
        assert_eq!(entry.names(), [Effect::Named("log".to_owned())]);
        assert_eq!(entry.returns, Some(ValueEffects::New));
        assert_eq!(entry.is_run_at(Some(0)), IsRun::No);
        assert_eq!(entry.is_run_at(Some(1)), IsRun::Yes);
        let again = memory.complete(&written, Some(&made)).entry;
        assert!(Rc::ptr_eq(&entry, &again));
    }

    #[test]
    fn takes_what_nothing_says_for_unknown() {
        let written = entry(r#"{ "returns": { "keeps": [0] } }"#);
        let Completed { entry, missing } = EffectMemory::default().complete(&written, None);
        assert_eq!(entry.names(), [Effect::Unknown]);
        assert_eq!(*missing, ["effects", "returns.effects"]);
    }

    #[test]
    fn counts_what_escapes_as_a_side_effect() {
        let keeps = entry(
            r#"{ "effects": [{ "kind": "escapes", "target": { "kind": "param", "index": 0 } }] }"#,
        );
        assert_eq!(keeps.names(), [Effect::SideEffect]);
        let adds = entry(
            r#"{ "effects": [{ "kind": "escapes", "target": { "kind": "param", "index": 0 } }, { "kind": "mutates", "target": { "kind": "this" } }] }"#,
        );
        assert_eq!(adds.names(), []);
    }
}
