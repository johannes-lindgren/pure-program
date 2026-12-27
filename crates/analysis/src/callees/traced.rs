//! Follows an object through the program, to find out whether something puts a
//! function in it.

use crate::ownership::{Write, Written};
use crate::syntax::call_in_place;
use std::rc::Rc;

use indexmap::IndexSet;
use pure_typescript::{Memory, Node, SignatureKind, Symbol, SyntaxKind as K, Type, type_flags};
use rustc_hash::{FxBuildHasher, FxHashSet};

use super::alike::Member;
use super::writes::{Copy, ReplacingWrite, writes_properties};
use super::{Target, Value, changes_list, is_data_method};
use crate::context::Context;
use crate::syntax::{
    arguments_of, assignment_targets, callee_of, is_called, is_indirect, is_javascript,
    is_property_or_element, outermost, unwrap,
};

/// How many names of the same value are followed.
const MAX_DEPTH: usize = 10;

/// A variable, the name of a property, and whether this is about a method of the standard library.
type ReplacedKey<'a> = (Node<'a>, Rc<str>, bool);

/// The functions that can stand in for one of the standard library. `None` if that is not clear.
type StandIns<'a> = Option<Rc<[Node<'a>]>>;

#[derive(Default)]
pub struct TraceMemory<'a> {
    replaced: Memory<ReplacedKey<'a>, bool>,
    stand_ins: Memory<(Type<'a>, Rc<str>), StandIns<'a>>,
    adding: Memory<Node<'a>, bool>,
}

/// Finds out whether a function gets put under a name in an object.
struct Trace<'n, 'a> {
    name: &'n str,
    /// Whether this is about a method of the standard library.
    is_standard: bool,
    seen: FxHashSet<Node<'a>>,
}

/// Far more than normal code needs.
const MAX_SEEN: usize = 50;

