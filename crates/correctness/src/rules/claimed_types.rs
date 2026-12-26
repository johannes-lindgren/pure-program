//! Types that a call claims for what a library function returns: `get<User>("/user")`, where
//! `get<T>(url: string): Promise<T>`.
//!
//! Types are gone when the program runs, so such a function cannot know what `T` is. Calls with
//! two types are the same call, and what it returns would have to be both. So its type is only
//! true if it returns nothing at all, as if `T` were `never`. If it gets something that can have a
//! `T`, such as a schema, or if it can return something without one, such as an empty list, its
//! type can be true. Those are not reported.
//!
//! In the code of the project, the function itself is what gets an error.

use std::rc::Rc;

use pure_typescript::{
    Memory, Node, Signature, Symbol, SyntaxKind as K, Type, element_flags, modifier_flags,
    object_flags, symbol_flags, type_flags,
};

use crate::Errors;
use crate::check::Check;
use crate::syntax::{is_this_parameter, shown};
use crate::types::ANYTHING;

const NAME: &str = "no-unsafe-type-argument";

/// How deep to look into what a function returns.
const DEPTH: usize = 4;

/// For each function, all values of a chosen type that its result always has.
pub type KnownClaims<'a> = Memory<Signature<'a>, Rc<Vec<Claim<'a>>>>;

/// A step from what a function returns to something inside of it.
#[derive(Clone, PartialEq, Eq)]
enum Step {
    Awaited,
    Property(String),
    Element(usize),
    /// From a type parameter to its default, as in `<T, R = Response<T>>`.
    Default(usize),
}

/// A value of the type of a type parameter, which is there whenever the function returns.
#[derive(Clone)]
pub struct Claim<'a> {
    /// The position of the type parameter.
    parameter: usize,
    path: Vec<Step>,
    /// In `T | S`, the function also must be unable to have an `S`.
    others: Vec<usize>,
    /// In `R extends None ? Response<T> : R`, a `Response` after so many steps is not an `R`.
    not: Vec<(usize, Type<'a>)>,
    /// In `Store<S> & T`, a value of the whole type is also a `Store`, and nobody claims that part.
    beside: Vec<Type<'a>>,
    /// Whether the function can also return something else, depending on the other types that it
    /// is called with. Then this is only claimed where the call has exactly the chosen type.
    has_alternative: bool,
}

/// The type parameters of the function that is called.
#[derive(Clone)]
struct Own<'a> {
    symbols: Vec<Option<Symbol<'a>>>,
    /// The type parameters of type aliases, and what they stand for.
    aliased: Vec<(Symbol<'a>, Type<'a>)>,
}

impl<'a> Own<'a> {
    fn new(signature: Signature<'a>) -> Self {
        let own = signature.type_parameters().iter();
        Self {
            symbols: own.map(|parameter| parameter.symbol()).collect(),
            aliased: vec![],
        }
    }

    /// Types are made anew for a method of `Box<string>`, but the symbols are the same.
    fn position(&self, r#type: Type<'a>) -> Option<usize> {
        let symbol = r#type.symbol().filter(|_| r#type.is_type_parameter())?;
        self.symbols.iter().position(|&own| own == Some(symbol))
    }

    fn behind_alias(&self, r#type: Type<'a>) -> Option<Type<'a>> {
        let symbol = r#type.symbol().filter(|_| r#type.is_type_parameter())?;
        let mut aliased = self.aliased.iter();
        aliased
            .find(|(own, _)| *own == symbol)
            .map(|&(_, behind)| behind)
    }

