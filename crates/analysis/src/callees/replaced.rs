//! Whether something puts another function in the place of a method.

use pure_typescript::{Node, Symbol, SyntaxKind as K, type_flags};

use super::writes::ReplacingWrite;
use super::{ParameterKey, is_of_any_object, may_be_this};
use crate::context::Context;
use crate::syntax::{
    is_javascript, is_property_or_element, is_string_literal_like, is_within, unwrap,
};

impl<'a> Context<'a> {
    /// The same as `may_be_object_with` for JavaScript, where the types do not tell what
    /// an object can be. What a function gets is only known from its calls.
    pub fn may_be_object_in_javascript(
        self,
        object: Node<'a>,
        property: Symbol<'a>,
        depth: usize,
    ) -> bool {
        if depth > 3 {
            return true;
        }
        if self.is_other_object(object, property) {
            return false;
        }
        let node = unwrap(object);
        if node.is(K::ObjectLiteralExpression) {
            return false;
        }
        if !node.is(K::Identifier) {
            return true;
        }
        let parameter = self
            .symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|&parameter| {
                parameter.is(K::Parameter)
                    && parameter.name().is_some_and(|name| name.is(K::Identifier))
                    && parameter.dot_dot_dot_token().is_none()
                    && !self.is_assigned_variable(parameter)
                    && !self.uses_arguments(parameter.outer())
            });
        parameter
            .and_then(|parameter| self.arguments_anywhere(parameter))
            .is_none_or(|passed| {
                passed
                    .into_iter()
                    .any(|argument| self.may_be_object_in_javascript(argument, property, depth + 1))
            })
    }

    /// `Box.create` for a static method of `Box`. So `other.create = Box.create` does not give `Box` another one.
    fn is_method_of_class(self, value: Node<'a>, definition: Node<'a>) -> bool {
        let node = unwrap(value);
        let holder = definition.outer();
        if !node.is(K::PropertyAccessExpression) || !holder.is(K::ClassDeclaration) {
            return false;
        }
        let owner = unwrap(node.expression());
        let declaration_of = |name: Node<'a>| {
            self.symbol_of(name)
                .and_then(|symbol| symbol.value_declaration())
        };
        owner.is(K::Identifier)
            && declaration_of(node) == Some(definition)
            && declaration_of(owner) == Some(holder)
            && !self.is_assigned_variable(holder)
    }

    /// The symbol of the property in `box.run` or `box["run"]`.
    fn property_at(self, access: Node<'a>) -> Option<Symbol<'a>> {
        if access.is(K::PropertyAccessExpression) {
            return self.symbol_at(access.name()?);
        }
        let key = access.argument_expression();
        if is_string_literal_like(key) || key.is(K::NumericLiteral) {
            return self.symbol_at(key);
        }
        let name = self.accessed_name(access)?;
        self.type_at(access.expression()).apparent().property(name)
    }

    /// Whether a method is replaced through another name of the object, of which TypeScript often does not know the type.
    pub fn is_replaced_elsewhere(self, expression: Node<'a>, definition: Node<'a>) -> bool {
        let node = unwrap(expression);
        let is_access = is_property_or_element(node);
        let (name, property) = if is_access {
            (self.accessed_name(node), self.property_at(node))
        } else {
            // `run` in `const { run } = box` is the method, so it has the same name.
            let own = Some(definition)
                .filter(|definition| definition.is(K::MethodDeclaration))
                .and_then(|definition| definition.name())
                .filter(|name| matches!(name.kind(), K::Identifier | K::PrivateIdentifier));
            (
                own.map(|own| own.text()),
                own.and_then(|own| self.symbol_at(own)),
            )
        };
        if name.is_none() && node.is(K::ElementAccessExpression) {
            return self.is_symbol_replaced(node, definition);
        }
        let (Some(name), Some(property)) = (name, property) else {
            return false;
        };
        if is_access && self.is_whole_module(node.expression()) {
            return false;
        }
        let writes = self.unclear_writes();
        let is_typed = !is_javascript(definition.file);
        let holder = definition.outer();
        if is_typed && holder.is(K::ObjectLiteralExpression) && self.is_never_shared(holder) {
            return false;
        }
        let imported = if is_access && self.is_imported(node.expression()) {
            self.module_exporting(property)
        } else {
            None
        };
        let may_be_it = |object: Option<Node<'a>>| {
            let Some(object) = object else {
                return true;
            };
            if is_typed {
                return self.may_be_object_with(Some(object), property);
            }
            self.may_be_object_in_javascript(object, property, 0)
                && !imported.is_some_and(|imported| {
                    self.is_created_in_call(object, imported)
                        || (!self.is_exports(object)
                            && !may_be_this(object)
                            && !self.is_module_passed_on(imported))
                })
        };
        let object_of = |write: &ReplacingWrite<'a>| write.target.map(|target| target.expression());
        // The types are only asked for here, because that takes long in a large package.
        let is_key_of_list = |write: &ReplacingWrite<'a>| {
            write.target.is_some_and(|target| {
                target.is(K::ElementAccessExpression)
                    && self
                        .type_at(target.argument_expression())
                        .has_flags(type_flags::NUMBER_LIKE | type_flags::ES_SYMBOL_LIKE)
            })
        };
        let is_unnamed = |write: &ReplacingWrite<'a>| {
            write.value.is_some_and(|value| self.is_callable(value))
                && !is_key_of_list(write)
                && may_be_it(object_of(write))
        };
        if writes.unnamed.iter().any(is_unnamed) {
            return true;
        }
        let is_replacement = |write: &ReplacingWrite<'a>| {
            if let Some(value) = write.value {
                let is_same = self.is_method_of_class(value, definition)
                    || unwrap(value) == definition
                    || !self.may_be_function(value)
                    || self.is_bound_to_itself(value, name);
                if is_same {
                    return false;
                }
            }
            let Some(target) = write.target else {
                return true;
            };
            if !may_be_it(Some(target.expression())) {
                return false;
            }
            // The type of an object can have its own copy of the symbol.
            let is_other = self.property_at(target).is_some_and(|written| {
                written != property
                    && (property.value_declaration().is_none()
                        || written.value_declaration() != property.value_declaration())
            });
            if is_other
                && !is_of_any_object(self, target)
                && !self.is_of_same_class(target, definition)
            {
                return false;
            }
            // In JavaScript, `Box.prototype.run = ...` is one more declaration of the method in the class.
            if definition.is(K::MethodDeclaration) && write.value.is_some() {
                return true;
            }
            let parent = target.outer();
            !property.declarations().iter().any(|&declaration| {
                declaration == target
                    || declaration == parent
                    || declaration.parent() == Some(parent)
            })
        };
        let same = writes.by_name.get(name);
        if same.is_some_and(|writes| writes.iter().any(is_replacement)) {
            return true;
        }
        let is_other = |&member: &Node<'a>| {
            let is_data = member.is(K::PropertyAssignment)
                && !member
                    .initializer()
                    .is_some_and(|value| self.may_be_function(value) || self.may_describe(value));
            member != definition
                && !is_within(definition, member)
                && !property.declarations().contains(&member)
                && !is_data
        };
        let members = writes.members.get(name);
        if !members.is_some_and(|members| members.iter().any(is_other)) {
            return false;
        }
        let may_have = |&source: &Node<'a>| {
            let r#type = self.type_at(source);
            r#type.property(name).is_some()
                || self.may_hold_anything(r#type, property.value_declaration())
        };
        if !is_typed {
            return !writes.copies.is_empty()
                || writes.unnamed.iter().any(|write| !is_key_of_list(write));
        }
        writes.copies.iter().any(|copy| {
            copy.sources
                .as_ref()
                .is_none_or(|sources| sources.iter().any(may_have))
                && may_be_it(copy.target)
        }) || writes
            .unnamed
            .iter()
            .any(|write| !is_key_of_list(write) && may_be_it(object_of(write)))
    }

    /// Whether a function comes from a call of the function around it, and uses what
    /// was passed there. In `box(log).run()`, the method `run` can call `log`.
    pub fn keeps_arguments(self, node: Node<'a>, definition: Node<'a>) -> bool {
        definition
            .ancestors()
            .filter(|&outer| outer != definition && outer.kind().is_function_like())
            .take_while(|&outer| !is_within(node, outer))
            .any(|outer| {
                outer.parameters().iter().any(|parameter| {
                    [false, true].into_iter().any(|is_inside| {
                        self.calls(definition, ParameterKey::of(parameter, is_inside))
                    })
                })
            })
    }
}
