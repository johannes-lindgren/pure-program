//! Tells whether the code shows all members of an object. JavaScript can add more in ways that types do not
//! follow, such as `Object.assign(Store.prototype, methods)`.

use pure_typescript::{
    File, Node, Program, Symbol, SyntaxKind as K, Type, Visit, modifier_flags, node_flags,
};
use rustc_hash::{FxHashMap, FxHashSet};

use crate::syntax::{
    is_assignment_operator, is_class_like, is_test_operator, outermost, without_alias,
};

pub struct Completeness<'a> {
    program: &'a Program<'a>,
    modules: FxHashMap<Symbol<'a>, bool>,
    declarations: FxHashMap<Node<'a>, bool>,
    additions: Option<Additions<'a>>,
}

/// What code anywhere adds to objects. That can be in another file than the object.
#[derive(Default)]
struct Additions<'a> {
    /// Names of members that code assigns to, as in `store.open = ...`, or that are a text somewhere.
    members: FxHashSet<&'a str>,
    /// Names of variables that a function gets, as in `mixin(Store, methods)`.
    objects: FxHashSet<&'a str>,
    /// Names of members to which code can add anything, as in `store.parts[name] = ...`.
    opened: FxHashSet<&'a str>,
}

impl<'a> Additions<'a> {
    fn add(&mut self, node: Node<'a>) {
        match node.kind() {
            K::StringLiteral | K::NoSubstitutionTemplateLiteral => {
                self.members.insert(node.text());
            }
            K::BinaryExpression if is_assignment_operator(node.operator()) => {
                let target = node.left();
                if target.is(K::PropertyAccessExpression)
                    && let Some(name) = target.name()
                {
                    self.members.insert(name.text());
                }
                if target.is(K::ElementAccessExpression) {
                    self.open(target.expression());
                }
            }
            K::CallExpression => {
                // In `extend(Store, methods)`, the function can add members to `Store`.
                let first = node.arguments().first();
                let first = first.filter(|_| node.arguments().len() > 1);
                if let Some(object) = first {
                    self.open(object);
                }
            }
            _ => {}
        }
    }

    fn open(&mut self, object: Node<'a>) {
        if object.is(K::Identifier) {
            self.objects.insert(object.text());
        } else if object.is(K::PropertyAccessExpression)
            && let Some(name) = object.name()
        {
            self.opened.insert(name.text());
        }
    }
}

/// Whether a node is `Object.defineProperty` or a helper of the same kind, with the object as its first argument.
fn is_defining(call: Node, object: Node) -> bool {
    call.is(K::CallExpression)
        && call.expression().code() == "Object.defineProperty"
        && call.arguments().first() == Some(object)
        && call
            .arguments()
            .get(1)
            .is_some_and(|name| name.is(K::StringLiteral))
}

/// Whether this only reads or sets a property with a known name.
fn is_access_of(node: Node) -> bool {
    let outer = node.outer();
    outer.is(K::PropertyAccessExpression) && outer.expression() == node
}

/// Whether a use of a variable cannot add members to its value.
fn is_harmless(name: Node) -> bool {
    let node = outermost(name);
    let outer = node.outer();
    match outer.kind() {
        K::PropertyAccessExpression => {
            let is_name = outer.expression() != node;
            is_name
                || outer
                    .name()
                    .is_some_and(|property| !matches!(property.text(), "prototype" | "bind"))
        }
        K::CallExpression => outer.expression() == node || is_defining(outer, node),
        K::NewExpression => outer.expression() == node,
        K::BinaryExpression => {
            let is_assigned = outer.operator() == K::EqualsToken
                && outer.right() == node
                && outer.left().is(K::PropertyAccessExpression)
                && matches!(
                    outer.left().expression().code(),
                    "exports" | "module" | "module.exports"
                );
            is_assigned || is_test_operator(outer.operator())
        }
        K::PropertyDeclaration
        | K::MethodDeclaration
        | K::ExportSpecifier
        | K::ExportAssignment
        | K::ExpressionWithTypeArguments
        | K::HeritageClause
        | K::ReturnStatement
        | K::ArrowFunction
        | K::TypeOfExpression
        | K::ImportSpecifier
        | K::ImportClause => true,
        // Where it is declared.
        _ => outer.name() == Some(node),
    }
}

/// Whether `this` is only used in ways that the types follow.
fn is_harmless_this(node: Node) -> bool {
    let outer = node.outer();
    is_access_of(node) || outer.is(K::ReturnStatement) || outer.is(K::ArrowFunction) || {
        outer.is(K::BinaryExpression) && is_test_operator(outer.operator())
    }
}

impl<'a> Completeness<'a> {
    pub fn new(program: &'a Program<'a>) -> Self {
        Self {
            program,
            modules: FxHashMap::default(),
            declarations: FxHashMap::default(),
            additions: None,
        }
    }

