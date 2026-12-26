//! Types that mean something else than they seem to.

use pure_typescript::{Node, SyntaxKind as K, Type, object_flags, type_flags};

use crate::Errors;
use crate::check::Check;
use crate::syntax::{around, heritage, is_function};

/// Types with a name that is easily mistaken for the one of a value.
const WRAPPERS: [&str; 6] = ["BigInt", "Boolean", "Number", "Object", "String", "Symbol"];

fn type_reference_name(node: Node<'_>) -> Option<&str> {
    let name = node.is(K::TypeReference).then(|| node.type_name())?;
    name.is(K::Identifier).then(|| name.text())
}

/// Without the parentheses around it.
fn plain(node: Node<'_>) -> Node<'_> {
    match node.type_node() {
        Some(inner) if node.is(K::ParenthesizedType) => plain(inner),
        _ => node,
    }
}

fn has_void_argument(node: Node<'_>) -> bool {
    let arguments = node.type_arguments();
    node.is(K::TypeReference) && arguments.iter().any(|argument| argument.is(K::VoidKeyword))
}

/// Whether the function with the code around has other signatures, which hide its own from callers.
fn is_overloaded(node: Node<'_>) -> bool {
    let function = node.ancestors().find(|outer| {
        matches!(outer.kind(), K::FunctionDeclaration | K::MethodDeclaration)
            && outer.body().is_some()
    });
    let Some(function) = function else {
        return false;
    };
    let name = |node: Node<'_>| node.name().map(|name| name.code().to_owned());
    function.outer().children().any(|other| {
        other.is(function.kind()) && other.body().is_none() && name(other) == name(function)
    })
}

impl<'a> Check<'_, 'a> {
    /// `interface Empty {}`
    pub fn empty_interface(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-empty-object-type") }) {
            return;
        }
        if !node.is(K::InterfaceDeclaration)
            || !node.members().is_empty()
            || heritage(node).next().is_some()
        {
            return;
        }
        if let Some(name) = node.name() {
            self.report(
                "no-empty-object-type",
                name,
                "An empty interface accepts any value except `null` and `undefined`, also `0` and `\"\"`. Use `object` for any object, or `unknown` for any value.",
            );
        }
    }

    /// `{}`
    pub fn empty_object_type(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-empty-object-type") }) {
            return;
        }
        if node.members().is_empty() && !around(node).0.is(K::IntersectionType) {
            self.report(
                "no-empty-object-type",
                node,
                "`{}` accepts any value except `null` and `undefined`, also `0` and `\"\"`. Use `object` for any object, or `unknown` for any value.",
            );
        }
    }

    /// A type that turns out to be `{}`, such as `Pick<User, never>`.
    pub fn generated_type(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-generated-empty-object-type") }) {
            return;
        }
        if node.is(K::TypeReference)
            && (!node.type_arguments().exists() || around(node).0.is(K::IntersectionType))
        {
            return;
        }
        let r#type = self.types.at(node);
        if self.is_empty_object(r#type)
            || r#type.is_union()
                && r#type
                    .types()
                    .iter()
                    .any(|&part| self.is_empty_object(part))
        {
            self.report(
                "no-generated-empty-object-type",
                node,
                "This type comes out as `{}`, which accepts any value except `null` and `undefined`.",
            );
        }
    }

    fn is_empty_object(&self, r#type: Type<'a>) -> bool {
        let program = self.types.program;
        r#type.has_flags(type_flags::OBJECT)
            && !r#type.has_object_flags(object_flags::CLASS_OR_INTERFACE)
            && r#type.properties().is_empty()
            && r#type.index_infos().is_empty()
            && r#type.call_signatures().is_empty()
            && r#type.construct_signatures().is_empty()
            // One that still depends on a type parameter has no properties yet either.
            && program.is_assignable(program.number_type(), r#type)
            && program.is_assignable(program.string_type(), r#type)
    }

    /// `void` anywhere but as the result of a function.
    pub fn void_type(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-invalid-void-type") }) {
            return;
        }
        let (outer, part) = around(node);
        let is_valid = match outer.kind() {
            K::UnionType => {
                outer.types().iter().map(plain).all(|member| {
                    matches!(member.kind(), K::VoidKeyword | K::NeverKeyword)
                        || has_void_argument(member)
                }) || is_overloaded(outer)
            }
            K::TypeParameter => outer.default_type() == Some(part),
            K::CallExpression => false,
            K::IndexSignature | K::TypePredicate => true,
            kind if kind.is_function_like() => outer.type_node() == Some(part),
            _ => outer.type_arguments().position(part).is_some(),
        };
        if !is_valid {
            self.report(
                "no-invalid-void-type",
                node,
                "`void` says that the result of a function is ignored, so it means nothing here. Use `undefined`.",
            );
        }
    }

    /// `new(): Item` in a class, or `constructor()` in an interface.
    pub fn misnamed_constructor(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-misused-new") }) {
            return;
        }
        let Some(name) = node.name().map(Node::text) else {
            return;
        };
        for member in node.members().iter() {
            let gives_itself = || member.type_node().and_then(type_reference_name) == Some(name);
            let is_named_new = || {
                member
                    .name()
                    .is_some_and(|name| name.is(K::Identifier) && name.text() == "new")
            };
            if node.is(K::InterfaceDeclaration) {
                if member.is(K::ConstructSignature) && gives_itself() {
                    self.report(
                        "no-misused-new",
                        member,
                        "An interface has no constructor. Use a class, or give this type another name than the one of its objects.",
                    );
                }
            } else if member.is(K::MethodDeclaration)
                && member.body().is_none()
                && is_named_new()
                && gives_itself()
            {
                self.report(
                    "no-misused-new",
                    member,
                    "This is a method with the name `new`, and not a constructor. Use `constructor`.",
                );
            }
        }
    }

    pub fn method_named_constructor(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-misused-new") }) {
            return;
        }
        let is_meant = node
            .name()
            .is_some_and(|name| name.is(K::Identifier) && name.text() == "constructor");
        if is_meant {
            self.report(
                "no-misused-new",
                node,
                "This is a method with the name `constructor`, and not a constructor. Use `new` in a type, or a class.",
            );
        }
    }

    /// `Function`, `String` and others.
    pub fn banned_type(&self, name: Node<'a>) {
        if !name.is(K::Identifier) {
            return;
        }
        let text = name.text();
        let is_wrapper = WRAPPERS.contains(&text);
        if !(is_wrapper || text == "Function") || self.types.is_declared_here(name) {
            return;
        }
        if is_wrapper {
            let right = if text == "Object" {
                "object".into()
            } else {
                text.to_lowercase()
            };
            self.report(
                "no-wrapper-object-types",
                name,
                format!("`{text}` is the type of an object around the value. Use `{right}`."),
            );
        } else {
            self.report(
                "no-unsafe-function-type",
                name,
                "`Function` accepts any arguments, and gives `any`. Write the parameters and the result, as in `() => void`.",
            );
        }
    }

    /// The same for `implements Function`.
    pub fn banned_heritage(&self, node: Node<'a>) {
        for clause in node.heritage_clauses().iter() {
            if node.is(K::InterfaceDeclaration) || clause.is_implements() {
                for r#type in clause.types().iter() {
                    // References to types are looked at wherever they are.
                    if !r#type.is(K::TypeReference) {
                        self.banned_type(r#type.expression());
                    }
                }
            }
        }
    }

    /// `function read<T>(text: string): T`, where each caller chooses the result, and nothing checks it.
    pub fn type_parameters(&self, node: Node<'a>) {
        if self.is_off(const { Errors::one("no-unsafe-type-parameter") }) {
            return;
        }
        let Some(result) = node.type_node().filter(|_| node.type_parameters().exists()) else {
            return;
        };
        for parameter in node.type_parameters().iter() {
            let Some(name) = parameter.name().map(Node::text) else {
                continue;
            };
            if !is_only(result, name) {
                continue;
            }
            let body = is_function(node).then(|| node.body()).flatten();
            let uses = node
                .walk(|inner| Some(inner) != body)
                .filter(|inner| inner.is(K::Identifier) && inner.text() == name)
                .count();
            // One is the declaration, and the other is the result.
            if uses == 2 {
                self.report(
                    "no-unsafe-type-parameter",
                    parameter,
                    format!("Each caller chooses what `{name}` is, and nothing checks that the result is that. Return `unknown`, or take a function that checks it."),
                );
            }
        }
    }
}

/// Whether a type is only the one with this name, or a promise of it, or it can be missing.
fn is_only(node: Node<'_>, name: &str) -> bool {
    let node = plain(node);
    if node.is(K::UnionType) {
        return node.types().iter().any(|part| is_only(part, name));
    }
    match type_reference_name(node) {
        Some("Promise" | "PromiseLike") => node
            .type_arguments()
            .first()
            .is_some_and(|argument| is_only(argument, name)),
        found => found == Some(name),
    }
}
