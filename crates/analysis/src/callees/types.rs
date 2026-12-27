//! What the types tell about functions.

use indexmap::IndexMap;
use pure_typescript::{Node, Signature, SignatureKind, SyntaxKind as K, Type, type_flags};
use rustc_hash::FxBuildHasher;

use super::{Environment, extended_by};
use crate::context::Context;
use crate::syntax::{is_class_like, is_const, is_function_literal, is_javascript, unwrap};

/// The functions that a type can belong to, without the same one twice.
#[derive(PartialEq, Eq, Hash)]
enum Declared<'a> {
    Name(Box<str>),
    Itself(Option<Node<'a>>),
}

impl<'a> Context<'a> {
    /// Whether its type tells that there are functions inside. For `unknown`, that would only be a guess.
    pub fn is_object_of_functions(self, expression: Node<'a>) -> bool {
        self.holds_functions(self.type_at(expression), false)
    }

    /// Whether a value of this type can have functions inside, such as an object of
    /// callbacks. Methods do not count, except in an object literal.
    pub fn holds_functions(self, r#type: Type<'a>, if_unknown: bool) -> bool {
        let known = &self.data().callees.function_holders;
        known.get((r#type, if_unknown), || {
            self.holds_functions_after(r#type, if_unknown, &[])
        })
    }

    fn holds_functions_after(self, r#type: Type<'a>, if_unknown: bool, seen: &[Type<'a>]) -> bool {
        const UNKNOWN: u32 = type_flags::ANY | type_flags::UNKNOWN | type_flags::TYPE_PARAMETER;
        if r#type.has_flags(UNKNOWN) || self.tells_nothing(r#type) {
            return if_unknown;
        }
        if r#type.is_union_or_intersection() {
            return r#type
                .types()
                .iter()
                .any(|&part| self.holds_functions_after(part, if_unknown, seen));
        }
        if !r#type.has_flags(type_flags::OBJECT | type_flags::INSTANTIABLE)
            || seen.contains(&r#type)
        {
            return false;
        }
        // Assume the worst of types that keep growing.
        if seen.len() > 5 {
            return if_unknown;
        }
        let seen = [seen, &[r#type]].concat();
        let is_held = |part: Type<'a>| {
            self.is_function_type(part) || self.holds_functions_after(part, if_unknown, &seen)
        };
        if r#type.is_array() || r#type.is_tuple() {
            return r#type.arguments().iter().any(|&part| is_held(part));
        }
        if self.is_function_type(r#type) {
            return false;
        }
        let is_method = |declaration: &Node<'a>| {
            declaration.is(K::MethodSignature)
                || (declaration.is(K::MethodDeclaration)
                    && !declaration.outer().is(K::ObjectLiteralExpression))
        };
        r#type.index_infos().iter().any(|info| is_held(info.value))
            || r#type.properties().iter().any(|property| {
                let declarations = property.declarations();
                let is_only_method = !declarations.is_empty() && declarations.iter().all(is_method);
                !is_only_method && is_held(property.r#type())
            })
    }

    /// Whether it is `object`, `{}` or `Object`, which fit any object.
    fn tells_nothing(self, r#type: Type<'a>) -> bool {
        if r#type.has_flags(type_flags::NON_PRIMITIVE) {
            return true;
        }
        let written = || r#type.symbol().map(|symbol| symbol.name().to_string());
        r#type.has_flags(type_flags::OBJECT)
            && match written().as_deref() {
                Some("Object") => true,
                // Not that of the literal `{}`, which is named `__object`.
                Some("__type") => {
                    r#type.properties().is_empty()
                        && r#type.index_infos().is_empty()
                        && !self.is_function_type(r#type)
                        && r#type.construct_signatures().is_empty()
                }
                _ => false,
            }
    }

    /// The functions that a type belongs to. For `flag ? Box : Object`, TypeScript only
    /// tells about the one that it happens to have first.
    pub fn declarations_of(self, r#type: Type<'a>, kind: SignatureKind) -> Vec<Option<Node<'a>>> {
        self.declarations_with(r#type, kind, None)
    }

    /// `resolved` is the overload that a call uses.
    fn declarations_with(
        self,
        r#type: Type<'a>,
        kind: SignatureKind,
        resolved: Option<Signature<'a>>,
    ) -> Vec<Option<Node<'a>>> {
        let whole = if r#type.has_flags(type_flags::INSTANTIABLE) {
            r#type.constraint().unwrap_or(r#type)
        } else {
            r#type
        };
        if !whole.is_union() {
            // `class Q extends (flag ? Box : Object) {}`, which runs the constructor of either one.
            let base = (kind == SignatureKind::Construct)
                .then_some(whole)
                .and_then(|whole| whole.symbol()?.value_declaration())
                .filter(|&made| {
                    is_class_like(made)
                        && !made
                            .members()
                            .iter()
                            .any(|member| member.is(K::Constructor))
                })
                .and_then(extended_by);
            if let Some(base) = base {
                let inherited = self.declarations_of(self.type_at(base), kind);
                if inherited.len() > 1 {
                    return inherited;
                }
            }
            let signature = resolved.or_else(|| r#type.signatures(kind).first().copied());
            return vec![self.declaration_of(signature)];
        }
        let resolved_declaration = resolved.and_then(Signature::declaration);
        let mut found: IndexMap<Declared<'a>, Option<Node<'a>>, FxBuildHasher> =
            IndexMap::default();
        for part in whole.types() {
            if part.has_flags(type_flags::UNDEFINED | type_flags::NULL) {
                continue;
            }
            let signatures = part.signatures(kind);
            if signatures.is_empty() {
                return vec![None];
            }
            let is_resolved = |signature: &&Signature<'a>| {
                let declaration = signature.declaration();
                declaration.is_some() && declaration == resolved_declaration
            };
            let own: Vec<_> = signatures.iter().filter(is_resolved).collect();
            let meant = if own.is_empty() {
                signatures.iter().collect()
            } else {
                own
            };
            for &signature in meant {
                let declared = self.declaration_of(Some(signature));
                let named = declared.filter(|declared| {
                    declared.file.is_declaration_file() && !declared.is(K::ConstructSignature)
                });
                // `map` of a list and of one that is read-only is the same function.
                let key = named.map_or(Declared::Itself(declared), |declared| {
                    let name = self.name_of(declared);
                    Declared::Name(name.strip_prefix("Readonly").unwrap_or(&name).into())
                });
                found.entry(key).or_insert(declared);
            }
        }
        if found.is_empty() {
            return vec![self.declaration_of(resolved)];
        }
        found.into_values().collect()
    }

    /// The functions that a call can run, according to the types.
    pub fn declarations_called(self, call: Node<'a>) -> Vec<Option<Node<'a>>> {
        let (callee, kind) = match call.kind() {
            K::TaggedTemplateExpression => (call.tag(), SignatureKind::Call),
            K::NewExpression => (call.expression(), SignatureKind::Construct),
            _ => (call.expression(), SignatureKind::Call),
        };
        let resolved = self.program.resolved_signature(call);
        self.declarations_with(self.type_at(callee), kind, Some(resolved))
    }

    /// The function that a type belongs to, unless other functions can have that type too.
    pub fn declaration_of(self, signature: Option<Signature<'a>>) -> Option<Node<'a>> {
        // The type of a variable tells what it can hold, not which function it holds.
        signature?.declaration().filter(|&declaration| {
            !matches!(declaration.kind(), K::JSDocSignature | K::FunctionType)
                && !is_function_literal(declaration)
        })
    }

    /// `keys` in `let { keys } = Object; keys = run;`
    pub(super) fn is_replaced_part(self, node: Node<'a>) -> bool {
        node.is(K::Identifier)
            && self.symbol_at(node).is_some_and(|symbol| {
                symbol.declarations().iter().any(|&variable| {
                    variable.is(K::BindingElement) && self.is_assigned_variable(variable)
                })
            })
    }

    /// Whether it is a variable that can hold another function than it started with.
    pub fn is_reassignable(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        if !node.is(K::Identifier) {
            return false;
        }
        let declaration = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration());
        self.is_replaced_part(node)
            || declaration.is_some_and(|declaration| match declaration.kind() {
                K::Parameter => true,
                // Libraries declare globals with `var`: `declare var String: StringConstructor`.
                K::VariableDeclaration => {
                    !declaration.file.is_declaration_file()
                        && !self.keeps_initial_value(declaration)
                }
                K::ClassDeclaration => self.is_assigned_variable(declaration),
                _ => false,
            })
    }

    /// Includes `any` where a callback is expected, which is common in JavaScript.
    pub fn may_be_callback(self, argument: Node<'a>) -> bool {
        if self.is_callable(argument) {
            return true;
        }
        if !self.type_at(argument).is_any() {
            return false;
        }
        let expected = self.program.contextual_type(argument);
        if expected.is_some_and(|expected| self.is_function_type(expected)) {
            return true;
        }
        // `any` fits the first overload, but another one can take a callback.
        let parent = argument.outer();
        if !parent.is(K::CallExpression) {
            return false;
        }
        let Some(index) = parent.arguments().position(argument) else {
            return false;
        };
        self.type_at(parent.expression())
            .call_signatures()
            .iter()
            .any(|signature| {
                signature
                    .parameters()
                    .get(index)
                    .is_some_and(|parameter| self.is_function_type(parameter.type_at(argument)))
            })
    }

    /// Whether this is a list that is written in place, also through a constant. For
    /// these, there is no need for the type. It takes TypeScript long to find for a
    /// large list, and an icon package has thousands.
    pub fn is_list(self, expression: Node<'a>) -> bool {
        let node = unwrap(expression);
        if node.is(K::ArrayLiteralExpression) {
            return true;
        }
        if !node.is(K::Identifier) {
            return false;
        }
        self.symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|&variable| {
                variable.is(K::VariableDeclaration)
                    && variable.type_node().is_none()
                    && is_const(variable)
            })
            .and_then(|variable| variable.initializer())
            .is_some_and(|initializer| unwrap(initializer).is(K::ArrayLiteralExpression))
    }

    /// Includes `any` and type parameters, for which it is not known.
    pub fn may_be_function(self, expression: Node<'a>) -> bool {
        if self.is_list(expression) {
            return false;
        }
        let r#type = self.type_at(expression);
        r#type.has_flags(type_flags::ANY | type_flags::UNKNOWN)
            || self.is_function_type(r#type)
            || is_generic(r#type)
    }

    /// The same for something that is passed on. Code that gets it can call it as `any`, also if
    /// the type here does not tell that it is a function.
    pub fn may_be_passed_function(
        self,
        expression: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> bool {
        self.may_be_function(expression)
            || (!self.is_list(expression) && self.hides_function(expression, env))
            || self.follows_function(expression)
            || self.is_hidden_callback(expression)
    }

    /// Whether something in JavaScript can be a function, although its type is `unknown` or
    /// that of a text or number, because nothing checks what is put there.
    pub fn is_hidden_callback(self, expression: Node<'a>) -> bool {
        is_javascript(unwrap(expression).file)
            && (self.type_at(expression).has_flags(type_flags::UNKNOWN)
                || (self.is_primitive(expression) && self.may_hold_object(expression)))
    }

    /// Whether it is known to be a function, although its type does not tell: `{ length: number }`.
    fn hides_function(self, expression: Node<'a>, env: Option<&Environment<'a>>) -> bool {
        const OBJECTS: u32 =
            type_flags::OBJECT | type_flags::NON_PRIMITIVE | type_flags::UNION_OR_INTERSECTION;
        let node = unwrap(expression);
        !matches!(
            node.kind(),
            K::ObjectLiteralExpression | K::ArrayLiteralExpression | K::NewExpression
        ) && self.type_at(expression).has_flags(OBJECTS)
            && !self.is_primitive(expression)
            && self
                .evaluate(expression, env)
                .all()
                .iter()
                .any(|target| target.function().is_some())
    }

    pub fn is_callable(self, expression: Node<'a>) -> bool {
        !self.is_list(expression) && self.is_function_type(self.type_at(expression))
    }

    /// Whether a value of this type is a function, or can be one. The type `Function` has no signature.
    pub fn is_function_type(self, r#type: Type<'a>) -> bool {
        self.data().callees.function_types.get(r#type, || {
            if r#type.is_union() {
                return r#type
                    .types()
                    .iter()
                    .any(|&part| self.is_function_type(part));
            }
            !r#type.call_signatures().is_empty()
                || r#type
                    .symbol()
                    .filter(|symbol| symbol.name() == "Function")
                    .is_some_and(|symbol| {
                        symbol
                            .declarations()
                            .iter()
                            .any(|declaration| is_standard_file(&declaration.file.file_name))
                    })
        })
    }
}

/// Whether its name is that of a file such as `lib.es5.d.ts`.
fn is_standard_file(name: &str) -> bool {
    name.rsplit_once('/')
        .and_then(|(_, name)| name.strip_prefix("lib."))
        .is_some_and(|rest| rest.ends_with(".d.ts"))
}

/// Whether it is a type parameter that a function fits.
pub fn is_generic(r#type: Type) -> bool {
    if !r#type.has_flags(type_flags::INSTANTIABLE) || r#type.has_flags(type_flags::STRING_LIKE) {
        return false;
    }
    r#type.constraint().is_none_or(|constraint| {
        constraint.has_flags(type_flags::ANY | type_flags::UNKNOWN | type_flags::NON_PRIMITIVE)
            || (constraint.has_flags(type_flags::OBJECT) && constraint.properties().is_empty())
    })
}