impl<'a> Trace<'_, 'a> {
    /// Whether something that gets the object from this variable puts the function in it.
    fn puts_in(&mut self, context: Context<'a>, variable: Node<'a>) -> bool {
        if self.seen.contains(&variable) || self.seen.len() > MAX_SEEN {
            return false;
        }
        // What is assigned to a method of the standard library is not looked at elsewhere.
        let is_first = !self.is_standard
            && (self.seen.is_empty()
                || (variable.is(K::Parameter) && call_in_place(variable.outer()).is_some()));
        self.seen.insert(variable);
        let references = context.references_to(variable);
        references
            .iter()
            .any(|&reference| self.puts_at(context, reference, is_first))
    }

    fn may_be_name(&self, context: Context<'a>, key: Node<'a>) -> bool {
        context.may_be_key(key, self.name)
    }

    fn may_put(&self, context: Context<'a>, value: Node<'a>) -> bool {
        context.may_be_function(value)
            && !context.is_bound_to_itself(value, self.name)
            && !context.is_copied_data(value)
    }

    fn may_describe(&self, context: Context<'a>, descriptions: Option<Node<'a>>) -> bool {
        let node = descriptions
            .map(unwrap)
            .filter(|node| node.is(K::ObjectLiteralExpression));
        node.is_none_or(|node| {
            node.properties().iter().any(|property| {
                property.name().is_none_or(|key| {
                    if key.is(K::ComputedPropertyName) {
                        self.may_be_name(context, key.expression())
                    } else {
                        key.text() == self.name
                    }
                })
            })
        })
    }

    /// The same for `this` in a function that is called with the object.
    fn puts_in_this(&mut self, context: Context<'a>, declaration: Node<'a>) -> bool {
        if declaration.is(K::ArrowFunction) || !self.seen.insert(declaration) {
            return false;
        }
        let own = context.context_of(declaration.file);
        let mut uses = vec![];
        super::walk_own_this(declaration, &mut |node| uses.push(node));
        uses.into_iter().any(|node| self.puts_at(own, node, false))
    }

    /// The same for one place where the object is used.
    fn puts_at(&mut self, context: Context<'a>, place: Node<'a>, is_first: bool) -> bool {
        let node = outermost(place);
        let Some(parent) = node.parent() else {
            return false;
        };
        if is_property_or_element(parent) && parent.expression() == node {
            return self.puts_through(context, parent, is_first);
        }
        match parent.kind() {
            K::VariableDeclaration => {
                return parent.initializer() == Some(node)
                    && parent.name().is_some_and(|name| name.is(K::Identifier))
                    && self.puts_in(context, parent);
            }
            K::BinaryExpression => {
                let left = unwrap(parent.left());
                if parent.right() != node
                    || !left.is(K::Identifier)
                    || assignment_targets(parent).is_empty()
                {
                    return false;
                }
                let other = context
                    .symbol_of(left)
                    .and_then(|symbol| symbol.value_declaration())
                    .filter(|other| std::ptr::eq(other.file, parent.file));
                return other.is_some_and(|other| self.puts_in(context, other));
            }
            _ => {}
        }
        // `const all = { box }`, and then `all.box`
        let is_held = (parent.is(K::PropertyAssignment) && parent.initializer() == Some(node))
            || parent.is(K::ShorthandPropertyAssignment);
        if is_held && let Some(key) = parent.name() {
            let holder = parent.outer().outer();
            let is_variable = parent.outer().is(K::ObjectLiteralExpression)
                && holder.is(K::VariableDeclaration)
                && holder.name().is_some_and(|name| name.is(K::Identifier));
            if is_variable && self.seen.insert(holder) {
                return context.references_to(holder).iter().any(|&other| {
                    let access = other.outer();
                    is_property_or_element(access)
                        && access.expression() == other
                        && context
                            .accessed_name(access)
                            .is_none_or(|name| name == key.code())
                        && self.puts_at(context, access, false)
                });
            }
        }
        if !matches!(parent.kind(), K::CallExpression | K::NewExpression) {
            return false;
        }
        let arguments = arguments_of(parent);
        let Some(index) = arguments.iter().position(|&each| each == node) else {
            return false;
        };
        let callee = context.callee_of(parent, None);
        callee
            .targets
            .iter()
            .any(|target| self.puts_by_call(context, target, parent, &arguments, index))
    }

    /// `box.run = ...` and `box.run()`
    fn puts_through(&mut self, context: Context<'a>, access: Node<'a>, is_first: bool) -> bool {
        if is_called(access) {
            return context
                .resolve_functions(access)
                .iter()
                .any(|&method| method.body().is_some() && self.puts_in_this(context, method));
        }
        let user = access.outer();
        let is_assigned = !user.is(K::DeleteExpression)
            && assignment_targets(user)
                .into_iter()
                .any(|target| unwrap(target) == access);
        if !is_assigned {
            return false;
        }
        let is_property = access.is(K::PropertyAccessExpression);
        let is_named = is_property
            || context
                .constant_name(access.argument_expression())
                .is_some();
        // For the variable itself, and for `(function (box) { box.run = ... })(box)`, the value is known.
        if is_first && is_named {
            return false;
        }
        let is_it = if is_property {
            access.name().is_some_and(|name| name.text() == self.name)
        } else {
            self.may_be_name(context, access.argument_expression())
        };
        is_it && (!user.is(K::BinaryExpression) || self.may_put(context, user.right()))
    }

    /// A call that gets the object as an argument.
    fn puts_by_call(
        &mut self,
        context: Context<'a>,
        target: &Target<'a>,
        call: Node<'a>,
        arguments: &[Node<'a>],
        index: usize,
    ) -> bool {
        let Some(function) = target.function() else {
            return false;
        };
        let declaration = function.declaration;
        let is_indirect = is_indirect(call);
        if declaration.body().is_some() {
            let own = context.context_of(declaration.file);
            let parameters = if function.is_bound {
                declaration.parameters().iter().collect()
            } else {
                context.parameters_for(declaration, call, index)
            };
            if is_indirect && index == 0 && self.puts_in_this(context, declaration) {
                return true;
            }
            return parameters.into_iter().any(|parameter| {
                parameter.name().is_some_and(|name| name.is(K::Identifier))
                    && parameter.dot_dot_dot_token().is_none()
                    && self.puts_in(own, parameter)
            });
        }
        let name = context.name_of(declaration);
        let method = name
            .strip_prefix("ObjectConstructor.")
            .or_else(|| name.strip_prefix("Reflect."));
        let Some(method) = method.filter(|&name| writes_properties(name) && name != "create")
        else {
            return false;
        };
        let passed = if is_indirect {
            arguments.get(1..).unwrap_or_default()
        } else {
            arguments
        };
        let is_unclear = is_indirect && !callee_of(call).code().ends_with(".call");
        let Some((&object, others)) = passed.split_first() else {
            return is_indirect;
        };
        if object != arguments[index] || is_unclear {
            return is_indirect;
        }
        match method {
            // What an object has itself goes before what is in its prototype.
            "assign" | "setPrototypeOf" => others
                .iter()
                .any(|&source| context.may_bring_function(source, self.name)),
            "defineProperties" => self.may_describe(context, others.first().copied()),
            _ => others.first().is_none_or(|&key| {
                key.is(K::SpreadElement)
                    || (self.may_be_name(context, key)
                        && !(method == "set"
                            && others
                                .get(1)
                                .is_some_and(|&value| !self.may_put(context, value))))
            }),
        }
    }
}