    fn additions(&mut self) -> &Additions<'a> {
        let program = self.program;
        self.additions.get_or_insert_with(|| {
            let mut found = Additions::default();
            let files = program.code_files().iter();
            for file in files.filter(|file| !file.is_declaration_file()) {
                file.root().visit(&mut |node| {
                    found.add(node);
                    Visit::Continue
                });
            }
            found
        })
    }

    /// Whether code somewhere sets a member with this name, on any object.
    pub fn is_set_somewhere(&mut self, member: &str) -> bool {
        self.additions().members.contains(member)
    }

    /// Whether a variable still has what it was declared with.
    pub fn is_constant(&mut self, declaration: Node<'a>) -> bool {
        !declaration.is(K::VariableDeclaration)
            || declaration.combined_flags() & node_flags::CONST != 0
    }

    /// Whether all exports of a module are known.
    pub fn is_module_known(&mut self, module: Symbol<'a>) -> bool {
        if let Some(&known) = self.modules.get(&module) {
            return known;
        }
        // Modules can export each other.
        self.modules.insert(module, true);
        let file = module.declarations().first().map(|node| node.file);
        let is_known = file.is_some_and(|file| self.is_file_known(module, file));
        self.modules.insert(module, is_known);
        is_known
    }

    fn is_file_known(&mut self, module: Symbol<'a>, file: &'a File) -> bool {
        if file.is_declaration_file() {
            return false;
        }
        // A script that finds out itself how to give its exports looks as if it had none.
        if module.module_exports().is_empty() {
            return false;
        }
        let statements = file.root().statements();
        let is_script = !statements.iter().any(|statement| {
            matches!(
                statement.kind(),
                K::ImportDeclaration | K::ExportDeclaration | K::ExportAssignment
            ) || statement.modifier_flags() & modifier_flags::EXPORT != 0
        });
        if is_script || file.is_common_js() {
            return !module.exports().contains_key("export=") && has_plain_exports(file);
        }
        statements.iter().all(|statement| {
            let is_star = statement.is(K::ExportDeclaration) && statement.export_clause().is_none();
            !is_star
                || statement
                    .module_specifier()
                    .and_then(|specifier| self.program.symbol_at(specifier))
                    .is_some_and(|other| self.is_module_known(other))
        })
    }

    /// Whether all members of an object are known.
    pub fn is_known(&mut self, r#type: Type<'a>) -> bool {
        if !r#type.index_infos().is_empty() {
            return false;
        }
        let Some(symbol) = r#type.symbol() else {
            return false;
        };
        let declarations = symbol.declarations();
        !declarations.is_empty()
            && declarations
                .iter()
                .all(|&declaration| self.is_declaration_known(declaration))
    }

    fn is_declaration_known(&mut self, declaration: Node<'a>) -> bool {
        if let Some(&known) = self.declarations.get(&declaration) {
            return known;
        }
        self.declarations.insert(declaration, true);
        let is_known = self.find_out(declaration);
        self.declarations.insert(declaration, is_known);
        is_known
    }

    fn find_out(&mut self, declaration: Node<'a>) -> bool {
        // `Object.assign(promise, methods)` gives more than a promise.
        if declaration.file.is_declaration_file() {
            return false;
        }
        if declaration.is(K::SourceFile) {
            let module = self.program.symbol_at(declaration);
            return module.is_some_and(|module| self.is_module_known(module));
        }
        if declaration.is(K::ObjectLiteralExpression) {
            return self.is_object_known(declaration);
        }
        if is_class_like(declaration) {
            return self.is_class_known(declaration);
        }
        if declaration.kind().is_function_like() {
            return self.are_uses_harmless(declaration);
        }
        false
    }

    fn is_object_known(&mut self, object: Node<'a>) -> bool {
        let is_plain = object.properties().iter().all(|property| {
            !property.is(K::SpreadAssignment)
                && property
                    .name()
                    .is_none_or(|name| !name.is(K::ComputedPropertyName))
        });
        let mut node = outermost(object);
        let mut outer = node.outer();
        let mut is_kept = true;
        // As in `const store = module.exports = { ... }`.
        while outer.is(K::BinaryExpression)
            && outer.operator() == K::EqualsToken
            && outer.right() == node
        {
            let target = outer.left();
            let name = target
                .name()
                .filter(|_| target.is(K::PropertyAccessExpression));
            is_kept &= name.is_some_and(|name| !self.additions().opened.contains(name.text()))
                && (target.code() != "module.exports" || has_plain_exports(object.file));
            node = outermost(outer);
            outer = node.outer();
        }
        is_kept &= match outer.kind() {
            K::VariableDeclaration => self.are_uses_harmless(outer),
            K::PropertyAssignment => {
                let name = outer.name().map_or("", Node::text);
                !self.additions().opened.contains(name)
            }
            K::ReturnStatement
            | K::ArrowFunction
            | K::ExportAssignment
            | K::ExpressionStatement => true,
            _ => false,
        };
        is_plain && is_kept
    }

    /// Whether this is a value in an object that nothing else gets, as in `const api = { store }`.
    fn is_in_known_object(&mut self, value: Node<'a>) -> bool {
        let outer = outermost(value).outer();
        let is_value = outer.is(K::ShorthandPropertyAssignment)
            || outer.is(K::PropertyAssignment) && outer.initializer() == Some(outermost(value));
        // As a name in front of a value, it is something else.
        outer.is(K::PropertyAssignment) && !is_value
            || is_value && self.is_declaration_known(outer.outer())
    }

    fn is_class_known(&mut self, class: Node<'a>) -> bool {
        // In a static block, `this` is the class.
        let mut is_known = true;
        class.visit(&mut |node| {
            if node != class && (is_class_like(node) || node.is(K::FunctionExpression)) {
                return Visit::Skip;
            }
            is_known &= !node.is(K::Decorator)
                && (!node.is(K::ThisKeyword) || is_harmless_this(node))
                && !(node.is(K::PropertyDeclaration)
                    && node
                        .name()
                        .is_some_and(|name| name.is(K::ComputedPropertyName)));
            Visit::Continue
        });
        is_known && self.are_uses_harmless(class) && self.is_base_known(class)
    }

    fn is_base_known(&mut self, class: Node<'a>) -> bool {
        let clauses = class.heritage_clauses();
        let base = clauses.iter().flat_map(|clause| clause.types().iter());
        base.map(|base| self.program.type_at(base.expression()))
            .all(|base| {
                let made = base.construct_signatures().first();
                made.is_some_and(|made| {
                    let instance = made.return_type();
                    !instance.is_any() && self.is_known(instance)
                })
            })
    }

    /// Whether nothing that happens to the name of a declaration can add members.
    pub fn are_uses_harmless(&mut self, declaration: Node<'a>) -> bool {
        let mut names = FxHashSet::default();
        let mut add = |node: Node<'a>| {
            if let Some(name) = node.name().filter(|name| name.is(K::Identifier)) {
                names.insert(name.text());
            }
        };
        add(declaration);
        let outer = outermost(declaration).outer();
        if outer.is(K::VariableDeclaration) {
            add(outer);
        }
        if names.is_empty() {
            // A function that gets it could add members, and a proxy can give any.
            return !matches!(outer.kind(), K::CallExpression | K::NewExpression);
        }
        let symbols: Vec<_> = [declaration, outer]
            .into_iter()
            .filter_map(Node::name)
            .filter_map(|name| self.program.symbol_at(name))
            .collect();
        let additions = self.additions();
        if names.iter().any(|name| additions.objects.contains(name)) {
            return false;
        }
        let mut is_known = true;
        declaration.file.root().visit(&mut |node| {
            if is_known
                && node.is(K::Identifier)
                && names.contains(node.text())
                && !is_harmless(node)
                && !self.is_in_known_object(node)
            {
                let symbol = self.program.symbol_at(node).map(without_alias);
                is_known = symbol.is_some_and(|symbol| !symbols.contains(&symbol));
            }
            Visit::Continue
        });
        is_known
    }
}

