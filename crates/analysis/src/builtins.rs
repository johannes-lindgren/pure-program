//! Looks up what the functions of standard JavaScript and of browsers do.

use std::cell::Cell;
use std::rc::Rc;

use pure_core::Effect;
use pure_typescript::{File, Memory, Node, SyntaxKind as K};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use crate::context::Context;
use crate::effects::{
    FunctionEffects, Moment, Place, PromiseEffects, Same, ValueEffects, escaping_in, mutated_by,
    names_of,
};
use crate::platform::{Origin, module_around, origin_of};

use crate::syntax::{
    arguments_of, callee_of, is_indirect, is_property_or_element, is_string_literal_like,
    member_name, unwrap,
};

/// Whose object a function returns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Returns {
    Place(Place),
    New,
    /// Something inside of the object that it is called on.
    Inside,
    /// What a callback returns.
    Callback,
    Primitive,
}

impl<'de> Deserialize<'de> for Returns {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = Value::deserialize(deserializer)?;
        Ok(match value.as_str() {
            Some("new") => Self::New,
            Some("inside") => Self::Inside,
            Some("callback") => Self::Callback,
            Some("primitive") => Self::Primitive,
            _ => Self::Place(Place::deserialize(value).map_err(serde::de::Error::custom)?),
        })
    }
}

/// Which arguments a function uses in a way that can run other code.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Implicit {
    pub convert: Vec<Place>,
    pub getters: Vec<Place>,
    pub iterate: Vec<Place>,
    pub then: Vec<Place>,
    #[serde(rename = "toJSON")]
    pub to_json: Vec<Place>,
    /// What it asks for the class of what it gives back.
    pub species: Vec<Place>,
    /// Of what it looks for methods with other names from `Symbol`.
    pub symbols: Vec<Place>,
    pub traps: Vec<Place>,
}

/// Which errors are possible: one that is thrown, or a promise that is rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Errors {
    pub throws: bool,
    pub rejects: bool,
}

/// An entry of the catalog. Its README explains the fields.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Builtin {
    #[serde(skip)]
    pub name: String,
    /// This is from an effect file, which has more fields but does not have all of these.
    #[serde(skip)]
    pub described: Option<Rc<FunctionEffects>>,
    pub effects: Vec<Effect>,
    /// What it is called in JavaScript, such as `Date.now`.
    pub js: Option<String>,
    /// What it reads or changes outside of the program, such as `clock`.
    touches: Vec<String>,
    pub mutates: Vec<Place>,
    pub stores: Vec<Place>,
    /// For an entry that a person wrote, or of an effect file: what is kept after the call.
    #[serde(skip)]
    pub escapes: Vec<Place>,
    pub shares: Vec<Place>,
    pub returns: Option<Returns>,
    pub calls: Vec<Place>,
    pub later: Vec<Place>,
    pub implicit: Option<Implicit>,
    /// For an entry that tells an error that is thrown from a promise that is rejected.
    #[serde(skip)]
    pub errors: Option<Errors>,
    /// Position of the parameter that takes all further arguments.
    pub rest: Option<usize>,
    /// When it throws, for arguments of the right type.
    pub throws: Option<String>,
    /// What rules that out.
    pub throws_unless: Option<String>,
    unless: Vec<Purer>,
}

/// What a function does instead under some condition. What it leaves out stays the same.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Purer {
    when: String,
    effects: Option<Vec<Effect>>,
    mutates: Option<Vec<Place>>,
    stores: Option<Vec<Place>>,
    shares: Option<Vec<Place>>,
    returns: Option<Returns>,
    calls: Option<Vec<Place>>,
    later: Option<Vec<Place>>,
    implicit: Option<Implicit>,
    throws: Option<String>,
    throws_unless: Option<String>,
}

/// The names of effects of built-ins. The rest of what those do to the outside is a side effect.
pub const DEFAULT_NAMES: [&str; 7] = [
    "dom", "log", "network", "random", "storage", "time", "timer",
];

type Entries = FxHashMap<String, Builtin>;

