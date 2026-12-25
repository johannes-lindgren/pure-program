//! Whether an object that gets a property can be the one that a method belongs to.

use crate::ownership::receiver_of;
use crate::syntax::call_in_place;
use std::sync::LazyLock;

use pure_typescript::{Node, Symbol, SyntaxKind as K, Type, Visit, modifier_flags, type_flags};
use regex::Regex;

use super::extended_by;
use super::homes::{may_include, method_around};
use crate::context::Context;
use crate::syntax::{
    find_ancestor, is_class_like, is_const, is_function_literal, is_javascript,
    is_property_or_element, is_within, outermost, unwrap,
};

/// Whether TypeScript only knows where a property is set, and not which object
/// gets it: `this` can be any object in a function, and `exports.box` is one that
/// has another name too.
pub fn is_of_any_object<'a>(context: Context<'a>, access: Node<'a>) -> bool {
    let object = unwrap(access.expression());
    if object.is(K::ThisKeyword) {
        let container = find_ancestor(object, super::homes::has_own_this);
        return !container
            .and_then(|container| container.parent())
            .is_some_and(is_class_like);
    }
    object.is(K::PropertyAccessExpression)
        && object.name().is_some_and(|name| name.text() != "prototype")
        && !context.is_exports(object)
}

/// Whether a part of the code uses `this`.
fn uses_this(node: Node) -> bool {
    let mut is_used = false;
    node.visit(&mut |node| {
        is_used |= node.is(K::ThisKeyword);
        if is_used {
            Visit::Skip
        } else {
            Visit::Continue
        }
    });
    is_used
}

/// `React.createContext()` gives its function what the module exports, as `this`.
pub fn may_be_this(object: Node) -> bool {
    let is_run = |node: Node| {
        node.is(K::SourceFile) || (node.kind().is_function_like() && !node.is(K::ArrowFunction))
    };
    find_ancestor(object, is_run).is_some_and(uses_this)
}

/// `Symbol("name")` gives another symbol each time.
fn is_own_symbol(variable: Node) -> bool {
    variable.is(K::VariableDeclaration)
        && variable
            .initializer()
            .is_some_and(|value| value.code().starts_with("Symbol("))
        && is_const(variable)
}

impl<'a> Context<'a> {
    /// The declaration of what a name stands for, if this is a name.
    fn declaration_at(self, name: Node<'a>) -> Option<Node<'a>> {
        if name.is(K::Identifier) {
            self.symbol_of(name)?.value_declaration()
        } else {
            None
        }
    }

    /// Whether this is `this.run`, in a class that has this method, extends the class that has it, or is extended by that.
    pub fn is_of_same_class(self, access: Node<'a>, definition: Node<'a>) -> bool {
        let object = unwrap(access.expression());
        let own = Some(object)
            .filter(|object| object.is(K::ThisKeyword))
            .and_then(|object| find_ancestor(object, is_class_like));
        let other = definition.outer();
        own.is_some_and(|own| {
            is_class_like(other)
                && (self.is_or_extends(own, other, 0) || self.is_or_extends(other, own, 0))
        })
    }

    fn is_or_extends(self, one: Node<'a>, base: Node<'a>, depth: usize) -> bool {
        one == base
            || (depth < 20
                && self.type_at(one).base_types().iter().any(|each| {
                    each.symbol()
                        .and_then(|symbol| symbol.value_declaration())
                        .is_some_and(|next| {
                            is_class_like(next) && self.is_or_extends(next, base, depth + 1)
                        })
                }))
    }

    /// `this.run = this.run.bind(this)`
    pub fn is_bound_to_itself(self, value: Node<'a>, name: &str) -> bool {
        let call = unwrap(value);
        if !call.is(K::CallExpression)
            || call.arguments().len() != 1
            || !call
                .arguments()
                .first()
                .is_some_and(|argument| argument.is(K::ThisKeyword))
        {
            return false;
        }
        let is_named = |node: Node<'a>, wanted: &str| {
            node.is(K::PropertyAccessExpression)
                && node.name().is_some_and(|name| name.text() == wanted)
        };
        let bind = unwrap(call.expression());
        if !is_named(bind, "bind") {
            return false;
        }
        let method = unwrap(bind.expression());
        is_named(method, name) && method.expression().is(K::ThisKeyword)
    }

