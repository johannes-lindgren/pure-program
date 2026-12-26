//! Finds out which functions an expression can stand for.
//!
//! That includes functions that are returned by other functions. In
//! `const isTexts = arrayOf(isText)`, the variable holds a function that was
//! written in `arrayOf`, and that function keeps `isText`. So calling `isTexts`
//! can run both.

use std::rc::Rc;

use pure_typescript::{Memory, Node, Type};

use crate::context::Context;

mod alike;
mod arguments;
mod behind;
mod changed;
mod changes;
mod closed;
mod common_js;
mod contents;
mod data;
mod definitions;
mod described;
mod evaluate;
mod held;
mod homes;
mod methods;
mod module_uses;
mod namespaces;
mod objects;
mod outside;
mod passed;
mod program_types;
mod replaced;
mod restricted;
mod results;
mod standard;
mod traced;
mod types;
mod uses;
mod values;
mod variables;
mod writes;

pub use alike::*;
pub use arguments::*;
pub use behind::*;
pub use changed::*;
pub use changes::*;
pub use closed::*;
pub use common_js::*;
pub use contents::*;
pub use data::*;
pub use described::*;
pub use evaluate::*;
pub use held::*;
pub use homes::*;
pub use methods::*;
pub use module_uses::*;
pub use namespaces::*;
pub use objects::*;
pub use passed::*;
pub use program_types::*;
pub use restricted::*;
pub use results::*;
pub use traced::*;
pub use types::*;
pub use uses::*;
pub use values::*;
pub use writes::WritesInFiles;

/// What is remembered about the project and its packages together.
#[derive(Default)]
pub struct CalleeMemory<'a> {
    arguments: ArgumentsMemory<'a>,
    changed: ChangedMemory<'a>,
    common_js: CommonJsMemory<'a>,
    described: DescribedMemory<'a>,
    environments: EnvironmentMemory<'a>,
    names: Memory<Node<'a>, Rc<str>>,
    namespaces: NamespaceMemory<'a>,
    passed: PassedMemory<'a>,
    traces: TraceMemory<'a>,
}

/// The same for one program.
#[derive(Default)]
pub struct ProgramCallees<'a> {
    alike: AlikeMemory<'a>,
    changes: ChangeMemory<'a>,
    closed: ClosedMemory<'a>,
    outside: outside::OutsideMemory<'a>,
    contents: ContentMemory<'a>,
    evaluation: Evaluation<'a>,
    /// Without looking for everything that a value can be while an import runs.
    open_evaluation: Evaluation<'a>,
    /// Types that hold functions. The second part is what counts for a type that does not tell.
    function_holders: Memory<(Type<'a>, bool), bool>,
    function_types: Memory<Type<'a>, bool>,
    held: HeldMemory,
    methods: MethodMemory<'a>,
    modules: ModuleMemory<'a>,
    uses: UseMemory<'a>,
    whole: ProgramMemory<'a>,
}

impl<'a> Context<'a> {
    /// What a function can use of what is known.
    pub fn scoped_env(
        self,
        declaration: Node<'a>,
        env: Option<&Environment<'a>>,
    ) -> Option<Environment<'a>> {
        self.shared.callees.environments.scoped_to(declaration, env)
    }

    /// What parameters stand for in one call.
    pub fn environment(
        self,
        bindings: Bindings<'a>,
        depth: usize,
        runs: Rc<[Node<'a>]>,
    ) -> Environment<'a> {
        self.shared.callees.environments.of(bindings, depth, runs)
    }

    /// The functions that an expression can be, with those that they keep.
    pub fn functions_of(self, expression: Node<'a>, env: Option<&Environment<'a>>) -> Targets<'a> {
        self.evaluate(expression, env).all()
    }
}
