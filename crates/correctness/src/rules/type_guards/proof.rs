//! Whether what TypeScript knows about a value at the end of a guard is enough.

use pure_typescript::{Node, Program, Symbol, Type, symbol_flags, type_flags};

use super::rewrite::{Ending, Probe};
use super::{Guard, Kind, Path};

/// Types can have themselves as a part.
const DEEP: usize = 3;

pub struct Proof<'p, 'a> {
    pub program: &'a Program<'a>,
    pub guard: &'p Guard<'a>,
    /// The type that the guard is about.
    pub promised: Type<'a>,
}

/// What nothing checks: a part of the value, and the type that it should have.
struct Gap<'a> {
    path: Path,
    r#type: Type<'a>,
    /// Whether the part does not have to be there.
    is_optional: bool,
}

/// What is known at one place.
struct Known<'k, 'a> {
    call: Node<'a>,
    guard: &'k Guard<'a>,
    probe: &'k Probe,
}

fn is_optional(property: Symbol<'_>) -> bool {
    property.has_flags(symbol_flags::OPTIONAL)
}

impl<'a> Known<'_, 'a> {
    /// The types that TypeScript finds for a part. Each of them is true.
    fn types(&self, program: &'a Program<'a>, path: &[String]) -> Vec<Type<'a>> {
        let first = if path.is_empty() {
            2..3
        } else {
            match self.guard.paths.iter().position(|each| each == path) {
                Some(index) => 3 + index * 2..5 + index * 2,
                None => return vec![],
            }
        };
        let arguments: Vec<Node<'a>> = self.call.arguments().iter().collect();
        arguments[first]
            .iter()
            .map(|&argument| program.type_at(argument))
            .collect()
    }
}

