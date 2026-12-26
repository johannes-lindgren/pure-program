//! Methods that accept less than the type of their object says.
//!
//! For a property with a function, TypeScript checks that it accepts everything that its type
//! says. For methods it does not: a `handle(dog: Dog)` is fine where `handle(animal: Animal)` is
//! expected. Who calls it with a cat gets no error, and the method gets a cat.

use pure_typescript::{
    Memory, Node, Signature, Symbol, SyntaxKind as K, Type, symbol_flags, type_flags,
};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::Errors;
use crate::check::Check;
use crate::syntax::{has_written_parameter, heritage, inside, is_function_value};
use crate::types::{ANYTHING, Parameters, constrained, is_rest};

const NAME: &str = "no-unsafe-method";

/// How deep to look into objects.
const DEPTH: usize = 4;

/// How many properties to compare in what the functions of one value return. A type with many
/// methods that return others with many methods takes too long otherwise.
const PROPERTIES_OF_RESULTS: usize = 100;

#[derive(Default)]
pub struct KnownMethods<'a> {
    narrowed: Memory<(Type<'a>, Type<'a>), Vec<Narrowed<'a>>>,
    /// For each parent of a class or an interface.
    declared: Memory<Node<'a>, Vec<(Node<'a>, Narrowed<'a>)>>,
}

/// A method that accepts less than it should.
#[derive(Clone)]
pub struct Narrowed<'a> {
    /// The properties that lead to it, from the whole value.
    path: Vec<Symbol<'a>>,
    /// The type that says what it accepts.
    holder: Type<'a>,
    /// The type of the object that the method is of.
    object: Type<'a>,
    expected: Type<'a>,
    accepted: Type<'a>,
    /// Where the parameter is written, if it is.
    parameter: Option<Node<'a>>,
    /// The function that returned the object, if there is one.
    returned_by: Option<Node<'a>>,
}

/// What was compared on the way from a whole value to a method in it.
#[derive(Default)]
struct Search<'a> {
    seen: FxHashSet<(Type<'a>, Type<'a>)>,
    depth: usize,
    /// Results of functions can go on without an end, as in `text().optional().optional()`.
    is_in_result: bool,
    /// How many properties of results were compared.
    compared_in_results: usize,
}

fn arguments_of(r#type: Type<'_>) -> &[Type<'_>] {
    if r#type.is_reference() {
        r#type.arguments()
    } else {
        &[]
    }
}

fn is_method(signature: Signature<'_>) -> bool {
    signature.declaration().is_some_and(|declaration| {
        matches!(
            declaration.kind(),
            K::MethodSignature | K::MethodDeclaration
        )
    })
}

fn is_inside(part: Node<'_>, whole: Node<'_>) -> bool {
    std::ptr::eq(part.file, whole.file)
        && whole.start() <= part.start()
        && part.end() <= whole.end()
}

/// Whether a type of a parameter depends on the call, or on the object that the method is of.
fn is_open(signature: Signature<'_>, position: usize) -> bool {
    let written = signature
        .parameters()
        .get(position)
        .or(signature.parameters().last())
        .and_then(|parameter| parameter.declarations().first())
        .and_then(|declaration| declaration.type_node());
    let own = signature.type_parameters();
    let Some(written) = written else {
        return !own.is_empty();
    };
    let is_own = |name: &str| {
        let mut names = own.iter().filter_map(|each| each.symbol());
        names.any(|symbol| symbol.name() == name)
    };
    written
        .walk(|_| true)
        .any(|node| node.is(K::ThisType) || node.is(K::Identifier) && is_own(node.text()))
}

/// Whether a function can be called without the parameter.
fn is_optional(parameter: Symbol<'_>) -> bool {
    is_rest(parameter)
        || parameter.declarations().first().is_some_and(|declaration| {
            declaration.is(K::Parameter)
                && (declaration.initializer().is_some() || declaration.question_token().is_some())
        })
}