/// What is known about functions that have no code.
pub struct BuiltinMemory<'a> {
    standard: Entries,
    /// What browsers, Node.js and Cloudflare Workers all have.
    shared: Entries,
    browser: Entries,
    /// Functions in a module start with its name, as in `fs.readFileSync`.
    node: Entries,
    cloudflare: Entries,
    known: Memory<Node<'a>, Option<Rc<Builtin>>>,
    /// The functions that stand for those in effect files, by the file that uses them.
    made: Memory<(Same<FunctionEffects>, Node<'a>), Node<'a>>,
    count: Cell<u32>,
}

impl Default for BuiltinMemory<'_> {
    fn default() -> Self {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Catalog {
            without_type_script_name: Entries,
            functions: Entries,
        }
        let catalog = include_str!("../../../packages/builtins/catalog.json");
        let catalog: Catalog = serde_json::from_str(catalog).expect("the catalog is valid");
        let mut standard = catalog.without_type_script_name;
        standard.extend(catalog.functions);
        for (name, entry) in &mut standard {
            entry.name = name.clone();
            give_name(entry);
        }
        Self {
            standard,
            shared: read_list(include_str!("../../../packages/builtins/shared.json")),
            browser: read_list(include_str!("../../../packages/builtins/browser.json")),
            node: read_list(include_str!("../../../packages/builtins/node.json")),
            cloudflare: read_list(include_str!("../../../packages/builtins/cloudflare.json")),
            known: Memory::default(),
            made: Memory::default(),
            count: Cell::new(0),
        }
    }
}

fn read_list(text: &str) -> Entries {
    let mut entries: Entries = serde_json::from_str(text).expect("the list is valid");
    for (name, entry) in &mut entries {
        entry.name = name.clone();
        // They can turn what they get into text, and read its properties.
        let first = || vec![Place::At(0)];
        entry.implicit.get_or_insert_with(|| Implicit {
            convert: first(),
            getters: first(),
            iterate: first(),
            ..Implicit::default()
        });
        entry.rest = entry.rest.or(Some(0));
    }
    entries
}

/// Gives the side effect a name, if that says all of it.
fn give_name(entry: &mut Builtin) {
    let names: Option<Vec<_>> = entry
        .touches
        .iter()
        .map(|touched| match touched.as_str() {
            "clock" => Some("time"),
            "random" => Some("random"),
            _ => None,
        })
        .collect();
    let Some(names) = names.filter(|names| !names.is_empty()) else {
        return;
    };
    entry.effects = entry
        .effects
        .iter()
        .flat_map(|effect| match effect {
            Effect::SideEffect => names
                .iter()
                .map(|&name| Effect::Named(name.to_owned()))
                .collect(),
            effect => vec![effect.clone()],
        })
        .collect();
}

/// The effect of what `Window` and every kind of element have, and what `globals` calls it.
fn impure(name: &str) -> Option<(&'static str, Option<&str>)> {
    if name.starts_with("Console.") {
        return Some(("log", None));
    }
    let last = name.rsplit('.').next().unwrap_or(name);
    matches!(
        last,
        "addEventListener" | "dispatchEvent" | "removeEventListener"
    )
    .then_some(("dom", Some(last)))
}

/// The name in the lists of Node.js and Cloudflare Workers: `fs.readFileSync` for a function in
/// `declare module "node:fs"`. The types of a package can also be in modules without a name.
fn with_module(declaration: Node<'_>, name: &str) -> String {
    let (start, own) = match name.strip_prefix("new ") {
        Some(class) => ("new ", class),
        None => ("", name),
    };
    let module = module_around(declaration);
    let own = match own.strip_prefix('"') {
        // `"node:fs".readFileSync`, or only `"node:assert"` for what the module itself is.
        Some(rest) => rest
            .split_once("\".")
            .map_or(module.unwrap_or(own), |(_, own)| own),
        None => own,
    };
    match module {
        // `declare module "path" { namespace path { ... } export = path }`
        Some(module)
            if own
                .strip_prefix(module)
                .is_none_or(|rest| !rest.is_empty() && !rest.starts_with('.')) =>
        {
            format!("{start}{module}.{own}")
        }
        _ => format!("{start}{own}"),
    }
}