    fn declaration(&self, position: usize) -> Option<Node<'a>> {
        let declarations = (*self.symbols.get(position)?)?.declarations();
        let mut declarations = declarations.iter().copied();
        declarations.find(|declaration| declaration.is(K::TypeParameter))
    }

    /// Whether a type depends on one of the type parameters for which `is_meant` holds.
    /// `true` if that is not known.
    fn is_in(&self, r#type: Type<'a>, is_meant: &dyn Fn(usize) -> bool, depth: usize) -> bool {
        if let Some(position) = self.position(r#type) {
            return is_meant(position);
        }
        if let Some(behind) = self.behind_alias(r#type) {
            return depth > DEPTH || self.is_in(behind, is_meant, depth + 1);
        }
        let any_in = |types: &[Type<'a>]| {
            types
                .iter()
                .any(|&part| self.is_in(part, is_meant, depth + 1))
        };
        if r#type.has_flags(ANYTHING | type_flags::PRIMITIVE | type_flags::NEVER) {
            return false;
        }
        if depth > DEPTH {
            return true;
        }
        if !r#type.alias_arguments().is_empty() {
            return any_in(r#type.alias_arguments());
        }
        if r#type.is_type_parameter() {
            return false;
        }
        if r#type.is_union_or_intersection() {
            return any_in(r#type.types());
        }
        if !r#type.has_flags(type_flags::OBJECT) {
            return true;
        }
        if r#type.is_reference() || r#type.is_tuple() {
            return any_in(r#type.arguments());
        }
        if !r#type.has_object_flags(object_flags::ANONYMOUS) {
            return r#type.has_object_flags(object_flags::MAPPED);
        }
        let mut calls = r#type.call_signatures().iter();
        let mut properties = r#type.properties().iter();
        calls.any(|call| any_in(&[call.return_type()]) || self.is_in_parameters(*call, is_meant))
            || properties.any(|property| any_in(&[property.r#type()]))
    }

    fn is_in_parameters(&self, call: Signature<'a>, is_meant: &dyn Fn(usize) -> bool) -> bool {
        let mut parameters = call.parameters().iter();
        parameters.any(|parameter| self.is_in(parameter.r#type(), is_meant, 1))
    }
}

/// What the callback of `then` gets.
fn resolved(r#type: Type<'_>) -> Option<Type<'_>> {
    let then = r#type.property("then")?.r#type();
    let callback = then.call_signatures().first()?.parameters().first()?;
    let members = callback.r#type().members();
    let mut calls = members.iter().flat_map(|part| part.call_signatures());
    Some(calls.next()?.parameters().first()?.r#type())
}

/// Whether a type has type parameters of the class or interface around the function.
fn depends_on_object<'a>(own: &Own<'a>, r#type: Type<'a>, depth: usize) -> bool {
    let is_inside = |&part: &Type<'a>| depth < DEPTH && depends_on_object(own, part, depth + 1);
    r#type.is_type_parameter() && own.position(r#type).is_none()
        || r#type.types().iter().any(is_inside)
        || r#type.is_reference() && r#type.arguments().iter().any(is_inside)
}

/// Whether a type is made of the same class, interface or alias as the one that is not meant here.
fn is_same_kind_as_any<'a>(r#type: Type<'a>, position: usize, not: &[(usize, Type<'a>)]) -> bool {
    let r#type = r#type.non_nullable();
    not.iter()
        .filter(|(place, _)| *place == position)
        .any(|(_, other)| is_same_kind(r#type, *other))
}

fn is_same_kind<'a>(r#type: Type<'a>, other: Type<'a>) -> bool {
    other.is_reference() && r#type.target() == other.target()
        || other.alias_symbol().is_some() && r#type.alias_symbol() == other.alias_symbol()
}

fn has_same_properties<'a>(r#type: Type<'a>, other: Type<'a>) -> bool {
    let names = |r#type: Type<'a>| {
        let properties = r#type.properties().iter();
        let mut names: Vec<_> = properties.map(|property| property.name()).collect();
        names.sort_unstable();
        names
    };
    let own = names(r#type);
    !own.is_empty() && own == names(other)
}

/// Some libraries have properties that are not there, and only keep a type: `_output: T`.
fn is_real(property: Symbol<'_>) -> bool {
    let is_hidden = property.declarations().iter().any(|declaration| {
        declaration.modifier_flags() & (modifier_flags::PRIVATE | modifier_flags::PROTECTED) != 0
    });
    !property.has_flags(symbol_flags::OPTIONAL | symbol_flags::METHOD)
        && !property.name().starts_with(['_', '$', '~', '#'])
        && !property.escaped_name().starts_with("__")
        && !is_hidden
}

/// Whether someone who has a value of the written type can get a value of the type `name` from it.
///
/// `is_given` is false for what a callback gets: there, the function has to have the value.
fn can_give(node: Node<'_>, name: &str, is_given: bool) -> bool {
    match node.kind() {
        K::Identifier => is_given && node.text() == name,
        // Each has only names, and no values.
        K::TypeQuery => false,
        K::TypeOperator if node.code().starts_with("keyof") => false,
        K::FunctionType
        | K::ConstructorType
        | K::MethodSignature
        | K::CallSignature
        | K::ConstructSignature => {
            let mut parameters = node.parameters().iter().filter_map(Node::type_node);
            parameters.any(|parameter| can_give(parameter, name, !is_given))
                || node
                    .type_node()
                    .is_some_and(|result| can_give(result, name, is_given))
        }
        // What a `Subscriber<T>` does with its `T` is not known here.
        K::TypeReference => {
            let is_itself = node.type_name().is(K::Identifier) && node.type_name().text() == name;
            let mut arguments = node.type_arguments().iter();
            is_itself && is_given
                || arguments.any(|part| can_give(part, name, true) || can_give(part, name, false))
        }
        _ => node.children().any(|part| can_give(part, name, is_given)),
    }
}

fn is_ancestor(outer: Node<'_>, node: Node<'_>) -> bool {
    node.ancestors().any(|each| each == outer)
}

/// How a function is called.
struct Call<'a> {
    node: Node<'a>,
    signature: Signature<'a>,
    own: Own<'a>,
    /// How many arguments there are for certain, and whether there can be more.
    count: usize,
    has_spread: bool,
}

impl<'a> Call<'a> {
    fn new(node: Node<'a>, signature: Signature<'a>) -> Self {
        let (count, has_spread) = if node.is(K::TaggedTemplateExpression) {
            let template = node.template();
            let spans = if template.is(K::TemplateExpression) {
                template.template_spans().len()
            } else {
                0
            };
            (spans + 1, false)
        } else {
            let mut arguments = node.arguments().iter();
            let spread = arguments.position(|argument| argument.is(K::SpreadElement));
            (spread.unwrap_or(node.arguments().len()), spread.is_some())
        };
        Self {
            node,
            signature,
            own: Own::new(signature),
            count,
            has_spread,
        }
    }

    /// Whether the function gets something that a value of this type can come from.
    fn is_given(&self, position: usize) -> bool {
        let (Some(function), Some(own)) =
            (self.signature.declaration(), self.own.declaration(position))
        else {
            return true;
        };
        // A class without a constructor has that of its parent, where the types have other names.
        let Some(name) = own
            .name()
            .filter(|_| is_ancestor(own.outer(), function))
            .map(Node::text)
        else {
            return self.count > 0 || self.has_spread;
        };
        let mut names = vec![name];
        // `<T, S extends Schema<T>>(schema: S)`
        for other in 0..self.own.symbols.len() {
            if let Some(declaration) = self.own.declaration(other).filter(|&other| other != own)
                && let (Some(other), Some(constraint)) =
                    (declaration.name(), declaration.constraint())
                && can_give(constraint, name, true)
            {
                names.push(other.text());
            }
        }
        let mut next = 0;
        function.parameters().iter().any(|parameter| {
            let is_passed = is_this_parameter(parameter) || {
                let place = next;
                next += 1;
                place < self.count || self.has_spread
            };
            is_passed
                && parameter
                    .type_node()
                    .is_none_or(|written| names.iter().any(|name| can_give(written, name, true)))
        })
    }
}

impl<'a> Check<'_, 'a> {
    /// `get<User>("/user")` and `const user: User = get("/user")`
    pub fn claimed_type(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one(NAME) }) {
            return;
        }
        let callee = if node.is(K::TaggedTemplateExpression) {
            node.tag()
        } else {
            node.expression()
        };
        let is_new = node.is(K::NewExpression);
        let callee = self.types.at(callee);
        if callee.has_flags(ANYTHING) {
            return;
        }
        let signatures: Vec<Signature<'a>> = callee
            .members()
            .into_iter()
            .flat_map(|part| {
                if is_new {
                    part.construct_signatures()
                } else {
                    part.call_signatures()
                }
            })
            .copied()
            .collect();
        let is_suspicious = |signature: Signature<'a>| {
            !signature.type_parameters().is_empty()
                && signature
                    .declaration()
                    .is_some_and(|declaration| self.is_of_library(declaration))
                && !self.claims_of(signature).is_empty()
        };
        if !signatures.iter().any(|&signature| is_suspicious(signature)) {
            return;
        }
        let signature = if let [only] = signatures[..] {
            only
        } else {
            let used = self.types.program.resolved_signature(node).declaration();
            let mut same = signatures.into_iter();
            match same.find(|signature| used.is_some() && signature.declaration() == used) {
                Some(found) if is_suspicious(found) => found,
                _ => return,
            }
        };
        let call = Call::new(node, signature);
        for claim in self.claims_of(signature).iter() {
            if self.report_claim(&call, claim) {
                return;
            }
        }
    }

    fn report_claim(&self, call: &Call<'a>, claim: &Claim<'a>) -> bool {
        let written = call.node.type_arguments();
        let Some((place, claimed)) = self.claimed(call, claim) else {
            return false;
        };
        let is_fine = claimed.has_flags(ANYTHING | type_flags::VOID)
            || self.is_said_by_library(&call.own, claim.parameter, claimed)
            || call.is_given(claim.parameter)
            || claim.others.iter().any(|&other| call.is_given(other));
        if is_fine {
            return false;
        }
        let function = if call.node.is(K::TaggedTemplateExpression) {
            call.node.tag()
        } else {
            call.node.expression()
        };
        let (function, claimed) = (shown(function), claimed.text());
        let message = if written.is_empty() {
            format!(
                "Nothing checks that this gives a value of the type `{claimed}`. {function} says that it returns whatever type is expected here, but it cannot know which one that is. Choose `unknown` as its type argument, and check the result in code."
            )
        } else {
            format!(
                "Nothing checks that this gives a value of the type `{claimed}`. {function} says that it returns whatever type you choose, but it cannot know which one that is. Use `unknown`, and check the result in code."
            )
        };
        // A content mapper can put a type that somebody wrote into a call of its own.
        let mapped = self.file.written.as_ref();
        if mapped.is_none_or(|mapped| mapped.is_written(call.node)) {
            self.report_range(NAME, place.start(), place.end(), message);
        }
        true
    }

    /// The type that the call has at the place of a claim, and what in the code says so.
    fn claimed(&self, call: &Call<'a>, claim: &Claim<'a>) -> Option<(Node<'a>, Type<'a>)> {
        let written = call.node.type_arguments();
        let chosen = written.get(claim.parameter);
        // `Response<User>` in `get<unknown, Response<User>>`
        let mut around = None;
        let mut claimed = self.types.at(call.node);
        for (position, step) in claim.path.iter().enumerate() {
            if is_same_kind_as_any(claimed, position, &claim.not) {
                return None;
            }
            let current = claimed.non_nullable();
            claimed = match step {
                Step::Awaited => resolved(current)?,
                Step::Property(name) => current.property(name)?.r#type(),
                Step::Element(position) => *current
                    .arguments()
                    .get(*position)
                    .filter(|_| current.is_tuple())?,
                Step::Default(position) => {
                    around = around.or(written.get(*position));
                    claimed
                }
            };
        }
        if is_same_kind_as_any(claimed, claim.path.len(), &claim.not) {
            return None;
        }
        let chosen = chosen.map(|argument| self.types.at(argument));
        if claim.has_alternative && chosen != Some(claimed) {
            return None;
        }
        let is_chosen = !written.is_empty() && around.is_none();
        if !is_chosen && !claim.beside.is_empty() {
            let own = self.not_beside(&call.own, claimed, &claim.beside);
            let mut own = own.into_iter();
            if own.all(|part| self.is_said_by_library(&call.own, claim.parameter, part)) {
                return None;
            }
        }
        // Nothing is inferred if some type arguments are written.
        let place = if written.is_empty() {
            call.node
        } else if around.is_some() {
            around?
        } else {
            claimed = chosen?;
            written.get(claim.parameter)?
        };
        // With `R = Response<T>`, a `Response<User>` claims a `User` and not a `Response`.
        let default = call.own.declaration(claim.parameter)?.default_type();
        let default = default.map(|default| self.types.at(default));
        // In a `Repository<Entity>`, a default of `Entity` is another type for each object, so
        // this can be the default.
        if written.is_empty()
            && default.is_some_and(|default| depends_on_object(&call.own, default, 0))
        {
            return None;
        }
        if let Some(default) = default
            && call.own.is_in(default, &|_| true, 0)
        {
            let is_known = default.is_reference() || default.alias_symbol().is_some();
            let is_same = if default.is_reference() {
                claimed.target() == default.target()
            } else {
                claimed.alias_symbol() == default.alias_symbol()
            };
            if !is_known || is_same {
                return None;
            }
        }
        Some((place, claimed))
    }

    /// The parts of an intersection that are left without those that the function always gives.
    /// In `Store<number> & { extra: string }` for `Store<S> & T`, that is `{ extra: string }`.
    fn not_beside(&self, own: &Own<'a>, whole: Type<'a>, beside: &[Type<'a>]) -> Vec<Type<'a>> {
        let mut left = if whole.is_intersection() {
            whole.types().to_vec()
        } else {
            vec![whole]
        };
        let is_assignable =
            |from: Type<'a>, to: Type<'a>| self.types.program.is_assignable(from, to);
        for &given in beside {
            let is_given = |part: &Type<'a>| {
                is_same_kind(*part, given)
                    || is_assignable(given, *part)
                    // In `{ value: S } & T`, it is another type for each `S`.
                    || own.is_in(given, &|_| true, 0) && has_same_properties(*part, given)
            };
            let parts: Vec<_> = left.iter().copied().filter(is_given).collect();
            // Of `{ value: string } & { value: "a" }`, the function gives the first.
            let is_widest =
                |part: &&Type<'a>| parts.iter().all(|&other| is_assignable(other, **part));
            if let Some(&found) = parts.iter().find(is_widest).or(parts.first()) {
                left.retain(|&part| part != found && !is_assignable(found, part));
            }
        }
        left
    }

    /// Whether the default of a type parameter, or what it extends, says as much already.
    fn is_said_by_library(&self, own: &Own<'a>, position: usize, claimed: Type<'a>) -> bool {
        let Some(declaration) = own.declaration(position) else {
            return true;
        };
        let said = [declaration.default_type(), declaration.constraint()];
        said.into_iter().flatten().any(|node| {
            let said = self.types.at(node);
            !said.is_any() && self.types.program.is_assignable(said, claimed)
        })
    }

    fn claims_of(&self, signature: Signature<'a>) -> Rc<Vec<Claim<'a>>> {
        self.claims.get(signature, || {
            let own = Own::new(signature);
            Rc::new(self.claims_in(&own, signature.return_type(), &[]))
        })
    }

    fn claims_in(&self, own: &Own<'a>, r#type: Type<'a>, path: &[Step]) -> Vec<Claim<'a>> {
        let after = |step: Step| [path, &[step]].concat();
        if let Some(parameter) = own.position(r#type) {
            let mut claims = vec![Claim {
                parameter,
                path: path.to_vec(),
                others: vec![],
                not: vec![],
                beside: vec![],
                has_alternative: false,
            }];
            let is_new = !path.contains(&Step::Default(parameter));
            let default = own
                .declaration(parameter)
                .and_then(Node::default_type)
                .filter(|_| is_new);
            if let Some(default) = default {
                let default = self.types.at(default);
                claims.extend(self.claims_in(own, default, &after(Step::Default(parameter))));
            }
            return claims;
        }
        if path.len() > DEPTH || !own.is_in(r#type, &|_| true, 0) {
            return vec![];
        }
        if let Some(behind) = own.behind_alias(r#type) {
            return self.claims_in(own, behind, path);
        }
        // `Awaited<T>` of a type parameter has no parts to look at.
        if let ([inside], Some(alias)) = (r#type.alias_arguments(), r#type.alias_symbol())
            && alias.name() == "Awaited"
            && self.types.is_built_in(alias)
        {
            return self.claims_in(own, *inside, path);
        }
        if r#type.has_flags(type_flags::CONDITIONAL) {
            return self.claims_in_conditional(own, r#type, path);
        }
        if r#type.is_union() {
            let mut parts = r#type
                .types()
                .iter()
                .map(|&part| self.claims_in(own, part, path));
            let mut claims = parts.next().unwrap_or_default();
            for others in parts {
                // Such as `null`, which is always possible.
                if others.is_empty() {
                    return vec![];
                }
                for claim in &mut claims {
                    claim
                        .others
                        .extend(others.iter().map(|other| other.parameter));
                }
            }
            return claims;
        }
        if r#type.is_intersection() {
            let parts = r#type.types();
            let claims_of = |(position, &part)| {
                let mut claims = self.claims_in(own, part, path);
                for claim in &mut claims {
                    // Not for something further inside, such as a property.
                    let mut inside = claim.path[path.len()..].iter();
                    if inside.all(|step| matches!(step, Step::Default(_))) {
                        let others = parts.iter().enumerate();
                        let others = others.filter(|(other, _)| *other != position);
                        claim.beside.extend(others.map(|(_, &other)| other));
                    }
                }
                claims
            };
            return parts.iter().enumerate().flat_map(claims_of).collect();
        }
        if r#type.is_tuple() {
            let parts = r#type.arguments().iter().zip(r#type.element_flags());
            return parts
                .enumerate()
                .filter(|(_, (_, flags))| **flags & element_flags::REQUIRED != 0)
                .flat_map(|(position, (&part, _))| {
                    self.claims_in(own, part, &after(Step::Element(position)))
                })
                .collect();
        }
        if !r#type.has_flags(type_flags::OBJECT)
            || r#type.has_object_flags(object_flags::MAPPED)
            || r#type.is_array()
        {
            return vec![];
        }
        if let Some(inside) = resolved(r#type) {
            return self.claims_in(own, inside, &after(Step::Awaited));
        }
        self.claims_in_properties(own, r#type, path)
    }

    /// `R extends None ? Response<T> : R`, if it has a name.
    fn claims_in_conditional(
        &self,
        own: &Own<'a>,
        r#type: Type<'a>,
        path: &[Step],
    ) -> Vec<Claim<'a>> {
        let conditional = || {
            let mut declarations = r#type.alias_symbol()?.declarations().iter().copied();
            let alias = declarations.find(|each| each.is(K::TypeAliasDeclaration))?;
            let written = alias.type_node()?;
            written.is(K::ConditionalType).then_some((alias, written))
        };
        let Some((alias, conditional)) = conditional() else {
            return vec![];
        };
        let mut own = own.clone();
        for (parameter, &behind) in alias.type_parameters().iter().zip(r#type.alias_arguments()) {
            let symbol = parameter
                .name()
                .and_then(|name| self.types.program.symbol_at(name));
            match symbol {
                Some(symbol) if own.aliased.iter().all(|(known, _)| *known != symbol) => {
                    own.aliased.push((symbol, behind));
                }
                // An alias inside of itself.
                _ => return vec![],
            }
        }
        let parts: Vec<Type<'a>> = conditional
            .children()
            .map(|part| self.types.at(part))
            .collect();
        let &[tested, _, first, second] = parts.as_slice() else {
            return vec![];
        };
        let in_branch = |branch: Type<'a>, other: Type<'a>| {
            let mut claims = self.claims_in(&own, branch, path);
            let has_alternative =
                !other.has_flags(type_flags::NEVER) && self.claims_in(&own, other, path).is_empty();
            if has_alternative {
                // What it is can depend on the chosen type itself.
                claims
                    .retain(|claim| !own.is_in(tested, &|position| position == claim.parameter, 0));
            }
            for claim in &mut claims {
                claim.has_alternative |= has_alternative;
                claim.not.push((path.len(), other));
            }
            claims
        };
        [in_branch(first, second), in_branch(second, first)].concat()
    }

    fn claims_in_properties(
        &self,
        own: &Own<'a>,
        r#type: Type<'a>,
        path: &[Step],
    ) -> Vec<Claim<'a>> {
        let properties = r#type.properties();
        let mut claims: Vec<Claim<'a>> = properties
            .iter()
            .filter(|&&property| is_real(property))
            .filter(|property| property.r#type().call_signatures().is_empty())
            .flat_map(|property| {
                let step = Step::Property(property.name().to_owned());
                self.claims_in(own, property.r#type(), &[path, &[step]].concat())
            })
            .collect();
        // `Promise.withResolvers<User>()` gives a promise, and a function that gets its value.
        claims.retain(|claim| {
            !properties.iter().any(|property| {
                let mut calls = property.r#type().call_signatures().iter();
                calls.any(|&call| {
                    own.is_in_parameters(call, &|position| position == claim.parameter)
                })
            })
        });
        claims
    }
}
