//! Files of Vue, as far as needed to know what importing them does.
//!
//! TypeScript cannot read these files. So it gets the scripts as files of their
//! own, `Button.vue.ts`. Most of them only have a `<script setup>`. That runs for
//! each component that is created, and only its imports run when the file is imported.

use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use pure_typescript::{File, Files, Memory, Node, Resolver, ScriptKind, SyntaxKind as K, System};
use regex::Regex;
use rustc_hash::FxHashMap;

use crate::context::Context;
use crate::paths::{folder_of, join};
use crate::syntax::{is_function_literal, unwrap};

pub fn is_vue_file(file_name: &str) -> bool {
    file_name.ends_with(".vue")
}

/// Scripts that TypeScript was given as files of their own.
#[derive(Clone, Debug)]
pub struct VueScript {
    /// The `.vue` file, with all of its text.
    pub file_name: String,
    pub text: String,
    /// Without `lang="ts"`, nobody wrote types.
    pub is_typescript: bool,
}

/// By the name that TypeScript knows them by.
pub type VueScripts = FxHashMap<String, VueScript>;

#[derive(Default)]
pub struct VueMemory<'a> {
    scripts: VueScripts,
    /// The whole text of each file that was read without types, by its scripts.
    texts: RefCell<FxHashMap<Node<'a>, String>>,
    files: Memory<String, &'a File>,
    resolver: OnceCell<Resolver>,
}

impl VueMemory<'_> {
    pub fn with(scripts: VueScripts) -> Self {
        Self {
            scripts,
            ..Self::default()
        }
    }
}

/// One `<script>`, by the bytes in the text of the file.
struct Script<'t> {
    range: Range<usize>,
    is_setup: bool,
    language: Option<&'t str>,
}

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("the pattern is valid")
}

static SCRIPT: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r#"(?m)^<script(?-u:\b)((?:"[^"]*"|'[^']*'|[^>"'])*)>((?s:.*?))</script\s*>"#)
});
static SETUP: LazyLock<Regex> = LazyLock::new(|| pattern(r"\ssetup(?:\s|=|$)"));
static LANGUAGE: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"\slang\s*=\s*["']?([A-Za-z0-9_]+)"#));
static DEFAULT_EXPORT: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"(?m)^\s*export\s+(?:default\b|\{[^}]*\bas\s+default\b)"));

fn scripts_in(text: &str) -> Vec<Script<'_>> {
    SCRIPT
        .captures_iter(text)
        .filter_map(|found| {
            let attributes = found.get(1)?.as_str();
            Some(Script {
                range: found.get(2)?.range(),
                is_setup: SETUP.is_match(attributes),
                language: LANGUAGE
                    .captures(attributes)
                    .and_then(|found| found.get(1))
                    .map(|language| language.as_str()),
            })
        })
        .collect()
}

/// The scripts in a file. Everything else becomes white space, to keep the positions.
fn only_scripts(text: &str) -> String {
    let mut only = String::with_capacity(text.len());
    let mut end = 0;
    let add_blank = |only: &mut String, text: &str| {
        for character in text.chars() {
            match character {
                '\r' | '\n' => only.push(character),
                _ => only.extend(std::iter::repeat_n(' ', character.len_utf16())),
            }
        }
    };
    for script in scripts_in(text) {
        add_blank(&mut only, &text[end..script.range.start]);
        only.push_str(&text[script.range.clone()]);
        end = script.range.end;
    }
    add_blank(&mut only, &text[end..]);
    only
}

/// Whether the code at this position runs for each component, and not on import.
fn is_in_setup(text: &str, position: u32) -> bool {
    let position_of = |byte: usize| text[..byte].encode_utf16().count() as u32;
    scripts_in(text).iter().any(|script| {
        script.is_setup
            && position >= position_of(script.range.start)
            && position < position_of(script.range.end)
    })
}