impl<'a> Proof<'_, 'a> {
    /// What is wrong if the guard ends here.
    pub fn mistake_at(&self, probe: &Probe, call: Node<'a>) -> Option<String> {
        let runs = call.arguments().get(1)?;
        if self.program.type_at(runs).is_union() {
            return None;
        }
        let known = Known {
            call,
            guard: self.guard,
            probe,
        };
        let value = self.guard.value();
        match probe.ending {
            Ending::Yes => {
                let gap = self.gap(self.promised, &[], &known, 0)?;
                let part = part_name(value, &gap.path);
                let what = if gap.is_optional {
                    format!("`{part}` is missing or has the type `{}`", gap.r#type.text())
                } else {
                    format!("`{part}` has the type `{}`", gap.r#type.text())
                };
                Some(if self.guard.kind == Kind::Is {
                    format!("This can return `true` without a check that {what}.")
                } else {
                    format!("This can end without an error and without a check that {what}.")
                })
            }
            Ending::YesForFalsy => (!self.is_impossible(&known)).then(|| {
                format!("This can end without an error if `{value}` is like `false`, such as `0` or an empty text.")
            }),
            Ending::No => {
                if self.promised.has_flags(type_flags::ANY | type_flags::UNKNOWN)
                    || self.is_impossible(&known)
                {
                    return None;
                }
                let r#type = self.promised.text();
                Some(format!(
                    "This can return `false` for a value of the type `{type}`. After that, TypeScript wrongly takes the value for something else. Return a `boolean` instead, or make the type more exact."
                ))
            }
        }
    }

    /// Whether no value can lead here.
    fn is_impossible(&self, known: &Known<'_, 'a>) -> bool {
        let values = known.types(self.program, &[]);
        values.iter().any(|&value| {
            value.has_flags(type_flags::NEVER)
                || value
                    .members()
                    .into_iter()
                    .all(|part| self.is_no_such_value(part))
        }) || self.guard.paths.iter().any(|path| {
            known
                .types(self.program, path)
                .iter()
                .any(|part| part.has_flags(type_flags::NEVER))
        })
    }

    /// `Record<string, unknown> & any[]`: a list is no such object, though TypeScript does not say it.
    fn is_no_such_value(&self, value: Type<'a>) -> bool {
        value.is_intersection()
            && value
                .types()
                .iter()
                .any(|&part| part.is_array() && !self.program.is_assignable(part, self.promised))
    }

    /// The first part of the value that is not certain to have its type.
    fn gap(
        &self,
        expected: Type<'a>,
        path: &[String],
        known: &Known<'_, 'a>,
        depth: usize,
    ) -> Option<Gap<'a>> {
        if expected.has_flags(type_flags::ANY | type_flags::UNKNOWN) {
            return None;
        }
        let types = known.types(self.program, path);
        if types.iter().any(|&found| self.is_proven(found, expected)) {
            return None;
        }
        let gap = Some(Gap {
            path: path.to_vec(),
            r#type: expected,
            is_optional: false,
        });
        if expected.is_union() {
            let has_all = |&part: &Type<'a>| self.gap(part, path, known, depth).is_none();
            return if expected.types().iter().any(has_all) {
                None
            } else {
                gap
            };
        }
        if expected.is_intersection() {
            return expected
                .types()
                .iter()
                .find_map(|&part| self.gap(part, path, known, depth));
        }
        let is_plain = expected.has_flags(type_flags::OBJECT)
            && !expected.is_tuple()
            && !expected.is_array()
            && expected.call_signatures().is_empty()
            && expected.construct_signatures().is_empty()
            && depth <= super::DEEP;
        if !is_plain {
            return gap;
        }
        let properties = expected.properties();
        // Any property of an object is `unknown`, but of nothing else.
        let has_unknown = expected
            .index_infos()
            .iter()
            .all(|info| info.value.has_flags(type_flags::ANY | type_flags::UNKNOWN));
        let is_object = types.iter().any(|&found| is_object(found));
        let has_required = properties.iter().any(|&property| {
            !is_optional(property) && !property.r#type().has_flags(type_flags::UNKNOWN)
        });
        if !has_unknown || !is_object && !has_required {
            return gap;
        }
        properties.iter().find_map(|&property| {
            let path = [path, &[property.name().to_owned()]].concat();
            // Such as a method of a class, or `Symbol.iterator`.
            if !self.guard.paths.contains(&path) {
                return Some(Gap {
                    path,
                    r#type: property.r#type(),
                    is_optional: is_optional(property),
                });
            }
            let expected = property.r#type();
            if !is_optional(property) {
                return self.gap(expected, &path, known, depth + 1);
            }
            let is_fine = known.probe.missing.contains(&path)
                || self.is_declared_missing(known, &path)
                || known.types(self.program, &path).iter().any(|found| {
                    found.members().into_iter().all(|part| {
                        part.has_flags(type_flags::UNDEFINED) || self.is_proven(part, expected)
                    })
                });
            if is_fine {
                return None;
            }
            let mut gap = self.gap(expected, &path, known, depth + 1)?;
            gap.is_optional |= gap.path == path;
            Some(gap)
        })
    }

    /// Whether the type of the object around a property says that the property is not there.
    fn is_declared_missing(&self, known: &Known<'_, 'a>, path: &[String]) -> bool {
        let Some((name, owner)) = path.split_last() else {
            return false;
        };
        known.types(self.program, owner).iter().any(|owner| {
            owner.members().into_iter().all(|part| {
                part.property(name).map_or_else(
                    || says_all_properties(part),
                    |property| property.r#type().has_flags(type_flags::UNDEFINED),
                )
            })
        })
    }

    fn is_proven(&self, found: Type<'a>, expected: Type<'a>) -> bool {
        self.program.is_assignable(found, expected) && !self.loses(found, expected, 0)
    }

    /// Whether TypeScript accepts a value though a part of it is unknown: it is `any`, or an optional property that nothing is known about.
    fn loses(&self, found: Type<'a>, expected: Type<'a>, depth: usize) -> bool {
        if found == expected || expected.has_flags(type_flags::ANY | type_flags::UNKNOWN) {
            return false;
        }
        if found.is_any() {
            return true;
        }
        if depth > DEEP || found.has_flags(type_flags::PRIMITIVE | type_flags::NEVER) {
            return false;
        }
        let fits = |found: Type<'a>, expected: Type<'a>| {
            self.program.is_assignable(found, expected) && !self.loses(found, expected, depth)
        };
        if found.is_union() {
            return found
                .types()
                .iter()
                .any(|&part| self.loses(part, expected, depth));
        }
        if expected.is_union() {
            let mut parts = expected
                .types()
                .iter()
                .filter(|&&part| self.program.is_assignable(found, part))
                .peekable();
            return parts.peek().is_some() && parts.all(|&part| self.loses(found, part, depth));
        }
        if found.is_intersection() && found.types().iter().any(|&part| fits(part, expected)) {
            return false;
        }
        if expected.is_intersection() {
            return expected
                .types()
                .iter()
                .any(|&part| self.loses(found, part, depth));
        }
        if found.is_reference() && expected.is_reference() && found.target() == expected.target() {
            let parts = found.arguments().iter().zip(expected.arguments());
            return parts
                .into_iter()
                .any(|(&found, &expected)| self.loses(found, expected, depth + 1));
        }
        if !expected.has_flags(type_flags::OBJECT)
            || expected.properties().len() > super::MANY_PROPERTIES
        {
            return false;
        }
        if let (Some(found), Some(expected)) =
            (found.string_index_type(), expected.string_index_type())
            && self.loses(found, expected, depth + 1)
        {
            return true;
        }
        expected.properties().iter().any(|&property| {
            let expected = property.r#type();
            match found.property(property.escaped_name()) {
                Some(found) => self.loses(found.r#type(), expected, depth + 1),
                None => {
                    is_optional(property)
                        && !says_all_properties(found)
                        && !expected.has_flags(type_flags::ANY | type_flags::UNKNOWN)
                }
            }
        })
    }
}

/// Whether the type is one that somebody wrote for an object. TypeScript takes a property that
/// such a type does not have as missing. For `object`, nothing is known.
fn says_all_properties(r#type: Type<'_>) -> bool {
    let is_open =
        |part: &Type<'_>| !part.has_flags(type_flags::OBJECT) || !part.index_infos().is_empty();
    let has_open_part = if r#type.is_intersection() {
        r#type.types().iter().any(is_open)
    } else {
        is_open(&r#type)
    };
    !has_open_part && !r#type.properties().is_empty()
}

/// Whether it is certain that a value is an object, and not `null` or a text.
fn is_object(r#type: Type<'_>) -> bool {
    let is_object = |part: Type<'_>| {
        part.has_flags(type_flags::OBJECT | type_flags::NON_PRIMITIVE)
            && !(part.properties().is_empty()
                && part.has_flags(type_flags::OBJECT)
                && part.index_infos().is_empty())
    };
    r#type.members().into_iter().all(|part| {
        if part.is_intersection() {
            part.types().iter().any(|&each| is_object(each))
        } else {
            is_object(part)
        }
    })
}

fn part_name(value: &str, path: &[String]) -> String {
    let mut name = value.to_owned();
    for each in path {
        name += ".";
        name += each;
    }
    name
}