    /// Whether `this` is an object of another class than the one with this method.
    /// An object is of two classes only if one of them extends the other. But a
    /// method can also be called on any other object: `box.run.call(other)`.
    fn is_this_of_other_class(self, node: Node<'a>, method: Node<'a>) -> bool {
        let Some(around) = method_around(node) else {
            return false;
        };
        let own = around.declaration.outer();
        let other = method.outer();
        if !is_class_like(own)
            || !is_class_like(other)
            || own == other
            || around.declaration.combined_modifier_flags() & modifier_flags::STATIC != 0
        {
            return false;
        }
        let writes = self.unclear_writes();
        if writes.taken.contains_key(around.name)
            || may_include(&writes.bases, Some(own))
            || may_include(&writes.lists, Some(own))
            || (writes.has_unknown_prototype && self.is_passed_as_value(Some(own)))
        {
            return false;
        }
        let (Some(own_chain), Some(other_chain)) = (self.chain_of(own), self.chain_of(other))
        else {
            return false;
        };
        !own_chain.contains(&other)
            && !other_chain.contains(&own)
            && !self.context_of(own.file).may_replace_this(own)
    }

    /// A class and those that it extends. `None` if one of those is not clear.
    fn chain_of(self, start: Node<'a>) -> Option<Vec<Node<'a>>> {
        let mut chain = vec![start];
        while let Some(base) = extended_by(chain[chain.len() - 1]) {
            let next = self
                .declaration_at(base)
                .filter(|next| next.is(K::ClassDeclaration) && !chain.contains(next))?;
            if self.context_of(next.file).is_assigned_variable(next) {
                return None;
            }
            chain.push(next);
        }
        Some(chain)
    }

    /// Whether an object cannot be the one with this property: the prototype of another class, or an object that is created there.
    pub fn is_other_object(self, object: Node<'a>, property: Symbol<'a>) -> bool {
        static ON_PROTOTYPE: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^\w+\.prototype\.\w+\s*=").expect("the pattern is valid")
        });

