//! Which properties a computed name can stand for.

use std::rc::Rc;

use indexmap::IndexSet;
use pure_typescript::{Node, SyntaxKind as K, Type, Visit, type_flags};
use rustc_hash::FxBuildHasher;

use super::prototypes::is_compared;
use crate::context::Context;
use crate::inherited::{Prototype, is_inherited, is_inherited_action};
use crate::syntax::{is_const, is_string_literal_like, unwrap};

/// What an object inherits from, as far as its type tells.
fn prototypes_of(r#type: Type) -> Vec<Prototype> {
    if r#type.is_union_or_intersection() {
        return r#type
            .types()
            .iter()
            .flat_map(|&part| prototypes_of(part))
            .collect();
    }
    if !r#type.has_flags(type_flags::OBJECT) {
        return Prototype::ALL.to_vec();
    }
    if r#type.is_array_like() {
        return vec![Prototype::Object, Prototype::Array];
    }
    if r#type.call_signatures().is_empty() && r#type.construct_signatures().is_empty() {
        vec![Prototype::Object]
    } else {
        vec![Prototype::Object, Prototype::Function]
    }
}

impl<'a> Context<'a> {
    /// Whether a computed name cannot be that of something that every object has.
    pub fn is_safe_key(self, key: Node<'a>) -> bool {
        fn is_safe(r#type: Type) -> bool {
            if r#type.is_union() {
                return r#type.types().iter().all(|&part| is_safe(part));
            }
            if r#type.is_string_literal() {
                return r#type.text_value().is_some_and(|text| !is_inherited(text));
            }
            r#type.has_flags(type_flags::NUMBER_LIKE | type_flags::ES_SYMBOL_LIKE)
        }
        self.is_from_for_in(key)
            || is_safe(self.type_at(key))
            || self
                .keys_given_for(key)
                .is_some_and(|names| names.iter().all(|name| !is_inherited(name)))
    }

    /// Whether `items[key]` can be something else than what is in there: with the key
    /// `push`, it is a method that every list has. If nothing is known about the key,
    /// that depends on whether such a name is written anywhere.
    pub fn may_be_inherited(self, object: Type<'a>, key: Node<'a>) -> bool {
        let r#type = self.type_at(key);
        if self.is_own_key(key)
            || r#type.has_flags(type_flags::NUMBER_LIKE | type_flags::ES_SYMBOL_LIKE)
        {
            return false;
        }
        let types = if r#type.is_union() {
            r#type.types()
        } else {
            std::slice::from_ref(&r#type)
        };
        let texts: Option<Vec<_>> = types
            .iter()
            .map(|each| each.text_value().filter(|_| each.is_string_literal()))
            .collect();
        let known = match texts {
            Some(texts) => Some(texts.into()),
            None => self.keys_given_for(key),
        };
        // `{ push: (n) => n }` has its own.
        let is_own = |name: &str| {
            object.property(name).is_some_and(|property| {
                let declarations = property.declarations();
                !declarations.is_empty()
                    && declarations
                        .iter()
                        .all(|&declaration| !self.is_standard_library(declaration))
            })
        };
        let prototypes = prototypes_of(object);
        // A list has numbers as keys. With a text, or something that is put together, this is about something else.
        let is_made = matches!(
            unwrap(key).kind(),
            K::CallExpression | K::TemplateExpression | K::BinaryExpression
        );
        let is_text = r#type.has_flags(type_flags::STRING_LIKE) && !object.is_any();
        if known.is_none() && prototypes.len() > 1 && (is_made || is_text) {
            return true;
        }
        known
            .unwrap_or_else(|| self.inherited_names())
            .iter()
            .any(|name| is_inherited_action(name, &prototypes) && !is_own(name))
    }

    /// The names of such methods that are written as a text somewhere, and not only to compare something with it.
    fn inherited_names(self) -> Rc<[&'a str]> {
        let find = || {
            let mut names: IndexSet<&'a str, FxBuildHasher> = IndexSet::default();
            let is_action = |name: &str| is_inherited_action(name, &Prototype::ALL);
            let is_name = |node: Node<'a>| {
                let parent = node.outer();
                (parent.is(K::ArrayLiteralExpression) || !is_compared(node))
                    && !(parent.is(K::ElementAccessExpression)
                        && parent.argument_expression() == node)
            };
            for file in self.program.code_files() {
                file.root().visit(&mut |node| {
                    // `for (const key in { push: 1 })`
                    if node.kind().is_object_literal_element_like() {
                        let name = node.name().filter(|name| name.is(K::Identifier));
                        let name = name.map(|name| name.text());
                        names.extend(name.filter(|name| is_action(name)));
                    }
                    if is_string_literal_like(node) && is_action(node.text()) && is_name(node) {
                        names.insert(node.text());
                    }
                    Visit::Continue
                });
            }
            names.into_iter().collect()
        };
        self.data().owners.inherited_names.get_or_init(find).clone()
    }

    /// Every name that a computed one can stand for, if that is a parameter and each
    /// call gives a fixed text: `mode` in `define("math", "+")`. That needs to know
    /// every call, so the function may not be used for anything but calls.
    pub fn keys_given_for(self, key: Node<'a>) -> Option<Rc<[&'a str]>> {
        let node = unwrap(key);
        if let Some(constant) = self.constant_name(node) {
            return Some([constant].into());
        }
        if !node.is(K::Identifier) {
            return None;
        }
        let parameter = self.symbol_of(node)?.value_declaration()?;
        // `for (const mode of ["math", "text"])`
        if parameter.is(K::VariableDeclaration)
            && parameter.outer().outer().is(K::ForOfStatement)
        {
            let list = unwrap(parameter.outer().outer().expression());
            if !list.is(K::ArrayLiteralExpression) || !is_const(parameter) {
                return None;
            }
            let names = list.elements().iter();
            return names.map(|element| self.constant_name(element)).collect();
        }
        if !parameter.is(K::Parameter) {
            return None;
        }
        let known = &self.shared.owners.given_keys;
        if let Some(known) = known.known(&parameter) {
            return known;
        }
        // If this depends on itself, it is not known.
        known.know(parameter, None);
        let found = self.keys_passed_to(parameter);
        known.know(parameter, found.clone());
        found
    }

    /// Whether no other file of the program could import something from this one.
    fn is_only_file(self, file: &pure_typescript::File) -> bool {
        self.program.code_files().iter().all(|other| {
            std::ptr::eq(*other, file)
                || other.file_name.strip_suffix(".entry.js") == Some(&file.file_name)
        })
    }

    fn keys_passed_to(self, parameter: Node<'a>) -> Option<Rc<[&'a str]>> {
        let mut keys: IndexSet<&'a str, FxBuildHasher> = IndexSet::default();
        // Another file could pass something else, such as `__proto__`.
        for argument in self.arguments_for(parameter, self.is_only_file(parameter.file))? {
            match argument {
                None => {
                    keys.insert("undefined");
                }
                Some(argument) => keys.extend(self.keys_given_for(argument)?.iter()),
            }
        }
        Some(keys.into_iter().collect())
    }

    /// Whether this is `box[key]` in `for (var key in box)`, so that the key is that of something in there.
    fn is_own_key(self, key: Node<'a>) -> bool {
        let variable_of = |node: Node<'a>| {
            let node = unwrap(node);
            if node.is(K::Identifier) {
                self.symbol_of(node)?.value_declaration()
            } else {
                None
            }
        };
        let access = key.outer();
        let Some(declaration) = variable_of(key) else {
            return false;
        };
        if !access.is(K::ElementAccessExpression)
            || !declaration.is(K::VariableDeclaration)
            || !declaration.outer().outer().is(K::ForInStatement)
            || self.is_assigned_variable(declaration)
        {
            return false;
        }
        let object = variable_of(access.expression());
        let list = variable_of(declaration.outer().outer().expression());
        object.is_some_and(|object| list == Some(object) && !self.is_assigned_variable(object))
    }

    /// Whether this is `key` in `for (const key in object)`, which skips what every object has.
    fn is_from_for_in(self, key: Node<'a>) -> bool {
        let node = unwrap(key);
        node.is(K::Identifier)
            && self
                .symbol_of(node)
                .and_then(|symbol| symbol.value_declaration())
                .is_some_and(|declaration| {
                    declaration.is(K::VariableDeclaration)
                        && declaration.outer().outer().is(K::ForInStatement)
                        && is_const(declaration)
                })
    }
}