/// What TypeScript should read for a `.vue` file: its scripts, and the component that others can import.
fn script_for(file_name: &str, texts: &BTreeMap<String, String>) -> (String, String, VueScript) {
    let text = texts.get(file_name).cloned();
    let text = text
        .or_else(|| System::read_file(file_name))
        .unwrap_or_default();
    let scripts = scripts_in(&text);
    let is_tsx = scripts
        .iter()
        .any(|script| matches!(script.language, Some("tsx" | "jsx")));
    let is_typescript = scripts
        .iter()
        .all(|script| matches!(script.language, Some("ts" | "tsx")));
    let has_default = scripts
        .iter()
        .any(|script| !script.is_setup && DEFAULT_EXPORT.is_match(&text[script.range.clone()]));
    let mut code = only_scripts(&text);
    if !has_default {
        // What the component is depends on the template too, which TypeScript cannot read.
        code.push_str("\nexport default {} as import(\"vue\").DefineComponent<{}, {}, any>;\n");
    }
    let name = format!("{file_name}.{}", if is_tsx { "tsx" } else { "ts" });
    let script = VueScript {
        file_name: file_name.to_owned(),
        text,
        is_typescript,
    };
    (name, code, script)
}

fn add_vue_files(folder: &str, found: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = format!("{}/{name}", folder.trim_end_matches('/'));
        match entry.file_type() {
            Ok(kind) if kind.is_dir() && name != "node_modules" && !name.starts_with('.') => {
                add_vue_files(&path, found);
            }
            Ok(kind) if kind.is_file() && is_vue_file(&name) => found.push(path),
            _ => {}
        }
    }
}

/// The scripts that a project can import, and their texts, by the name that TypeScript finds them by.
/// `written` are texts of files that count instead of what is on the disk.
pub fn vue_scripts(
    config_file: &str,
    written: &BTreeMap<String, String>,
) -> (VueScripts, BTreeMap<String, String>) {
    let own = folder_of(config_file);
    let folders: Vec<&str> = std::iter::successors(Some(own), |&folder| {
        Some(folder_of(folder)).filter(|&outer| outer != folder)
    })
    .collect();
    let has = |folder: &str, name: &str| std::path::Path::new(folder).join(name).exists();
    if !folders.iter().any(|folder| has(folder, "node_modules/vue")) {
        return Default::default();
    }
    // A project can import components from the others in its repository.
    let root = folders
        .iter()
        .find(|folder| has(folder, ".git") || has(folder, "pnpm-workspace.yaml"))
        .unwrap_or(&own);
    let mut files = vec![];
    add_vue_files(root, &mut files);
    let (mut scripts, mut texts) = (VueScripts::default(), BTreeMap::new());
    for (name, code, script) in files.iter().map(|file| script_for(file, written)) {
        if !System::file_exists(&name) {
            texts.insert(name.clone(), code);
        }
        scripts.insert(name, script);
    }
    (scripts, texts)
}

/// TypeScript looks for `Button.vue.ts`, so pretend that this is the name of `Button.vue`.
struct VueFiles;

impl Files for VueFiles {
    fn exists(&self, path: &str) -> bool {
        match path.strip_suffix(".ts") {
            Some(name) if is_vue_file(name) => System::file_exists(name),
            _ => System::file_exists(path),
        }
    }

    fn read(&self, path: &str) -> Option<String> {
        System::read_file(path)
    }
}

impl<'a> Context<'a> {
    /// Whether this was read without the program, and so has no types.
    pub fn is_untyped(self, file: &'a File) -> bool {
        self.shared.vue.texts.borrow().contains_key(&file.root())
    }

    /// The name of the file that somebody wrote.
    pub fn written_name<'n>(self, file_name: &'n str) -> &'n str
    where
        'a: 'n,
    {
        self.vue_script(file_name)
            .map_or(file_name, |script| &script.file_name)
    }

    /// What a file was made of, if TypeScript got it as a file of its own.
    pub fn vue_script(self, file_name: &str) -> Option<&'a VueScript> {
        self.shared.vue.scripts.get(file_name)
    }

    /// Finds the file for `import Button from "./Button.vue"`, also with an alias from the tsconfig.
    pub fn resolve_vue_file(self, specifier: &str, from_file: &str) -> Option<String> {
        let folder = folder_of(from_file);
        if specifier.starts_with('.') {
            return Some(join(folder, specifier)).filter(|path| System::file_exists(path));
        }
        let shared = self.shared;
        let resolver = shared.vue.resolver.get_or_init(|| {
            shared
                .session
                .with_files(Box::new(VueFiles))
                .and_then(|session| Resolver::new(&session, shared.main_options))
                .unwrap_or_else(|error| panic!("{error}"))
        });
        let found = resolver.resolve(specifier, folder, None)?;
        let name = found.resolved_file_name.strip_suffix(".ts")?;
        is_vue_file(name).then(|| name.to_owned())
    }

    /// The scripts of a file for which TypeScript has none.
    pub fn read_vue_file(self, file_name: &str) -> &'a File {
        let shared = self.shared;
        shared.vue.files.get(file_name.to_owned(), || {
            let text = System::read_file(file_name).unwrap_or_default();
            let file = shared
                .session
                .parse(
                    shared.store,
                    file_name,
                    &only_scripts(&text),
                    Some(ScriptKind::Tsx),
                )
                .unwrap_or_else(|error| panic!("{error}"));
            shared.vue.texts.borrow_mut().insert(file.root(), text);
            file
        })
    }

    /// Whether a statement in the scripts of a `.vue` file runs for each component.
    pub fn is_setup_code(self, statement: Node<'a>) -> bool {
        if statement.is(K::ImportDeclaration) {
            return false;
        }
        let file = statement.file;
        let texts = self.shared.vue.texts.borrow();
        let script = self.shared.vue.scripts.get(&file.file_name);
        texts
            .get(&file.root())
            .or(script.map(|script| &script.text))
            .is_some_and(|text| is_in_setup(text, statement.start()))
    }
}