/// `new URL` for `new url.URL`. Node.js has its globals in modules too, and its types declare some only there.
fn without_module(declaration: Node<'_>, name: &str) -> String {
    let (start, own) = match name.strip_prefix("new ") {
        Some(class) => ("new ", class),
        None => ("", name),
    };
    let own = module_around(declaration)
        .and_then(|module| own.strip_prefix(module)?.strip_prefix('.'))
        .unwrap_or(own);
    format!("{start}{}", own.strip_prefix("webcrypto.").unwrap_or(own))
}

/// What code calls an object, by what the start of the name is in the types.
const OBJECTS: [(&str, &str); 10] = [
    ("Console.", "console."),
    ("Performance.", "performance."),
    ("BufferConstructor.", "Buffer."),
    ("NodeJS.EventEmitter.", "events.EventEmitter."),
    ("NodeJS.Process.", "process."),
    ("NodeJS.HRTime.", "process.hrtime."),
    ("HRTime", "process.hrtime"),
    ("ErrorConstructor.", "Error."),
    (
        "events.EventEmitter.InternalEventEmitter.",
        "events.EventEmitter.",
    ),
    ("path.PlatformPath.", "path."),
];

/// What `globals` calls something of a platform: `console.log`, and `addEventListener` for every object that has it.
fn global_name_of(name: &str) -> String {
    if let Some((_, Some(name))) = impure(name) {
        return name.to_owned();
    }
    let object = OBJECTS
        .iter()
        .find_map(|(class, object)| Some((object, name.strip_prefix(class)?)));
    object.map_or_else(
        || name.to_owned(),
        |(object, rest)| format!("{object}{rest}"),
    )
}

impl Builtin {
    /// Whether this only changes regular expressions with the flag `g` or `y`.
    pub fn needs_state(&self) -> bool {
        let is_it = |purer: &Purer| purer.when == "the regular expression has no g or y flag";
        self.unless.iter().any(is_it)
    }

    /// Whether it can throw for arguments of the right type. An assignment to a frozen object throws too, and no type tells that.
    pub fn may_throw(&self) -> bool {
        self.throws.is_some()
            && !matches!(
                self.throws_unless.as_deref(),
                Some("the types are right" | "nothing is frozen" | "nothing is detached")
            )
    }

    /// What it does for the arguments for which it does less.
    pub fn excepted_effects(&self) -> &[Effect] {
        let excepted = self.unless.iter().find_map(|purer| purer.effects.as_ref());
        excepted.unwrap_or(&self.effects)
    }

    /// The list of an entry in the settings says everything that the function does.
    fn with_effects(mut self, written: &[crate::effects::DeclaredEffect]) -> Self {
        let names = names_of(written);
        // For which arguments it throws is still known, if it does by default.
        if !names.contains(&Effect::Throws) {
            (self.throws, self.throws_unless) = (None, None);
        } else if !self.may_throw() {
            (self.throws, self.throws_unless) = (Some("always".to_owned()), None);
        }
        // The arguments for which it does less are no longer known either, if nothing is known.
        if names.contains(&Effect::Unknown) {
            self.unless.clear();
        }
        self.effects = names
            .into_iter()
            .filter(|effect| *effect != Effect::Throws)
            .collect();
        self.mutates = mutated_by(written);
        self.escapes = escaping_in(written);
        self
    }

    /// Whether an argument is at one of these positions.
    pub fn is_at(&self, index: usize, places: &[Place]) -> bool {
        places.contains(&Place::At(index))
            || self
                .rest
                .is_some_and(|rest| index > rest && places.contains(&Place::At(rest)))
    }

    /// Whether an argument can be a callback. If that is not clear, it is.
    pub fn is_callback_at<'a>(&self, call: Node<'a>, argument: Node<'a>) -> bool {
        // `bind.call(f, object)` only makes another function.
        if is_indirect(call) {
            let is_bind = self
                .name
                .strip_suffix("Function.bind")
                .is_some_and(|start| {
                    start
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
                });
            return !is_bind;
        }
        let all = arguments_of(call);
        let Some(index) = all.iter().position(|&each| each == argument) else {
            return false;
        };
        let calls_any = !(self.calls.is_empty() && self.later.is_empty());
        (calls_any && all[..=index].iter().any(|each| each.is(K::SpreadElement)))
            || self.is_at(index, &self.calls)
            || self.is_at(index, &self.later)
    }
}

