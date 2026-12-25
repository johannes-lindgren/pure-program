//! Code that turns off the checks of TypeScript.

use std::sync::LazyLock;

use pure_typescript::{Node, SyntaxKind as K, node_flags};
use regex::Regex;

use crate::check::Check;
use crate::types::ANYTHING;
use pure_typescript::type_flags;

static TURNS_OFF: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^[\s*/]*@ts-(ignore|expect-error|nocheck)\b").expect("it is valid")
});

impl<'a> Check<'_, 'a> {
    /// `// @ts-ignore`
    pub fn comments(&self) {
        for comment in self.file.comments() {
            if let Some(found) = TURNS_OFF.captures(comment.text) {
                self.report_range(
                    "no-ts-comment",
                    comment.start,
                    comment.end,
                    format!(
                        "`@ts-{}` hides type errors. Fix the error instead.",
                        &found[1]
                    ),
                );
            }
        }
    }

    pub fn any_type(&self, node: Node<'a>) {
        self.report(
            "no-any",
            node,
            "`any` turns off type checking. Use `unknown` instead, or the real type.",
        );
    }

    /// `value as User`
    pub fn assertion(&self, node: Node<'a>) {
        let Some(to_node) = node.type_node() else {
            return;
        };
        // `as const` only makes a type more exact, and `any` has an error of its own.
        let is_const = to_node.is(K::TypeReference)
            && to_node.type_name().is(K::Identifier)
            && to_node.type_name().text() == "const";
        if is_const || to_node.is(K::AnyKeyword) {
            return;
        }
        let from = self.types.at(node.expression());
        let to = self.types.at(to_node);
        if to.has_flags(type_flags::UNKNOWN) {
            return;
        }
        // TypeScript would also accept such a value without the assertion.
        if !from.is_any() && self.types.program.is_assignable(from, to) {
            return;
        }
        self.report(
            "no-assertion",
            node,
            format!(
                "Nothing checks that this has the type `{}`. Check it in code, or give the value the right type where it is made.",
                to_node.code()
            ),
        );
    }

    /// `value!`
    pub fn non_null(&self, node: Node<'a>) {
        self.report(
            "no-non-null",
            node,
            "Nothing checks that this is not `null` or `undefined`. Check it in code instead of with `!`.",
        );
    }

    /// `let value!: string`
    pub fn unchecked_declaration(&self, node: Node<'a>) {
        let mark = node.exclamation_token().or_else(|| {
            node.postfix_token()
                .filter(|token| token.is(K::ExclamationToken))
        });
        if let (Some(_), Some(name)) = (mark, node.name()) {
            self.report(
                "no-non-null",
                name,
                "Nothing checks that this has a value before it is used. Give it one here, or remove the `!`.",
            );
        }
    }

    /// `var` and `await using`.
    pub fn variables(&self, node: Node<'a>) {
        let kind = node.flags() & node_flags::BLOCK_SCOPED;
        if kind == 0 && !node.has_flags(node_flags::AMBIENT) {
            self.report(
                "no-var",
                node,
                "`var` can be used before it has a value, and outside of the block that it is in. Use `const` or `let`.",
            );
        }
        if kind == node_flags::AWAIT_USING {
            for value in node.declarations().iter().filter_map(Node::initializer) {
                self.awaited_resource(value);
            }
        }
        if kind == node_flags::USING {
            for value in node.declarations().iter().filter_map(Node::initializer) {
                self.promise_from_dispose(value);
            }
        }
    }

    /// Whether nothing is known about a value.
    pub fn is_anything(&self, node: Node<'a>) -> bool {
        self.types.at(node).has_flags(ANYTHING)
    }
}