impl<'a> Context<'a> {
    /// Whether code that gets the object of `box.run` gives it another `run`, as in
    /// `fill(box, "run", run)`. What is assigned to `box.run` itself is not meant.
    pub fn is_replaced_by_others(self, node: Node<'a>) -> bool {
        self.is_replaced_through_variable(node, false)
    }

    /// The same for a method of the standard library.
    pub fn is_standard_replaced(self, node: Node<'a>) -> bool {
        self.is_replaced_through_variable(node, true)
    }

    fn is_replaced_through_variable(self, node: Node<'a>, is_standard: bool) -> bool {
        let object = unwrap(node.expression());
        let Some(name) = self.accessed_name(node) else {
            return false;
        };
        if (is_standard && self.gets_other_object(object, name, 0))
            || self.is_behind_proxy(object, 0)
        {
            return true;
        }
        if !object.is(K::Identifier) {
            return false;
        }
        let variable = self
            .symbol_of(object)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|variable| {
                !variable.file.is_declaration_file()
                    && matches!(
                        variable.kind(),
                        K::VariableDeclaration
                            | K::Parameter
                            | K::FunctionDeclaration
                            | K::ClassDeclaration
                    )
            });
        let Some(variable) = variable else {
            return false;
        };
        if is_standard {
            if !self.may_be_replaced(name) {
                return false;
            }
        } else if self
            .type_at(object)
            .symbol()
            .is_some_and(|symbol| self.is_of_library(symbol))
        {
            // For those, `standard_value` asks.
            return false;
        }
        let memory = &self.shared.callees.traces;
        let key = (variable, Rc::from(name), is_standard);
        // Who gets the object depends on which functions are called. If one of those is
        // replaced as well, its own call tells that.
        let find = || {
            let mut trace = Trace {
                name,
                is_standard,
                seen: FxHashSet::default(),
            };
            trace.puts_in(self.context_of(variable.file), variable)
        };
        memory.replaced.get_unless(key, || false, find)
    }

    /// Whether something comes out of a `Proxy` that decides what its properties are.
    fn is_behind_proxy(self, object: Node<'a>, depth: usize) -> bool {
        let node = unwrap(object);
        if depth > MAX_DEPTH {
            return true;
        }
        if is_property_or_element(node) {
            return self.is_behind_proxy(node.expression(), depth + 1);
        }
        if node.is(K::Identifier) {
            return self
                .symbol_of(node)
                .and_then(|symbol| symbol.value_declaration())
                .filter(|variable| variable.is(K::VariableDeclaration))
                .and_then(|variable| variable.initializer())
                .is_some_and(|value| self.is_behind_proxy(value, depth + 1));
        }
        if !node.is(K::NewExpression) {
            return false;
        }
        let class = unwrap(node.expression());
        if !class.is(K::Identifier) || class.text() != "Proxy" {
            return false;
        }
        let handler = node.arguments().iter().nth(1).map(unwrap);
        handler.is_none_or(|handler| {
            !handler.is(K::ObjectLiteralExpression)
                || handler.properties().iter().any(|property| {
                    property.name().is_none_or(|name| {
                        name.is(K::ComputedPropertyName)
                            || matches!(name.text(), "get" | "getPrototypeOf")
                    })
                })
        })
    }

    /// Whether a variable or property can also be an object with a method of its own under this name.
    /// In JavaScript, its type is that of the first value: `let list = []; list = { map() { ... } };`.
    fn gets_other_object(self, place: Node<'a>, name: &str, depth: usize) -> bool {
        if !is_javascript(place.file) {
            return false;
        }
        let writes = self.unclear_writes();
        if !writes.members.contains_key(name) && !self.may_be_replaced(name) {
            return false;
        }
        if depth > MAX_DEPTH {
            return true;
        }
        if place.is(K::Identifier) {
            let Some(variable) = self
                .symbol_of(place)
                .and_then(|symbol| symbol.value_declaration())
            else {
                return false;
            };
            let assignments = self.assignments_in(variable.file);
            let assigned = assignments.variables.get(&variable);
            return assigned
                .into_iter()
                .flatten()
                .any(|&value| self.has_other(value, name))
                || self.starts_as_other(variable, name, depth);
        }
        is_property_or_element(place)
            && self.gets_other_under(
                Some(place.expression()),
                self.accessed_name(place),
                self.symbol_of(place),
                name,
            )
    }

    /// Whether a value has a method of its own under this name.
    fn has_other(self, value: Option<Node<'a>>, name: &str) -> bool {
        value.is_none_or(|value| {
            let r#type = self.type_at(value);
            r#type.is_any()
                || r#type.property(name).is_some_and(|property| {
                    let mut declarations = property.declarations().iter();
                    declarations.any(|&declaration| !self.is_standard_library(declaration))
                })
        })
    }

    /// `const list = box.list` and `const { list } = box`
    pub(super) fn starts_as_other(self, variable: Node<'a>, name: &str, depth: usize) -> bool {
        if !is_javascript(variable.file) {
            return false;
        }
        if variable.is(K::VariableDeclaration) {
            return variable
                .initializer()
                .map(unwrap)
                .filter(|&value| is_property_or_element(value))
                // Otherwise, a check such as `Array.isArray` tells what it is, not the first value.
                .filter(|&value| !self.type_at(value).is_any())
                .is_some_and(|value| self.gets_other_object(value, name, depth + 1));
        }
        if !variable.is(K::BindingElement) || variable.dot_dot_dot_token().is_some() {
            return false;
        }
        let pattern = variable.outer();
        let object = pattern.outer().initializer();
        if pattern.is(K::ArrayBindingPattern) {
            let index = pattern.elements().iter().position(|it| it == variable);
            let own = index.map(|index| index.to_string());
            return self.gets_other_under(object, own.as_deref(), None, name);
        }
        let own = variable
            .property_name()
            .or_else(|| variable.name())
            .and_then(|key| self.name_written(key));
        let symbol = object
            .zip(own)
            .and_then(|(object, own)| self.type_at(object).property(own));
        self.gets_other_under(object, own, symbol, name)
    }

    /// Whether `object[own]` gets a value that has a method of its own under this name.
    fn gets_other_under(
        self,
        object: Option<Node<'a>>,
        own: Option<&str>,
        symbol: Option<Symbol<'a>>,
        name: &str,
    ) -> bool {
        let variable_of = |object: Node<'a>| {
            Some(unwrap(object))
                .filter(|object| object.is(K::Identifier))
                .and_then(|object| self.symbol_of(object))
        };
        let holder = object.and_then(variable_of);
        // Another name for the same object has another type, so only values without a type are left out.
        let is_same = |write: &ReplacingWrite<'a>| {
            write
                .value
                .is_some_and(|value| !self.type_at(value).is_any())
                || write.target.is_some_and(|target| {
                    (symbol.is_some() && self.symbol_of(target) == symbol)
                        || (holder.is_some()
                            && is_property_or_element(target)
                            && variable_of(target.expression()) == holder)
                })
        };
        let writes = self.unclear_writes();
        let is_it =
            |write: &ReplacingWrite<'a>| is_same(write) && self.has_other(write.value, name);
        let is_unnamed = |write: &ReplacingWrite<'a>| {
            let key = write
                .target
                .filter(|target| target.is(K::ElementAccessExpression))
                .map(|target| target.argument_expression());
            own.zip(key)
                .is_none_or(|(own, key)| self.may_be_key(key, own))
                && is_it(write)
        };
        // `Object.defineProperty(box, "list", { value: list })`
        let is_described = |copy: &Copy<'a>| {
            copy.sources.is_none()
                && holder.is_some()
                && copy.target.and_then(variable_of) == holder
                && copy
                    .names
                    .as_ref()
                    .zip(own)
                    .is_none_or(|(names, own)| names.contains(&own))
        };
        // `Object.assign(box, { list: { map() { ... } } })`
        let is_copied = |&member: &Node<'a>| {
            member.initializer().is_some_and(|value| {
                !self.type_at(value).is_any() && self.has_other(Some(value), name)
            })
        };
        own.and_then(|own| writes.by_name.get(own))
            .is_some_and(|writes| writes.iter().any(is_it))
            || (!writes.copies.is_empty()
                && own
                    .and_then(|own| writes.members.get(own))
                    .is_some_and(|members| members.iter().any(is_copied)))
            || writes.unnamed.iter().any(is_unnamed)
            || writes.copies.iter().any(is_described)
    }

    /// Whether anything in the program puts a function under this name in an object, or under a name that is not known.
    pub fn may_be_replaced(self, name: &str) -> bool {
        let writes = self.unclear_writes();
        let is_function = |write: &ReplacingWrite<'a>| {
            write.value.is_none_or(|value| self.may_be_function(value))
        };
        writes
            .by_name
            .get(name)
            .is_some_and(|writes| writes.iter().any(is_function))
            || (writes.members.contains_key(name) && !writes.copies.is_empty())
            || writes.unnamed.iter().any(|write| {
                is_function(write)
                    && write
                        .target
                        .is_none_or(|target| self.may_be_key(target.argument_expression(), name))
            })
    }

    /// `names[code]` in `for (const code in names)`, if there are only texts and numbers in there.
    fn is_copied_data(self, value: Node<'a>) -> bool {
        let node = unwrap(value);
        if !node.is(K::ElementAccessExpression) {
            return false;
        }
        let variable_at = |name: Node<'a>| {
            if name.is(K::Identifier) {
                self.symbol_of(name)?.value_declaration()
            } else {
                None
            }
        };
        let is_own_key = variable_at(node.argument_expression()).is_some_and(|key| {
            key.is(K::VariableDeclaration)
                && key.outer().outer().is(K::ForInStatement)
                && !self.is_assigned_variable(key)
        });
        if !is_own_key {
            return false;
        }
        let variable = variable_at(unwrap(node.expression())).filter(|&variable| {
            variable.is(K::VariableDeclaration) && self.keeps_initial_value(variable)
        });
        let Some((variable, object)) =
            variable.and_then(|variable| Some((variable, unwrap(variable.initializer()?))))
        else {
            return false;
        };
        object.is(K::ObjectLiteralExpression)
            && !self.gets_functions(variable)
            && object.properties().iter().all(|property| {
                property.is(K::PropertyAssignment)
                    && !property
                        .initializer()
                        .is_some_and(|value| self.may_be_function(value))
            })
    }

    /// Whether copying all properties of an object can bring a function with this name.
    pub fn may_bring_function(self, source: Node<'a>, name: &str) -> bool {
        let node = unwrap(source);
        if source.is(K::SpreadElement) {
            return true;
        }
        if node.is(K::ObjectLiteralExpression) {
            return node.properties().iter().any(|property| {
                if property.is(K::SpreadAssignment) {
                    return self.may_bring_function(property.expression(), name);
                }
                let is_it = property.name().is_none_or(|key| {
                    if key.is(K::ComputedPropertyName) {
                        self.may_be_key(key.expression(), name)
                    } else {
                        key.text() == name
                    }
                });
                is_it
                    && (!property.is(K::PropertyAssignment)
                        || property.initializer().is_none_or(|value| {
                            self.may_be_function(value) && !self.is_bound_to_itself(value, name)
                        }))
            });
        }
        let r#type = self.type_at(node);
        r#type.has_flags(
            type_flags::ANY
                | type_flags::UNKNOWN
                | type_flags::INSTANTIABLE
                | type_flags::NON_PRIMITIVE,
        ) || !r#type.index_infos().is_empty()
            || r#type.property(name).is_some()
            // `Partial<T>` has no properties yet.
            || (!self.is_primitive(node) && r#type.properties().is_empty())
    }

    /// Whether an object is certainly one that the language makes: `[]`, `new Map()`, or a variable for that.
    pub fn is_made_in_place(self, object: Node<'a>, name: &str) -> bool {
        let node = unwrap(object);
        if self.is_new_object(node, name) {
            return true;
        }
        if !node.is(K::Identifier) {
            return false;
        }
        self.symbol_of(node)
            .and_then(|symbol| symbol.value_declaration())
            .filter(|&variable| {
                variable.is(K::VariableDeclaration) && self.keeps_initial_value(variable)
            })
            .and_then(|variable| variable.initializer())
            .is_some_and(|value| {
                !unwrap(value).is(K::Identifier) && self.is_made_in_place(value, name)
            })
    }

    /// The methods with this name of everything in the program that TypeScript accepts for a type of the standard library. `None` if that is not clear.
    pub fn stand_ins_for(self, r#type: Type<'a>, name: &str) -> StandIns<'a> {
        let known = &self.shared.callees.traces.stand_ins;
        known.get((r#type, name.into()), || {
            self.find_stand_ins(r#type, name).map(Into::into)
        })
    }

    fn find_stand_ins(self, r#type: Type<'a>, name: &str) -> Option<Vec<Node<'a>>> {
        let writes = self.unclear_writes();
        let is_accepted = |other: Type<'a>| {
            !other.has_flags(type_flags::ANY | type_flags::UNKNOWN | type_flags::NEVER)
                && self.program.is_assignable(other, r#type)
        };
        let is_it = |object: Node<'a>| {
            let node = unwrap(object);
            !node.is(K::ObjectLiteralExpression) && is_accepted(self.type_at(node))
        };
        let is_put = |write: &ReplacingWrite<'a>| {
            let Some(target) = write.target else {
                return false;
            };
            write.value.is_none_or(|value| {
                self.may_be_function(value) && !self.is_bound_to_itself(value, name)
            }) && is_it(target.expression())
                && !write.value.is_some_and(|value| self.is_copied_data(value))
        };
        let same = writes.by_name.get(name);
        if same.is_some_and(|writes| writes.iter().any(is_put)) {
            return None;
        }
        // `list[index] = run` and `copy[key] = original[key]` are common, and `is_replaced_by_others` looks at those.
        let is_list_or_function =
            r#type.is_array_like() || !r#type.signatures(SignatureKind::Call).is_empty();
        let symbol = name
            .strip_prefix('[')
            .and_then(|name| name.strip_suffix(']'));
        let is_unnamed = |write: &ReplacingWrite<'a>| {
            let Some(target) = write.target else {
                return false;
            };
            let key = target.argument_expression();
            (symbol.is_some_and(|symbol| symbol == key.code())
                || (!is_list_or_function && self.may_be_key(key, name)))
                && is_put(write)
        };
        if writes.unnamed.iter().any(is_unnamed) {
            return None;
        }
        let may_bring = |copy: &Copy<'a>| match (&copy.sources, &copy.names) {
            (Some(sources), _) => sources
                .iter()
                .any(|&source| self.may_bring_function(source, name)),
            (None, Some(names)) => names.contains(&name),
            (None, None) => !is_list_or_function,
        };
        let is_copied = |copy: &Copy<'a>| {
            copy.target
                .is_some_and(|target| may_bring(copy) && is_it(target))
        };
        if writes.copies.iter().any(is_copied) {
            return None;
        }
        let mut found: IndexSet<Node<'a>, FxBuildHasher> = IndexSet::default();
        for member in self.members_named(name) {
            if !is_accepted(self.type_of_owner(member.owner)) || self.is_standard_member(member) {
                continue;
            }
            let value = member.value?;
            if value.kind().is_function_like() {
                found.insert(value);
                continue;
            }
            let functions = self.resolve_functions(value);
            if functions.is_empty() {
                return None;
            }
            found.extend(functions.iter());
        }
        // A class can extend `Map` with a method that does not fit.
        if let Some(base) = r#type
            .symbol()
            .and_then(|symbol| symbol.value_declaration())
        {
            found.extend(self.overrides_in(base, name));
        }
        Some(found.into_iter().collect())
    }

    /// `Math.floor` in `{ floor: Math.floor }`
    fn is_standard_member(self, member: &Member<'a>) -> bool {
        let Some(value) = member.value else {
            return false;
        };
        // `{ appear: Boolean }`
        if value.is(K::Identifier) {
            return self.is_shared(value);
        }
        value.is(K::PropertyAccessExpression)
            && self
                .checked_symbol(value.expression())
                .is_some_and(|holder| self.is_of_library(holder))
            && !self.is_standard_replaced(value)
    }

    /// Whether a function puts another function in what it gets for a parameter, also through another variable or by passing it on.
    pub fn adds_functions_to(self, declaration: Node<'a>) -> bool {
        let known = &self.shared.callees.traces.adding;
        let find = || {
            let references = self.references_to(declaration);
            let mut references = references.iter();
            references.any(|&reference| self.adds_functions_at(reference))
        };
        known.get_unless(declaration, || false, find)
    }

    fn adds_functions_at(self, reference: Node<'a>) -> bool {
        let node = outermost(reference);
        let parent = node.outer();
        match parent.kind() {
            K::PropertyAccessExpression | K::ElementAccessExpression
                if parent.expression() == node =>
            {
                let user = parent.outer();
                user.is(K::BinaryExpression)
                    && user.left() == parent
                    && !assignment_targets(user).is_empty()
                    && self.is_callable(user.right())
            }
            K::VariableDeclaration => {
                parent.initializer() == Some(node)
                    && parent.name().is_some_and(|name| name.is(K::Identifier))
                    && self.adds_functions_to(parent)
            }
            K::BinaryExpression => {
                parent.right() == node
                    && parent.left().is(K::Identifier)
                    && !assignment_targets(parent).is_empty()
                    && self
                        .symbol_of(parent.left())
                        .and_then(|symbol| symbol.value_declaration())
                        .is_some_and(|other| self.adds_functions_to(other))
            }
            K::CallExpression if !is_indirect(parent) => {
                let Some(index) = parent.arguments().position(node) else {
                    return false;
                };
                let callee = self
                    .direct_callee(parent)
                    .filter(|callee| callee.body().is_some());
                callee.is_some_and(|callee| {
                    let own = self.context_of(callee.file);
                    self.parameters_for(callee, parent, index)
                        .into_iter()
                        .any(|parameter| {
                            parameter.name().is_some_and(|name| name.is(K::Identifier))
                                && parameter.dot_dot_dot_token().is_none()
                                && own.adds_functions_to(parameter)
                        })
                })
            }
            _ => false,
        }
    }
}