/// Whose object it is that a function returns.
fn ownership_of(returns: Option<&ValueEffects>) -> Option<Returns> {
    match returns? {
        ValueEffects::New => Some(Returns::New),
        ValueEffects::Primitive => Some(Returns::Primitive),
        ValueEffects::Object(object) => object
            .param
            .map(Returns::Place)
            .or(object.new.map(|_| Returns::New)),
    }
}

impl<'a> Context<'a> {
    /// Makes a declaration for a function in an effect file, so that it is treated as one of the built-ins.
    pub fn declaration_for(self, described: &Rc<FunctionEffects>, file: &'a File) -> Node<'a> {
        let memory = &self.shared.builtins;
        let key = (Same(described.clone()), file.root());
        memory.made.get(key, || {
            memory.count.set(memory.count.get() + 1);
            let declaration = file.made_function(memory.count.get());
            let calls = described
                .params
                .iter()
                .flat_map(|params| &params.0)
                .filter(|(place, parameter)| {
                    **place != Place::Every && parameter.runs == Some(Moment::Now)
                })
                .map(|(&place, _)| place)
                .collect();
            let throws = described.has(&Effect::Throws);
            let errors = described.promise_returned().map(|promise| Errors {
                throws,
                rejects: PromiseEffects::can_reject(promise),
            });
            let builtin = Builtin {
                name: "a function in an effect file".to_owned(),
                described: Some(described.clone()),
                effects: described.names(),
                errors,
                mutates: described.mutated(),
                escapes: described.escaping(),
                calls,
                rest: described.rest,
                returns: ownership_of(described.returns.as_ref()),
                ..Builtin::default()
            };
            memory.known.know(declaration, Some(Rc::new(builtin)));
            declaration
        })
    }

    /// What an effect file says about a function, if it stands for one of those.
    pub fn effects_in(self, declaration: Node<'a>) -> Option<Rc<FunctionEffects>> {
        let builtin = self.shared.builtins.known.known(&declaration)??;
        builtin.described.clone()
    }

    /// `None` for a function that is not listed, so that nothing is known about it.
    pub fn builtin_of(self, declaration: Node<'a>) -> Option<Rc<Builtin>> {
        let memory = &self.shared.builtins;
        memory
            .known
            .get(declaration, || self.find_builtin(declaration).map(Rc::new))
    }

    fn find_builtin(self, declaration: Node<'a>) -> Option<Builtin> {
        let memory = &self.shared.builtins;
        let name = self.name_of(declaration);
        let name = name.as_ref();
        let is_standard = self.is_standard_library(declaration);
        // Another library can have, say, its own `Array.map`.
        let origin = if is_standard {
            Some(Origin::TypeScript)
        } else {
            origin_of(declaration.file)
        };
        // `window.atob` is the same as `atob`.
        let short = ["Window.", "WindowOrWorkerGlobalScope."]
            .iter()
            .find_map(|start| name.strip_prefix(start))
            .unwrap_or(name);
        let short = match origin {
            Some(Origin::Node | Origin::Cloudflare) => &with_module(declaration, short),
            _ => short,
        };
        let entry = origin
            .and_then(|origin| {
                let is_known = self.settings().platforms().has(origin.platform());
                let own = match origin {
                    Origin::TypeScript => &memory.browser,
                    Origin::Node => &memory.node,
                    Origin::Cloudflare => &memory.cloudflare,
                };
                let standard = is_standard.then(|| memory.standard.get(name));
                standard
                    .flatten()
                    .or_else(|| own.get(short).filter(|_| is_known))
                    .or_else(|| memory.shared.get(short))
                    .or_else(|| memory.shared.get(&without_module(declaration, short)))
            })
            .cloned()
            .or_else(|| {
                let (effect, _) = impure(name)?;
                Some(Builtin {
                    effects: vec![Effect::Named(effect.to_owned())],
                    ..Builtin::default()
                })
            })?;
        let entry = Builtin {
            name: name.to_owned(),
            ..entry
        };
        // A function of the project with the same name is not the one that `globals` is about.
        let global = origin.map(|_| entry.js.clone().unwrap_or_else(|| global_name_of(short)));
        match global.and_then(|global| self.settings().globals.get(&global)) {
            Some(written) => Some(entry.with_effects(&written.effects)),
            None => Some(entry),
        }
    }

    /// Whether this is `util.inherits` of Node.js, which makes the prototype of one class the parent of that of another.
    pub fn is_inherits(self, declaration: Node<'a>) -> bool {
        self.builtin_of(declaration)
            .is_some_and(|builtin| with_module(declaration, &builtin.name) == "util.inherits")
    }

    /// The same for one call.
    pub fn builtin_in(self, call: Node<'a>, declaration: Node<'a>) -> Option<Rc<Builtin>> {
        let builtin = self.builtin_of(declaration)?;
        if builtin.unless.is_empty() || is_indirect(call) {
            return Some(builtin);
        }
        let mut all = (*builtin).clone();
        for purer in &builtin.unless {
            if self.is_so(&purer.when, call) {
                let Purer {
                    when: _,
                    effects,
                    mutates,
                    stores,
                    shares,
                    returns,
                    calls,
                    later,
                    implicit,
                    throws,
                    throws_unless,
                } = purer.clone();
                all.effects = effects.unwrap_or(all.effects);
                all.mutates = mutates.unwrap_or(all.mutates);
                all.stores = stores.unwrap_or(all.stores);
                all.shares = shares.unwrap_or(all.shares);
                all.returns = returns.or(all.returns);
                all.calls = calls.unwrap_or(all.calls);
                all.later = later.unwrap_or(all.later);
                all.implicit = implicit.or(all.implicit);
                all.throws = throws.or(all.throws);
                all.throws_unless = throws_unless.or(all.throws_unless);
            }
        }
        Some(Rc::new(all))
    }

    /// When a purer answer holds. Regular expressions and texts are handled where it is checked what may be changed.
    fn is_so(self, condition: &str, call: Node<'a>) -> bool {
        let arguments = arguments_of(call);
        let is_spread = |argument: Option<&Node>| {
            argument.is_some_and(|argument| argument.is(K::SpreadElement))
        };
        let first = arguments.first().copied();
        let is_missing_or = |is_meant: &dyn Fn(Node<'a>) -> bool| {
            first.is_none_or(|first| !first.is(K::SpreadElement) && is_meant(first))
        };
        match condition {
            "it has arguments" => first.is_some() && !is_spread(first.as_ref()),
            "there is no argument 0" => first.is_none(),
            "argument 1 is empty" => {
                !is_spread(arguments.first())
                    && !is_spread(arguments.get(1))
                    && arguments.get(1).is_none_or(|&imports| {
                        let imports = unwrap(imports);
                        imports.is(K::ObjectLiteralExpression) && imports.properties().is_empty()
                    })
            }
            "there is no argument 1" => {
                arguments.len() < 2 && !arguments.iter().any(|each| each.is(K::SpreadElement))
            }
            // An element with a dash in its name is made by code of the page.
            "argument 0 is the name of an element of HTML" => {
                first.is_some_and(|name| is_string_literal_like(name) && is_element(name.text()))
            }
            "argument 0 is not an object" => is_missing_or(&|argument| self.is_primitive(argument)),
            "argument 0 is not an ArrayBuffer or SharedArrayBuffer" => is_missing_or(&|argument| {
                let r#type = self.type_at(argument);
                self.is_primitive(argument)
                    || r#type.is_array()
                    || r#type.is_tuple()
                    || r#type
                        .symbol()
                        .is_some_and(|symbol| symbol.name().ends_with("Array"))
            }),
            _ => false,
        }
    }

    /// Whether an expression is a regular expression without the flags `g` and `y`.
    /// With those, methods such as `test` change the position where they go on.
    pub fn is_stateless_reg_exp(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        let has_state = |flags: &str| flags.contains(['g', 'y']);
        match node.kind() {
            K::RegularExpressionLiteral => {
                let text = node.text();
                !has_state(&text[text.rfind('/').unwrap_or(0)..])
            }
            K::NewExpression | K::CallExpression => {
                let callee = node.expression();
                let arguments = arguments_of(node);
                callee.is(K::Identifier)
                    && callee.text() == "RegExp"
                    && arguments
                        .first()
                        .is_some_and(|&pattern| self.is_primitive(pattern))
                    && arguments.get(1).is_none_or(|&flags| {
                        is_string_literal_like(flags) && !has_state(flags.text())
                    })
            }
            K::Identifier => self
                .symbol_of(node)
                .and_then(|symbol| symbol.value_declaration())
                .filter(|declaration| declaration.is(K::VariableDeclaration))
                .and_then(|declaration| self.initial_value(declaration))
                .is_some_and(|value| self.is_stateless_reg_exp(value)),
            _ => false,
        }
    }

    /// Whether this is `RegExp.prototype.test.bind(/^[a-z]$/)`, with a regular expression that
    /// nothing else has and that no call changes.
    pub fn binds_stateless_reg_exp(self, node: Node<'a>) -> bool {
        node.is(K::CallExpression)
            && !node.arguments().is_empty()
            && node.arguments().iter().enumerate().all(|(index, this)| {
                index == 0
                    && unwrap(this).is(K::RegularExpressionLiteral)
                    && self.is_stateless_reg_exp(this)
            })
            && {
                let bind = unwrap(node.expression());
                is_property_or_element(bind) && self.accessed_name(bind) == Some("bind")
            }
    }

    /// Whether a variable always has what that gives.
    pub fn is_bound_to_reg_exp(self, function: Node<'a>) -> bool {
        let name = unwrap(function);
        name.is(K::Identifier)
            && self
                .symbol_of(name)
                .and_then(|symbol| symbol.value_declaration())
                .filter(|declaration| declaration.is(K::VariableDeclaration))
                .filter(|&declaration| self.keeps_initial_value(declaration))
                .and_then(Node::initializer)
                .is_some_and(|value| self.binds_stateless_reg_exp(unwrap(value)))
    }
}

/// Whether this is a name such as `div` or `h1`.
fn is_element(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_alphabetic())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

/// What a call passes at these places. It is `None` if that is not clear.
pub fn objects_at<'a>(
    call: Node<'a>,
    places: &[Place],
    rest: Option<usize>,
) -> Vec<Option<Node<'a>>> {
    let arguments = arguments_of(call);
    let is_indirect = is_indirect(call);
    let mut all = places.to_vec();
    if let Some(rest) = rest.filter(|&rest| places.contains(&Place::At(rest)) && !is_indirect) {
        for index in rest + 1..arguments.len() {
            if !all.contains(&Place::At(index)) {
                all.push(Place::At(index));
            }
        }
    }
    let method = unwrap(callee_of(call));
    let receiver =
        (!call.is(K::NewExpression) && is_property_or_element(method)).then(|| method.expression());
    let is_unclear = |index: usize| {
        arguments
            .iter()
            .take(index + 1)
            .any(|each| each.is(K::SpreadElement))
    };
    all.into_iter()
        .flat_map(|place| {
            // `push.call(list, 1)` changes `list`.
            if is_indirect {
                let is_call =
                    method.is(K::PropertyAccessExpression) && member_name(method) == "call";
                let index = match place {
                    Place::At(index) => index + 1,
                    _ => 0,
                };
                if (index > 0 && !is_call) || is_unclear(index) {
                    return Some(None);
                }
                return match arguments.get(index) {
                    Some(&argument) => Some(Some(argument)),
                    None => (index == 0).then_some(None),
                };
            }
            let Place::At(position) = place else {
                return Some(receiver);
            };
            // A tag gets the text first.
            let index = if call.is(K::TaggedTemplateExpression) {
                position.checked_sub(1)?
            } else {
                position
            };
            if is_unclear(index) {
                return Some(None);
            }
            // Without an argument, there is nothing to change.
            arguments.get(index).map(|&argument| Some(argument))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_catalog() {
        let memory = BuiltinMemory::default();
        assert_eq!(
            memory.standard["Math.random"].effects,
            [Effect::Named("random".to_owned())]
        );
        assert_eq!(memory.shared["fetch"].rest, Some(0));
        assert_eq!(global_name_of("Console.log"), "console.log");
        assert_eq!(
            global_name_of("Element.addEventListener"),
            "addEventListener"
        );
        assert!(is_element("h1") && !is_element("my-element"));
    }
}