/// What a CommonJS module exports as a whole, unless that depends on something.
pub fn whole_of(module: Symbol<'_>) -> Option<Symbol<'_>> {
    let whole = module.exports().get("export=").copied()?;
    let file = module.declarations().first()?.file;
    let nodes = file.root().walk(|_| true);
    let count = nodes
        .filter(|node| {
            node.is(K::BinaryExpression)
                && node.operator() == K::EqualsToken
                && node.left().code() == "module.exports"
        })
        .count();
    (count <= 1).then_some(whole)
}

/// Whether all exports of a CommonJS module are set by their names.
pub fn has_plain_exports(file: &File) -> bool {
    let mut is_plain = true;
    file.root().visit(&mut |node| {
        if node.is(K::Identifier) && matches!(node.text(), "exports" | "module") {
            let whole = outermost(node);
            let outer = whole.outer();
            let is_member = outer.is(K::PropertyAccessExpression);
            let is_name = is_member && outer.expression() != whole;
            let is_property = is_member
                && !is_name
                && (node.text() == "exports"
                    || outer.name().is_some_and(|name| name.text() != "exports"));
            let is_set = |all: Node| {
                let around = outermost(all).outer();
                around.is(K::BinaryExpression)
                    && around.operator() == K::EqualsToken
                    && around.left() == all
            };
            let is_replaced = node.text() == "module" && is_member && !is_name && is_set(outer);
            is_plain &= is_name || is_property || is_replaced || is_defining(outer, whole);
        }
        Visit::Continue
    });
    is_plain
}