impl Value<'_> {
    pub fn is_data_or_result(&self) -> bool {
        self.captured.is_empty()
            && !self.targets.is_empty()
            && self.targets.iter().all(|target| match target {
                Target::Data => true,
                Target::Parameter(parameter) => parameter.is_from_result,
                _ => false,
            })
    }
}

/// What `parts.push(value)` adds.
pub fn added_by(reference: Node) -> Option<Written> {
    let access = reference.outer();
    let call = access.outer();
    let is_change = access.is(K::PropertyAccessExpression)
        && access.expression() == reference
        && call.is(K::CallExpression)
        && call.expression() == access
        && access.name().is_some_and(|name| changes_list(name.text()));
    if !is_change {
        return None;
    }
    let is_clear = call.outer().is(K::ExpressionStatement)
        && !call
            .arguments()
            .iter()
            .any(|each| each.is(K::SpreadElement));
    Some(Written::These(if is_clear {
        let arguments = call.arguments().iter();
        arguments.map(Write::of).collect()
    } else {
        vec![Write::default()]
    }))
}

/// Whether a method of texts and lists is called on this that does not add anything to it.
pub fn is_only_asked(reference: Node) -> bool {
    let parent = reference.outer();
    match parent.kind() {
        // `text + "!"`, `${text}` and `names[text]` only use the text of it.
        K::BinaryExpression => parent.operator() == K::PlusToken,
        K::TemplateSpan | K::ComputedPropertyName => true,
        K::ElementAccessExpression => parent.argument_expression() == reference,
        K::PropertyAccessExpression => {
            let call = parent.outer();
            parent.expression() == reference
                && call.is(K::CallExpression)
                && call.expression() == parent
                && parent
                    .name()
                    .is_some_and(|name| is_data_method(name.text()) && !changes_list(name.text()))
        }
        _ => false,
    }
}
