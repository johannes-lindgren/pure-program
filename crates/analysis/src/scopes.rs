//! Finds out from the code alone that a name belongs to the file itself. That
//! saves asking TypeScript about most names, when only those from elsewhere matter.

use std::rc::Rc;

use pure_typescript::{File, Memory, Node, SyntaxKind as K};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::context::Context;
use crate::syntax::{identifier_name, is_class_like};

/// Where the variables, parameters, functions and classes with each name are. For `var`, that can be less than where they exist.
type Scopes<'a> = FxHashMap<&'a str, FxHashSet<Node<'a>>>;

#[derive(Default)]
pub struct ScopeMemory<'a>(Memory<Node<'a>, Rc<Scopes<'a>>>);

fn is_scope(node: Node) -> bool {
    node.kind().is_function_like()
        || is_class_like(node)
        || matches!(
            node.kind(),
            K::Block
                | K::SourceFile
                | K::ModuleBlock
                | K::CaseBlock
                | K::CatchClause
                | K::ForStatement
                | K::ForInStatement
                | K::ForOfStatement
        )
}

fn is_declared(node: Node) -> bool {
    matches!(
        node.kind(),
        K::VariableDeclaration
            | K::BindingElement
            | K::Parameter
            | K::FunctionDeclaration
            | K::ClassDeclaration
    )
}

fn scopes_in(file: &File) -> Scopes<'_> {
    let mut scopes = Scopes::default();
    let mut left = vec![(file.root(), file.root())];
    while let Some((node, scope)) = left.pop() {
        if let Some(name) = Some(node)
            .filter(|&node| is_declared(node))
            .and_then(identifier_name)
        {
            scopes.entry(name).or_default().insert(scope);
        }
        let inner = if is_scope(node) { node } else { scope };
        left.extend(node.children().map(|child| (child, inner)));
    }
    scopes
}

impl<'a> Context<'a> {
    /// Whether a variable is certainly declared in its own file, and nowhere else. In a
    /// file without imports and exports, other files can declare the same variable.
    pub fn is_of_file(self, name: Node<'a>) -> bool {
        let file = name.file;
        let scopes = self
            .shared
            .scopes
            .0
            .get(file.root(), || Rc::new(scopes_in(file)));
        scopes.get(name.text()).is_some_and(|scopes| {
            name.ancestors()
                .find(|node| scopes.contains(node))
                .is_some_and(|found| found != file.root() || file.is_external_module())
        })
    }
}