        let node = unwrap(object);
        let Some(declaration) = property.value_declaration() else {
            return false;
        };
        if node.is(K::ThisKeyword) {
            return self.is_this_of_other_class(node, declaration);
        }
        if node.is(K::PropertyAccessExpression)
            && node.name().is_some_and(|name| name.text() == "prototype")
        {
            let owner = self
                .declaration_at(unwrap(node.expression()))
                .filter(|&owner| is_class_like(owner));
            // A class has the methods of the one that it extends too.
            let holder = declaration.outer();
            let is_method = is_class_like(holder)
                || ON_PROTOTYPE.is_match(declaration.code())
                || ON_PROTOTYPE.is_match(holder.code());
            return is_method
                && owner.is_some_and(|owner| {
                    let mut properties = self.type_at(owner).properties().iter();
                    !properties.any(|each| each.value_declaration() == Some(declaration))
                });
        }
        let variable = self
            .declaration_at(node)
            .filter(|&each| each.is(K::VariableDeclaration) && self.keeps_initial_value(each));
        let Some((variable, value)) = variable.and_then(|each| Some((each, each.initializer()?)))
        else {
            return false;
        };
        let literal = unwrap(value);
        if !literal.is(K::ObjectLiteralExpression) || is_within(declaration, literal) {
            return false;
        }
        // Other objects get what is in their prototype.
        let is_prototype = self.references_to(variable).iter().any(|reference| {
            let parent = reference.outer();
            parent.is(K::CallExpression)
                && parent
                    .expression()
                    .code()
                    .to_ascii_lowercase()
                    .ends_with("setprototypeof")
        });
        // `const box = { ...other }`, and `box.run = ...`, which is a declaration in JavaScript.
        let is_set_on = |&declaration: &Node<'a>| {
            let target = if declaration.is(K::BinaryExpression) {
                unwrap(declaration.left())
            } else {
                declaration
            };
            is_property_or_element(target)
                && self.declaration_at(unwrap(target.expression())) == Some(variable)
        };
        !is_prototype
            && !literal
                .properties()
                .iter()
                .any(|each| each.is(K::SpreadAssignment))
            && !property.declarations().iter().any(is_set_on)
    }

    /// Whether nothing but the code that names it can get an object that is written
    /// in place, because every use of its variable is like `api.load`.
    pub fn is_never_shared(self, object: Node<'a>) -> bool {
        let variable = outermost(object).outer();
        if !variable.is(K::VariableDeclaration) || !self.keeps_initial_value(variable) {
            return false;
        }
        let Some(own) = variable.name().filter(|name| name.is(K::Identifier)) else {
            return false;
        };
        let is_safe = |&name: &Node<'a>| {
            let parent = name.outer();
            if matches!(parent.kind(), K::ImportSpecifier | K::ExportSpecifier) {
                return parent.property_name().is_none();
            }
            if parent == variable {
                return true;
            }
            let is_property = parent.is(K::PropertyAccessExpression) && parent.name() == Some(name);
            let access = if is_property { parent } else { name };
            let symbol = self.symbol_of(access);
            if symbol.and_then(|symbol| symbol.value_declaration()) != Some(variable) {
                return true;
            }
            let outer = access.outer();
            outer.is(K::PropertyAccessExpression)
                && outer.expression() == access
                && outer.question_dot_token().is_none()
                && !self.is_passed_as_this(outer)
        };
        self.unclear_writes()
            .names
            .get(own.text())
            .is_none_or(|names| names.iter().all(is_safe))
    }

    /// `api.load()` runs the method with the object as `this`, which that could give away.
    fn is_passed_as_this(self, access: Node<'a>) -> bool {
        let call = access.outer();
        if !call.is(K::CallExpression) || call.expression() != access {
            return false;
        }
        access
            .name()
            .and_then(|name| self.symbol_at(name))
            .and_then(|method| method.value_declaration())
            .is_none_or(uses_this)
    }

    /// Whether an object may be the one with this property, for code with types. An
    /// object without a type is traced back to the calls that pass it.
    pub fn may_be_object_with(self, object: Option<Node<'a>>, property: Symbol<'a>) -> bool {
        object.is_none_or(|object| self.may_be_with(object, property, 0))
    }

    fn may_be_with(self, object: Node<'a>, property: Symbol<'a>, depth: usize) -> bool {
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
        let r#type = self.type_at(object);
        if has_property(r#type, property) {
            return true;
        }
        if !self.may_hold_anything(r#type, property.value_declaration()) {
            return false;
        }
        let parameter = self.declaration_at(node).filter(|&parameter| {
            parameter.is(K::Parameter)
                && parameter.dot_dot_dot_token().is_none()
                && parameter.outer().kind().is_function_like()
                && !self.is_assigned_variable(parameter)
        });
        parameter
            .and_then(|parameter| self.arguments_anywhere(parameter))
            .is_none_or(|passed| {
                passed
                    .into_iter()
                    .any(|argument| self.may_be_with(argument, property, depth + 1))
            })
    }

    /// Whether a type tells nothing about the methods of an object. An instance of a class does not fit an index signature.
    pub fn may_hold_anything(self, r#type: Type<'a>, declaration: Option<Node<'a>>) -> bool {
        if r#type.is_union_or_intersection() {
            return r#type
                .types()
                .iter()
                .any(|&part| self.may_hold_anything(part, declaration));
        }
        if r#type.has_flags(
            type_flags::ANY
                | type_flags::UNKNOWN
                | type_flags::NON_PRIMITIVE
                | type_flags::INSTANTIABLE,
        ) {
            return true;
        }
        if !r#type.has_flags(type_flags::OBJECT) {
            return false;
        }
        if r#type.string_index_type().is_some() {
            return !declaration.is_some_and(|each| is_class_like(each.outer()))
                && self.holds_functions(r#type, true);
        }
        r#type.properties().is_empty()
    }

    /// What each call in the project passes for a parameter. `None` if a function is also used in another way.
    pub fn arguments_anywhere(self, parameter: Node<'a>) -> Option<Vec<Node<'a>>> {
        let function = parameter.outer();
        let index = function.parameters().position(parameter)?;
        let owner = match function.kind() {
            K::FunctionDeclaration | K::MethodDeclaration => Some(function),
            _ if is_function_literal(function) => function
                .parent()
                .filter(|variable| variable.is(K::VariableDeclaration)),
            _ => None,
        };
        let is_typed = !is_javascript(function.file);
        if let Some(owner) = owner.filter(|_| !is_typed)
            && (has_default_export(owner) || self.is_in_escaped_module(owner))
        {
            return None;
        }
        let named = owner.and_then(|owner| {
            let name = owner.name().filter(|name| name.is(K::Identifier))?;
            Some((owner, name))
        });
        let Some((owner, own_name)) = named else {
            // `keys.reduce((all, key) => ..., {})` passes what the call gets.
            let call = function.outer();
            if !call.is(K::CallExpression) || call.arguments().position(function).is_none() {
                return None;
            }
            let others = call.arguments().iter().filter(|&each| each != function);
            return Some(others.chain(receiver_of(call)).collect());
        };
        let mut found = vec![];
        let names = self.unclear_writes().names.get(own_name.text());
        for &name in names.into_iter().flatten() {
            let parent = name.outer();
            if name == own_name {
                continue;
            }
            if matches!(parent.kind(), K::ImportSpecifier | K::ExportSpecifier) {
                if parent.property_name().is_some() {
                    return None;
                }
                continue;
            }
            let is_property = parent.is(K::PropertyAccessExpression) && parent.name() == Some(name);
            let access = if is_property { parent } else { name };
            let declaration = self
                .symbol_of(access)
                .and_then(|symbol| symbol.value_declaration());
            // In JavaScript, TypeScript often does not know what `utils.set` is.
            if declaration.is_none() && !is_typed {
                return None;
            }
            if declaration != Some(owner) {
                continue;
            }
            let call = access.outer();
            if !call.is(K::CallExpression)
                || call.expression() != access
                || call
                    .arguments()
                    .iter()
                    .take(index + 1)
                    .any(|each| each.is(K::SpreadElement))
            {
                return None;
            }
            found.extend(call.arguments().get(index));
        }
        found.extend(parameter.initializer());
        Some(found)
    }

    /// The same for `box[key]` with a symbol, for which something else may be written: `other[key] = ...`.
    pub fn is_symbol_replaced(self, access: Node<'a>, definition: Node<'a>) -> bool {
        let key = access.argument_expression();
        let constant_at = |node: Node<'a>| {
            self.declaration_at(node)
                .filter(|&each| is_own_symbol(each))
        };
        let own = constant_at(key);
        self.unclear_writes().unnamed.iter().any(|write| {
            let Some(target) = write
                .target
                .filter(|target| target.is(K::ElementAccessExpression))
            else {
                return false;
            };
            if write
                .value
                .is_some_and(|value| unwrap(value) == definition || !self.may_be_function(value))
            {
                return false;
            }
            let written = target.argument_expression();
            let may_be_symbol = self
                .type_at(written)
                .has_flags(type_flags::ES_SYMBOL_LIKE | type_flags::ANY | type_flags::UNKNOWN);
            if !may_be_symbol || !self.is_symbol(key) {
                return false;
            }
            match (own, constant_at(written)) {
                (Some(own), Some(other)) => own == other,
                _ => true,
            }
        })
    }

    pub fn is_symbol(self, node: Node<'a>) -> bool {
        self.type_at(node).has_flags(type_flags::ES_SYMBOL_LIKE)
    }

    /// Whether some call creates this object. Then it is not what a module exports.
    pub fn is_created_in_call(self, object: Node<'a>, module: Node<'a>) -> bool {
        let own = self.context_of(object.file);
        let has_no_owner = |container: Node<'a>| {
            own.owners_of(container, object)
                .is_some_and(|owners| owners.is_empty())
        };
        let mut functions = object
            .ancestors()
            .filter(|outer| outer.kind().is_function_like());
        functions.any(|function| call_in_place(function).is_none() && has_no_owner(function))
            || (object.file.root() != module && has_no_owner(object.file.root()))
    }
}

fn has_property<'a>(r#type: Type<'a>, property: Symbol<'a>) -> bool {
    let has = |part: Type<'a>| {
        part.property(property.name()).is_some_and(|same| {
            let declaration = same.value_declaration();
            same == property
                || declaration == property.value_declaration()
                || declaration.is_none_or(|declaration| declaration.body().is_none())
        })
    };
    if r#type.is_union_or_intersection() {
        r#type.types().iter().any(|&part| has(part))
    } else {
        has(r#type)
    }
}

pub fn has_default_export(node: Node) -> bool {
    node.combined_modifier_flags() & modifier_flags::DEFAULT != 0
}