/// Whether a function that is imported is listed as pure in the settings, by the import path and its name.
type IsTrusted<'t> = &'t dyn Fn(&str, &str) -> bool;

/// Whether a statement without types can be seen to do nothing, such as `export default { ... }`.
pub fn is_plain_definition(statement: Node, is_trusted: IsTrusted) -> bool {
    match statement.kind() {
        K::ExportAssignment => is_plain(statement.expression(), is_trusted),
        K::VariableStatement => statement
            .declaration_list()
            .declarations()
            .iter()
            .filter_map(Node::initializer)
            .all(|value| is_plain(value, is_trusted)),
        _ => false,
    }
}

fn is_plain(expression: Node, is_trusted: IsTrusted) -> bool {
    let node = unwrap(expression);
    if is_function_literal(node) || node.is(K::Identifier) || node.kind().is_literal_expression() {
        return true;
    }
    match node.kind() {
        K::TrueKeyword | K::FalseKeyword | K::NullKeyword => true,
        K::ArrayLiteralExpression => node
            .elements()
            .iter()
            .all(|element| is_plain(element, is_trusted)),
        K::ObjectLiteralExpression => node.properties().iter().all(|property| {
            !property.is(K::PropertyAssignment)
                || property
                    .initializer()
                    .is_none_or(|value| is_plain(value, is_trusted))
        }),
        K::CallExpression => {
            let callee = node.expression();
            callee.is(K::Identifier)
                && imported_name(node.file, callee.text())
                    .is_some_and(|(specifier, name)| is_trusted(specifier, name))
                && node
                    .arguments()
                    .iter()
                    .all(|argument| is_plain(argument, is_trusted))
        }
        _ => false,
    }
}

/// Where a name in a file comes from, if that is `import { name } from "module"`.
fn imported_name<'a>(file: &'a File, local: &str) -> Option<(&'a str, &'a str)> {
    file.root().statements().iter().find_map(|statement| {
        if !statement.is(K::ImportDeclaration) {
            return None;
        }
        let specifier = statement
            .module_specifier()
            .filter(|specifier| specifier.is(K::StringLiteral))?;
        let bindings = statement
            .import_clause()?
            .named_bindings()
            .filter(|bindings| bindings.is(K::NamedImports))?;
        let element = bindings
            .elements()
            .iter()
            .find(|element| element.name().is_some_and(|name| name.text() == local))?;
        let name = element.property_name().or(element.name())?;
        Some((specifier.text(), name.text()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "<template>é😀</template>\n<script lang=\"ts\">\nexport default {};\n</script>\n<script setup lang='ts'>\nf();\n</script>";

    #[test]
    fn keeps_the_positions_of_scripts() {
        let only = only_scripts(FILE);
        assert_eq!(only.encode_utf16().count(), FILE.encode_utf16().count());
        assert!(only.trim_start().starts_with("export default {};"));
        assert!(!only.contains("template"));
    }

    #[test]
    fn finds_what_runs_for_each_component() {
        let position = |code: &str| {
            let byte = FILE.find(code).expect("it is there");
            FILE[..byte].encode_utf16().count() as u32
        };
        assert!(is_in_setup(FILE, position("f()")));
        assert!(!is_in_setup(FILE, position("export")));
        assert_eq!(scripts_in(FILE)[1].language, Some("ts"));
    }
}