impl<'a> Check<'_, 'a> {
    /// `const handler: Handler = { handle(dog: Dog) { ... } }`
    pub fn narrowed_methods(&self, value: Node<'a>, expected: Type<'a>) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        if is_function_value(value) && !has_written_parameter(value) {
            return;
        }
        if value.is(K::ArrayLiteralExpression) {
            // The other elements are values with an expected type of their own.
            for element in value.elements().iter() {
                if element.is(K::SpreadElement)
                    && let Some(each) = expected.number_index_type()
                {
                    self.report_narrowed(element, self.types.at(element), each);
                }
            }
            return;
        }
        self.report_narrowed(value, self.types.at(value), expected);
    }

    /// `class DogHandler implements Handler { handle(dog: Dog) { ... } }`
    pub fn narrowed_members(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        for (parent, narrowed) in self.declared_narrowed(node) {
            // The class can have a property with an object of another one.
            if narrowed.path.len() > 1 && self.is_reported_where_declared(&narrowed) {
                continue;
            }
            self.report_one(node, parent, &narrowed);
        }
    }

    fn declared_narrowed(&self, node: Node<'a>) -> Vec<(Node<'a>, Narrowed<'a>)> {
        if heritage(node).next().is_none() {
            return vec![];
        }
        self.methods.declared.get(node, || {
            let symbol = if node.is(K::ClassExpression) {
                self.types.at(node).symbol()
            } else {
                node.name()
                    .and_then(|name| self.types.program.symbol_at(name))
            };
            let Some(own) = symbol.map(Symbol::declared_type) else {
                return vec![];
            };
            heritage(node)
                .flat_map(|parent| {
                    let expected = self.types.at(parent);
                    let found = self.narrowed(own, expected).into_iter();
                    found.map(move |narrowed| (parent, narrowed))
                })
                .collect()
        })
    }

    /// Whether the class or interface of the object has the error already, or one that it extends.
    fn is_reported_where_declared(&self, narrowed: &Narrowed<'a>) -> bool {
        let Some(parameter) = narrowed.parameter else {
            return false;
        };
        let mut open: Vec<Symbol<'a>> = narrowed.object.symbol().into_iter().collect();
        let mut seen = FxHashSet::default();
        while let Some(symbol) = open.pop() {
            if !seen.insert(symbol) {
                continue;
            }
            for &node in symbol.declarations() {
                if !matches!(
                    node.kind(),
                    K::ClassDeclaration | K::ClassExpression | K::InterfaceDeclaration
                ) {
                    continue;
                }
                let found = self.declared_narrowed(node);
                if found
                    .iter()
                    .any(|(_, found)| found.parameter == Some(parameter))
                {
                    return true;
                }
                open.extend(heritage(node).filter_map(|parent| self.types.at(parent).symbol()));
            }
        }
        false
    }

    fn report_narrowed(&self, value: Node<'a>, from: Type<'a>, to: Type<'a>) {
        let is_object = value.is(K::ObjectLiteralExpression);
        // What such a function returns has an expected type of its own.
        let is_checked_inside = |function: Node<'a>| {
            let is_expected =
                is_function_value(function) || function.outer().is(K::ObjectLiteralExpression);
            is_expected && function.type_node().is_none() && is_inside(function, value)
        };
        let found = self.narrowed(from, to);
        // An assertion can also give a type that has nothing to do with this one.
        if found.is_empty() || !self.types.program.is_assignable(from, to) {
            return;
        }
        for narrowed in found {
            // `{ handler: dogHandler }`, where `dogHandler` has an expected type of its own.
            let is_in_part = is_object
                && narrowed.path.first().is_some_and(|expected| {
                    let name = expected.escaped_name();
                    let mut own = from.properties().iter();
                    let own = own.find(|own| own.escaped_name() == name);
                    let declarations = own.map(|own| own.declarations()).unwrap_or_default();
                    declarations.iter().any(|declaration| {
                        let is_here = declaration.outer() == value;
                        let part = match declaration.kind() {
                            K::PropertyAssignment => declaration.initializer().map(inside),
                            K::ShorthandPropertyAssignment => declaration.name(),
                            _ => None,
                        };
                        is_here && part.is_some_and(|part| !is_function_value(part))
                    })
                });
            if !is_in_part
                && !narrowed.returned_by.is_some_and(is_checked_inside)
                && !self.is_reported_where_declared(&narrowed)
            {
                self.report_one(value, value, &narrowed);
            }
        }
    }

    /// Reports it where the parameter is written, if that is in `node`, and else at `other`.
    fn report_one(&self, node: Node<'a>, other: Node<'a>, narrowed: &Narrowed<'a>) {
        let Narrowed {
            path,
            holder,
            expected,
            accepted,
            parameter,
            ..
        } = narrowed;
        let here = parameter.filter(|&parameter| is_inside(parameter, node));
        let place = here.unwrap_or(other);
        let is_known = self.problems.borrow().iter().any(|problem| {
            (problem.name, problem.start, problem.end) == (NAME, place.start(), place.end())
        });
        if is_known {
            return;
        }
        let (holder, expected, accepted) = (holder.text(), expected.text(), accepted.text());
        let says = match path.last() {
            Some(method) => format!("`{}` of `{holder}` can get", method.name()),
            None => "The function that is expected here can get".to_owned(),
        };
        let message = if here.is_some() {
            format!(
                "{says} a value of the type `{expected}`, but this only accepts `{accepted}`. TypeScript does not check that for methods. Accept `{expected}`, and check in code what it is."
            )
        } else {
            format!(
                "{says} a value of the type `{expected}`, but the one of this value only accepts `{accepted}`. TypeScript does not check that for methods."
            )
        };
        self.report(NAME, place, message);
    }

    fn narrowed(&self, from: Type<'a>, to: Type<'a>) -> Vec<Narrowed<'a>> {
        if from == to {
            return vec![];
        }
        self.methods.narrowed.get((from, to), || {
            self.narrowed_in(from, to, &[], &mut Search::default())
        })
    }

    fn narrowed_in(
        &self,
        from: Type<'a>,
        to: Type<'a>,
        path: &[Symbol<'a>],
        search: &mut Search<'a>,
    ) -> Vec<Narrowed<'a>> {
        const SIMPLE: u32 = ANYTHING | type_flags::PRIMITIVE | type_flags::NEVER;
        let (from, to) = (constrained(from), constrained(to));
        if search.depth > DEPTH
            || from == to
            || from.has_flags(SIMPLE)
            || to.has_flags(SIMPLE)
            || !search.seen.insert((from, to))
        {
            return vec![];
        }
        if from.is_union() {
            let parts = from.types().iter();
            return parts
                .flat_map(|&part| self.narrowed_in(part, to, path, search))
                .collect();
        }
        if to.is_union() {
            return self.narrowed_in_union(from, to, path, search);
        }
        let is_built_in = |r#type: Type<'a>| {
            r#type.symbol().is_some_and(|symbol| {
                // Not `Record` and the like, which have the properties of other types.
                symbol.has_flags(symbol_flags::CLASS | symbol_flags::INTERFACE)
                    && self.types.is_built_in(symbol)
            })
        };
        // The methods of `Array`, `Map` and others are the same for all of them. What they do with
        // a list of another type is what `no-unsafe-mutation` is about.
        if is_built_in(from) && is_built_in(to) {
            let (own, wide) = (arguments_of(from), arguments_of(to));
            // Such as an `Array` as an `Iterable`, which has more arguments.
            let count = if own.len() == wide.len() {
                own.len()
            } else {
                1
            };
            let pairs = own.iter().zip(wide).take(count);
            return pairs
                .flat_map(|(&own, &wide)| self.narrowed_in(own, wide, path, search))
                .collect();
        }
        search.depth += 1;
        let found = self.narrowed_in_object(from, to, path, search);
        search.depth -= 1;
        found
    }

    fn narrowed_in_object(
        &self,
        from: Type<'a>,
        to: Type<'a>,
        path: &[Symbol<'a>],
        search: &mut Search<'a>,
    ) -> Vec<Narrowed<'a>> {
        let mut found = self.narrowed_calls(from, to, path, search);
        // What a library says about its own types, or two of them about each other, is nothing that
        // the project can change. But it chose `Box<Dog>` and `Box<Animal>`.
        let is_chosen = from.is_reference() && from.target() == to.target();
        let is_of_library = |property: Symbol<'a>| {
            let place = property.declarations().first();
            place.is_some_and(|&place| self.is_of_library(place))
        };
        let own_properties: FxHashMap<&str, Symbol<'a>> = from
            .properties()
            .iter()
            .map(|own| (own.escaped_name(), *own))
            .collect();
        let mut pairs: Vec<(Symbol<'a>, Symbol<'a>)> = to
            .properties()
            .iter()
            .filter_map(|&property| Some((*own_properties.get(property.escaped_name())?, property)))
            .filter(|&(own, property)| {
                own != property
                    && !(self.types.is_built_in(own) && self.types.is_built_in(property))
                    && (is_chosen || !is_of_library(own) || !is_of_library(property))
            })
            .collect();
        if search.is_in_result {
            pairs.truncate(PROPERTIES_OF_RESULTS.saturating_sub(search.compared_in_results));
            search.compared_in_results += pairs.len();
        }
        for (own, property) in pairs {
            let path = [path, &[property]].concat();
            let inside = self.narrowed_in(own.r#type(), property.r#type(), &path, search);
            found.extend(inside.into_iter().map(|narrowed| {
                // The type of the method itself says less than that of its object.
                let is_own = narrowed.path.len() == path.len();
                Narrowed {
                    holder: if is_own { to } else { narrowed.holder },
                    object: if is_own { from } else { narrowed.object },
                    ..narrowed
                }
            }));
        }
        if let Some(each) = to.string_index_type() {
            let all: Vec<Type<'a>> = match from.string_index_type() {
                Some(own) => vec![own],
                None => {
                    // Those that have a type of their own there were compared with that.
                    let is_named = |own: &Symbol<'a>| {
                        let mut named = to.properties().iter();
                        named.any(|property| property.escaped_name() == own.escaped_name())
                    };
                    let own = from.properties().iter().filter(|own| !is_named(own));
                    own.map(|own| own.r#type()).collect()
                }
            };
            for own in all {
                found.extend(self.narrowed_in(own, each, path, search));
            }
        }
        found
    }

    /// It is enough if a value fits to one part of a union.
    fn narrowed_in_union(
        &self,
        from: Type<'a>,
        to: Type<'a>,
        path: &[Symbol<'a>],
        search: &mut Search<'a>,
    ) -> Vec<Narrowed<'a>> {
        let parts: Vec<Type<'a>> = to
            .members()
            .into_iter()
            .filter(|part| !part.has_flags(type_flags::PRIMITIVE))
            .collect();
        let is_only = parts.len() == 1;
        let mut first = None;
        for part in parts {
            if !is_only && !self.types.program.is_assignable(from, part) {
                continue;
            }
            let found = self.narrowed_in(from, part, path, search);
            if found.is_empty() {
                return vec![];
            }
            first = first.or(Some(found));
        }
        first.unwrap_or_default()
    }

    /// What a function accepts, and what the results of functions are.
    fn narrowed_calls(
        &self,
        from: Type<'a>,
        to: Type<'a>,
        path: &[Symbol<'a>],
        search: &mut Search<'a>,
    ) -> Vec<Narrowed<'a>> {
        let own = from.call_signatures();
        let mut found = vec![];
        for &wide in to.call_signatures() {
            let is_of_library =
                |place: Option<Node<'a>>| place.is_some_and(|place| self.is_of_library(place));
            let is_of_libraries = || {
                let own = own.first().and_then(|own| own.declaration());
                own != wide.declaration() && is_of_library(own) && is_of_library(wide.declaration())
            };
            if is_method(wide) && !is_of_libraries() {
                let mut wrong = None;
                let is_fine = own.iter().any(|&own_signature| {
                    let is_possible = own.len() == 1 || self.can_replace(own_signature, wide);
                    let narrowed = self.narrowed_parameter(own_signature, wide);
                    let is_fine = is_possible && narrowed.is_none();
                    if is_possible {
                        wrong = wrong.or(narrowed);
                    }
                    is_fine
                });
                if let Some((expected, accepted, parameter)) = wrong.filter(|_| !is_fine) {
                    found.push(Narrowed {
                        path: path.to_vec(),
                        holder: to,
                        object: from,
                        expected,
                        accepted,
                        parameter,
                        returned_by: None,
                    });
                }
            }
            // What a generic function returns depends on the call.
            if let [own] = own
                && !search.is_in_result
                && search.compared_in_results < PROPERTIES_OF_RESULTS
                && !(is_of_library(own.declaration()) && is_of_library(wide.declaration()))
                && own.type_parameters().is_empty()
                && wide.type_parameters().is_empty()
            {
                search.is_in_result = true;
                let returned =
                    self.narrowed_in(own.return_type(), wide.return_type(), path, search);
                search.is_in_result = false;
                found.extend(returned.into_iter().map(|narrowed| Narrowed {
                    returned_by: own.declaration(),
                    ..narrowed
                }));
            }
        }
        found
    }

    /// Whether one of several ways to call a function can be the one for `wide`.
    fn can_replace(&self, own: Signature<'a>, wide: Signature<'a>) -> bool {
        let needed = own.parameters().iter().filter(|&&each| !is_optional(each));
        let result = wide.return_type();
        needed.count() <= wide.parameters().len()
            && (result.has_flags(type_flags::VOID)
                || self.types.program.is_assignable(own.return_type(), result))
    }

    /// The first parameter that accepts less: what it gets, what it accepts, and where it is.
    fn narrowed_parameter(
        &self,
        own: Signature<'a>,
        wide: Signature<'a>,
    ) -> Option<(Type<'a>, Type<'a>, Option<Node<'a>>)> {
        let (mut accepted, mut expected) = (Parameters::new(own), Parameters::new(wide));
        for position in 0..own.parameters().len().max(wide.parameters().len()) {
            let (accepted, expected) = (accepted.next()?, expected.next()?);
            if accepted == expected
                || expected.is_any()
                || is_open(own, position)
                || is_open(wide, position)
            {
                continue;
            }
            let parameter = own
                .parameters()
                .get(position)
                .or(own.parameters().last())
                .copied();
            let may_be_missing = parameter.is_some_and(is_optional);
            let is_assignable = |each| self.is_usable(each, accepted, &mut vec![]);
            let is_fine = is_assignable(expected)
                || may_be_missing
                    && expected.is_union()
                    && expected
                        .types()
                        .iter()
                        .all(|&part| part.has_flags(type_flags::UNDEFINED) || is_assignable(part));
            if !is_fine {
                let written = parameter
                    .and_then(|parameter| parameter.declarations().first().copied())
                    .filter(|declaration| declaration.is(K::Parameter));
                return Some((expected, accepted, written));
            }
        }
        None
    }

    pub fn is_of_library(&self, place: Node<'a>) -> bool {
        let metadata = self.types.program.metadata(place.file);
        metadata.is_default_library || metadata.is_from_external_library
    }

    /// Whether a value of one type works as the other. TypeScript says no to some that do: it takes
    /// an `Observer<Animal>` for an `Observer<Dog>` only where it does not check that. But
    /// who gives it dogs can give them to one that accepts all animals.
    fn is_usable(
        &self,
        from: Type<'a>,
        to: Type<'a>,
        active: &mut Vec<(Type<'a>, Type<'a>)>,
    ) -> bool {
        if from == to || active.contains(&(from, to)) || self.types.program.is_assignable(from, to)
        {
            return true;
        }
        const SIMPLE: u32 = ANYTHING | type_flags::PRIMITIVE | type_flags::NEVER;
        let from = constrained(from);
        if from.has_flags(SIMPLE) || to.has_flags(SIMPLE | type_flags::INSTANTIABLE) {
            return false;
        }
        // What is deeper inside is not compared.
        if active.len() >= DEPTH {
            return true;
        }
        active.push((from, to));
        let is_usable = if from.is_union() {
            let mut parts = from.types().iter();
            parts.all(|&part| self.is_usable(part, to, active))
        } else if to.is_union() {
            let mut parts = to.types().iter();
            parts.any(|&part| self.is_usable(from, part, active))
        } else {
            self.is_usable_object(from, to, active)
        };
        active.pop();
        is_usable
    }

    fn is_usable_object(
        &self,
        from: Type<'a>,
        to: Type<'a>,
        active: &mut Vec<(Type<'a>, Type<'a>)>,
    ) -> bool {
        // Each has many methods, and what they give is what is in them.
        const COLLECTIONS: [&str; 8] = [
            "Array",
            "Map",
            "Promise",
            "PromiseLike",
            "ReadonlyArray",
            "ReadonlyMap",
            "ReadonlySet",
            "Set",
        ];
        if from.is_reference() && self.types.is_built_in_named(to, &COLLECTIONS) {
            return from.target() == to.target()
                && from
                    .arguments()
                    .iter()
                    .zip(to.arguments())
                    .all(|(&from, &to)| self.is_usable(from, to, active));
        }
        for infos in [Type::string_index_type, Type::number_index_type] {
            let Some(wide) = infos(to) else { continue };
            if !infos(from).is_some_and(|own| self.is_usable(own, wide, active)) {
                return false;
            }
        }
        let own = from.call_signatures();
        for &wide in to.call_signatures() {
            if !own
                .iter()
                .any(|&own| self.is_usable_call(own, wide, active))
            {
                return false;
            }
        }
        to.properties().iter().all(|&property| {
            let name = property.escaped_name();
            let mut own = from.properties().iter();
            match own.find(|own| own.escaped_name() == name) {
                Some(&own) => {
                    own == property || self.is_usable(own.r#type(), property.r#type(), active)
                }
                None => property.has_flags(symbol_flags::OPTIONAL),
            }
        })
    }

    fn is_usable_call(
        &self,
        own: Signature<'a>,
        wide: Signature<'a>,
        active: &mut Vec<(Type<'a>, Type<'a>)>,
    ) -> bool {
        let needed = own.parameters().iter().filter(|&&each| !is_optional(each));
        if needed.count() > wide.parameters().len() {
            return false;
        }
        let (mut accepted, mut expected) = (Parameters::new(own), Parameters::new(wide));
        for position in 0..own.parameters().len() {
            let (Some(accepted), Some(expected)) = (accepted.next(), expected.next()) else {
                break;
            };
            if !is_open(own, position)
                && !is_open(wide, position)
                && !self.is_usable(expected, accepted, active)
            {
                return false;
            }
        }
        let result = wide.return_type();
        let is_open = !own.type_parameters().is_empty() || !wide.type_parameters().is_empty();
        is_open
            || result.has_flags(type_flags::VOID)
            || self.is_usable(own.return_type(), result, active)
    }
}
