//! A copy of a file in which TypeScript forgets what it knew about some values after a call.
//!
//! In the copy of `clearName(user)`, something else is assigned to `user.name` right after the call.
//! So TypeScript itself finds out what that means for the code that follows. Nobody sees or runs the copy.

use std::cmp::Reverse;
use std::ops::Range;

use pure_typescript::{File, Node, SyntaxKind as K, node_flags};
use rustc_hash::FxHashMap;

use crate::syntax::{is_call, outermost};

const DECLARATIONS: &str = "
;declare const __pure_other: any;
declare function __pure_after<T>(value: T, ...changes: unknown[]): T;
declare function __pure_is_there(value: unknown): asserts value is {};
";

/// A value that a call changes.
pub struct Reset {
    pub code: String,
    /// Whether it is still something, since the call only changes what is inside of it.
    pub is_there: bool,
}

struct Added {
    position: u32,
    text: String,
    /// What comes first at the same place.
    order: (bool, Reverse<u32>),
}

/// Where code goes that is added to a file.
#[derive(Default)]
pub struct Copy(Vec<Added>);

/// Whether a call is a guard, such as `isUser(value)`, which only works as the condition itself.
fn is_guard<'a>(program: &'a pure_typescript::Program<'a>, call: Node<'a>) -> bool {
    program
        .resolved_signature(call)
        .declaration()
        .and_then(Node::type_node)
        .is_some_and(|r#type| r#type.is(K::TypePredicate))
}

impl Copy {
    /// `false` if the code around the call does not allow it.
    pub fn add<'a>(
        &mut self,
        program: &'a pure_typescript::Program<'a>,
        call: Node<'a>,
        resets: &[Reset],
    ) -> bool {
        if call.is(K::CallExpression)
            && matches!(call.expression().kind(), K::SuperKeyword | K::ImportKeyword)
        {
            return false;
        }
        let changes: String = resets
            .iter()
            .map(|Reset { code, is_there }| {
                let check = if *is_there {
                    format!(", __pure_is_there({code}), 0")
                } else {
                    String::new()
                };
                format!(", ({code} = __pure_other{check})")
            })
            .collect();
        if call.is(K::ForOfStatement) {
            // Each round waits first.
            let body = call.statement();
            if !body.is(K::Block) {
                return false;
            }
            let position = body.start() + 1;
            self.0.push(Added {
                position,
                text: format!("0{changes}, 0;"),
                order: (false, Reverse(body.start())),
            });
            return true;
        }
        let mut whole = outermost(call);
        while let Some(outer) = whole.parent()
            && matches!(outer.kind(), K::AwaitExpression | K::VoidExpression)
        {
            whole = outermost(outer);
        }
        if whole.outer().is(K::ExpressionStatement) {
            // An assertion such as `assertIsUser(value)` only works as a statement.
            self.0.push(Added {
                position: whole.end(),
                text: format!("{changes}, 0"),
                order: (false, Reverse(whole.start())),
            });
            return true;
        }
        if is_call(call) && is_guard(program, call) {
            return false;
        }
        // `store?.clear(user).name` is one thing.
        let mut whole = call;
        while let Some(outer) = whole.parent()
            && outer.has_flags(node_flags::OPTIONAL_CHAIN)
            && matches!(
                outer.kind(),
                K::PropertyAccessExpression | K::ElementAccessExpression | K::CallExpression
            )
            && outer.expression() == whole
        {
            whole = outer;
        }
        self.0.push(Added {
            position: whole.start(),
            text: "__pure_after(".to_owned(),
            order: (true, Reverse(whole.end())),
        });
        self.0.push(Added {
            position: whole.end(),
            text: format!("{changes})"),
            order: (false, Reverse(whole.start())),
        });
        true
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The text of the copy, and where everything is in it.
    pub fn finish(mut self, file: &File) -> (String, Places) {
        self.0.sort_by_key(|added| (added.position, added.order));
        let mut text = String::new();
        let mut places = Places::default();
        let (mut position, mut length) = (0, 0);
        for added in &self.0 {
            text += file.text.slice(position, added.position);
            text += &added.text;
            position = added.position;
            let own = added.text.encode_utf16().count() as u32;
            places.0.push(Shift {
                position,
                copied: position + length,
                length: own,
                is_start: added.order.0,
            });
            length += own;
        }
        text += file.text.slice(position, u32::MAX);
        text += DECLARATIONS;
        (text, places)
    }
}

/// The kind of what a content mapper made of a name: `user.value` or `read(user)[0]`.
fn made_kind(node: Node<'_>) -> K {
    let range = node.made_range();
    if range == node.range() {
        node.kind()
    } else if node.file.text.slice(range.start, range.end).ends_with(']') {
        K::ElementAccessExpression
    } else {
        K::PropertyAccessExpression
    }
}

struct Shift {
    /// Where it is added, in the file and in the copy.
    position: u32,
    copied: u32,
    length: u32,
    is_start: bool,
}

#[derive(Default)]
pub struct Places(Vec<Shift>);

impl Places {
    fn start_in_copy(&self, position: u32) -> u32 {
        let before = self.0.iter().filter(|shift| shift.position <= position);
        position + before.map(|shift| shift.length).sum::<u32>()
    }

    fn end_in_copy(&self, position: u32) -> u32 {
        let before = self.0.iter().filter(|shift| shift.position < position);
        position + before.map(|shift| shift.length).sum::<u32>()
    }

    /// The place in the file. `None` for code that was added.
    pub fn in_file(&self, position: u32) -> Option<u32> {
        let mut length = 0;
        for shift in &self.0 {
            if position < shift.copied {
                break;
            }
            if position < shift.copied + shift.length {
                // An error about a call can start at what is around it.
                return (shift.is_start && position == shift.copied).then_some(shift.position);
            }
            length += shift.length;
        }
        Some(position - length)
    }

    /// The nodes in the copy that these ones have become.
    pub fn find<'a>(&self, nodes: &[Node<'_>], copy: &'a File) -> Vec<Option<Node<'a>>> {
        let mut wanted: FxHashMap<(u32, u32, K), Vec<usize>> = FxHashMap::default();
        for (index, node) in nodes.iter().enumerate() {
            let Range { start, end } = node.made_range();
            let place = (
                self.start_in_copy(start),
                self.end_in_copy(end),
                made_kind(*node),
            );
            wanted.entry(place).or_default().push(index);
        }
        let mut found = vec![None; nodes.len()];
        let kinds: Vec<K> = nodes.iter().map(|node| made_kind(*node)).collect();
        for node in copy.root().walk(|_| true) {
            if !kinds.contains(&node.kind()) {
                continue;
            }
            let place = (node.start(), node.end(), node.kind());
            for &index in wanted.get(&place).into_iter().flatten() {
                found[index] = Some(node);
            }
        }
        found
    }
}
