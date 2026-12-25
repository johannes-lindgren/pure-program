//! A program: the files that a `tsconfig.json` names, all that they import, and what TypeScript knows about them.

use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::BTreeMap;
use std::hash::Hash;

use rustc_hash::FxHashMap;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;
use typed_arena::Arena;

use crate::ast::{File, Node};
use crate::batches::Counts;
use crate::session::Session;
use crate::short_numbers::{may_have_long_number, with_short_numbers};
use crate::stack::check_depth;
use crate::symbols::{Symbol, SymbolData};
use crate::system::System;
use crate::types::{Signature, SignatureData, Type, TypeData};
use crate::wire::{
    FileReference, Handle, SignatureResponse, SymbolId, SymbolResponse, TypeResponse, number,
};

/// Keeps everything that programs give, for as long as it lives.
#[derive(Default)]
pub struct Store<'a> {
    pub(crate) files: Arena<File>,
    pub(crate) symbols: Arena<SymbolData<'a>>,
    pub(crate) types: Arena<TypeData<'a>>,
    pub(crate) signatures: Arena<SignatureData<'a>>,
    pub(crate) references: Arena<FileReference<'static>>,
    programs: Arena<Program<'a>>,
}

/// Answers that are remembered.
pub struct Memory<Key, Answer>(RefCell<FxHashMap<Key, Answer>>);

impl<Key, Answer> Default for Memory<Key, Answer> {
    fn default() -> Self {
        Self(RefCell::default())
    }
}

impl<Key: Eq + Hash, Answer: Clone> Memory<Key, Answer> {
    pub fn known(&self, key: &Key) -> Option<Answer> {
        check_depth();
        self.0.borrow().get(key).cloned()
    }

    pub fn is_known(&self, key: &Key) -> bool {
        self.0.borrow().contains_key(key)
    }

    pub fn know(&self, key: Key, answer: Answer) {
        self.0.borrow_mut().insert(key, answer);
    }

    /// `ask` can ask other questions of the same kind.
    pub fn get(&self, key: Key, ask: impl FnOnce() -> Answer) -> Answer {
        if let Some(known) = self.known(&key) {
            return known;
        }
        let answer = ask();
        self.know(key, answer.clone());
        answer
    }
}

/// A question that TypeScript does not answer is a panic. Whoever asks for facts
/// about the code has to catch it, and take those facts as unknown.
pub struct Program<'a> {
    pub(crate) store: &'a Store<'a>,
    session: Session,
    snapshot: u64,
    /// The start of each question, which says what program it is about.
    prefix: String,
    file_names: Vec<String>,
    options: serde_json::Value,
    texts: BTreeMap<String, String>,
    all_file_names: OnceCell<Vec<String>>,
    code_files: OnceCell<Vec<&'a File>>,
    files: Memory<String, Option<&'a File>>,
    pub(crate) references: Memory<u64, &'a FileReference<'static>>,
    pub(crate) symbols: Memory<SymbolId, Symbol<'a>>,
    pub(crate) types: Memory<u32, Type<'a>>,
    pub(crate) signatures: Memory<u32, Signature<'a>>,

    pub(crate) names_at: Memory<Node<'a>, Option<Symbol<'a>>>,
    pub(crate) symbols_at: Memory<Node<'a>, Option<Symbol<'a>>>,
    pub(crate) types_at: Memory<Node<'a>, Type<'a>>,
    pub(crate) signatures_at: Memory<Node<'a>, Signature<'a>>,
    pub(crate) declared_signatures: Memory<Node<'a>, Option<Signature<'a>>>,
    pub(crate) contextual_types: Memory<Node<'a>, Option<Type<'a>>>,
    contextual_types_of_arguments: Memory<(Node<'a>, usize), Option<Type<'a>>>,
    pub(crate) shorthand_symbols: Memory<Node<'a>, Option<Symbol<'a>>>,
    pub(crate) types_of_symbols_at: Memory<(Symbol<'a>, Node<'a>), Type<'a>>,
    pub(crate) is_assignable: Memory<(Type<'a>, Type<'a>), bool>,
    pub(crate) properties: Memory<(Type<'a>, String), Option<Symbol<'a>>>,
    pub(crate) modules: Memory<String, Option<Symbol<'a>>>,
    metadata: Memory<String, FileMetadata>,
    constants: Memory<&'static str, Type<'a>>,
    pub(crate) counts: Counts,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FileMetadata {
    pub is_default_library: bool,
    pub is_from_external_library: bool,
}

/// An error of TypeScript itself.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Diagnostic {
    #[serde(default, deserialize_with = "name_unless_empty")]
    pub file_name: Option<String>,
    #[serde(default, deserialize_with = "position")]
    pub pos: u32,
    #[serde(default, deserialize_with = "position")]
    pub end: u32,
    pub text: String,
    pub code: u32,
}

/// The name is empty if an error is not about a file.
fn name_unless_empty<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let name = Option::<String>::deserialize(deserializer)?;
    Ok(name.filter(|name| !name.is_empty()))
}

/// TypeScript says -1 if an error is not about a place in a file.
fn position<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
    i64::deserialize(deserializer).map(|position| u32::try_from(position).unwrap_or(0))
}

/// Where an import in the files of a folder leads, for [`Program::of_files`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolution {
    pub module_name: String,
    pub containing_directory: String,
    /// For `import` or `require`, if those lead to different files.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolution_mode: Option<u32>,
    pub result: ResolutionResult,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolutionResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resolved_file_name: Option<String>,
}

/// The file that an import leads to.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ResolvedModule {
    pub resolved_file_name: String,
    pub is_external_library_import: bool,
    pub extension: String,
    pub package_id: Option<PackageId>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct PackageId {
    pub name: String,
    pub version: String,
}

#[derive(Deserialize)]
struct Snapshot {
    snapshot: u64,
    projects: Vec<Project>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Project {
    handle: u64,
    parsed_command_line: ParsedCommandLine,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ParsedCommandLine {
    #[serde(default)]
    file_names: Vec<String>,
    #[serde(default)]
    options: serde_json::Value,
}

/// The results in a batch, and where to go on if they did not fit.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Batch<'j> {
    #[serde(borrow)]
    responses: Vec<BatchResponse<'j>>,
    #[serde(default)]
    continuation_token: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct BatchResponse<'j> {
    /// Missing if TypeScript has a fault, and `null` if the answer is that there is nothing.
    #[serde(borrow, default, deserialize_with = "also_null")]
    result: Option<&'j RawValue>,
}

fn also_null<'j, D: Deserializer<'j>>(value: D) -> Result<Option<&'j RawValue>, D::Error> {
    Deserialize::deserialize(value).map(Some)
}

/// As JSON.
pub(crate) fn quote(text: &str) -> String {
    serde_json::to_string(text).expect("a text can always be written")
}

/// Reads an answer. Another format than expected is a fault, and not a fact about the code.
pub(crate) fn parse<'j, Answer: Deserialize<'j>>(method: &str, answer: &'j [u8]) -> Answer {
    serde_json::from_slice(answer)
        .unwrap_or_else(|error| panic!("TypeScript answers `{method}` in an unknown way: {error}"))
}

impl<'a> Program<'a> {
    /// Opens the project of a `tsconfig.json`. `texts` count instead of what is on the disk.
    pub fn open(
        store: &'a Store<'a>,
        session: &Session,
        config_file: &str,
        texts: BTreeMap<String, String>,
    ) -> Result<&'a Self, String> {
        let question = serde_json::json!({ "openProjects": [config_file] });
        Self::create(store, session, question, texts)
            .map_err(|error| format!("TypeScript cannot open {config_file}: {error}"))
    }

    /// A program of these files, and all that they import. `resolutions` says where each import leads.
    pub fn of_files(
        store: &'a Store<'a>,
        session: &Session,
        roots: &[String],
        options: &serde_json::Value,
        resolutions: &[Resolution],
        texts: BTreeMap<String, String>,
    ) -> Result<&'a Self, String> {
        let resolver = serde_json::json!({ "compilerOptions": options, "moduleResolutions": { "fallback": "unresolved", "entries": resolutions } });
        let resolver: u64 = serde_json::from_slice(
            &session.request("createModuleResolver", &resolver.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        let question = serde_json::json!({ "createPrograms": [{ "rootFiles": roots, "compilerOptions": options, "options": { "moduleResolver": resolver } }] });
        Self::create(store, session, question, texts)
    }

    /// Creates a program in which the syntax tree of each file can be read.
    fn create(
        store: &'a Store<'a>,
        session: &Session,
        question: serde_json::Value,
        mut texts: BTreeMap<String, String>,
    ) -> Result<&'a Self, String> {
        for text in texts.values_mut() {
            if let Cow::Owned(safe) = with_short_numbers(text) {
                *text = safe;
            }
        }
        let program = Self::create_from(store, session, question.clone(), texts)?;
        let changed: BTreeMap<_, _> = program
            .own_file_names()
            .filter(|&name| !program.texts.contains_key(name) && may_have_long_number(name))
            .filter_map(|name| {
                let text = System::read_file(name)?;
                match with_short_numbers(&text) {
                    Cow::Owned(safe) => Some((name.to_owned(), safe)),
                    Cow::Borrowed(_) => None,
                }
            })
            .collect();
        if changed.is_empty() {
            return Ok(program);
        }
        let texts = program.texts.clone().into_iter().chain(changed).collect();
        Self::create_from(store, session, question, texts)
    }

    fn create_from(
        store: &'a Store<'a>,
        session: &Session,
        mut question: serde_json::Value,
        texts: BTreeMap<String, String>,
    ) -> Result<&'a Self, String> {
        if !texts.is_empty() {
            question["fileSystem"] = serde_json::json!({ "kind": "layer", "files": texts });
        }
        let answer = session.request("createSnapshot", &question.to_string())?;
        Self::read(store, session, &answer, texts)
    }

    /// The same program with other code in some files. Only those are read again, but what is
    /// known about types starts from nothing. Call [`Program::release`] when it is not needed any more.
    pub fn with_changes(&self, changes: BTreeMap<String, String>) -> Result<&'a Self, String> {
        let question = serde_json::json!({
            "snapshot": self.snapshot,
            "changes": { "fileSystem": { "kind": "layer", "files": changes }, "ensurePrograms": true },
        });
        let answer = self
            .session
            .request("updateSnapshot", &question.to_string())?;
        let texts = self.texts.clone().into_iter().chain(changes).collect();
        Self::read(self.store, &self.session, &answer, texts)
    }

    /// Lets TypeScript forget this program. Nothing can be asked about it afterwards.
    pub fn release(&self) {
        self.request("release", &format!(r#"{{"snapshot":{}}}"#, self.snapshot));
    }

    fn read(
        store: &'a Store<'a>,
        session: &Session,
        answer: &[u8],
        texts: BTreeMap<String, String>,
    ) -> Result<&'a Self, String> {
        let Snapshot { snapshot, projects } =
            serde_json::from_slice(answer).map_err(|error| error.to_string())?;
        let project = projects.into_iter().next().ok_or("there is no project")?;
        Ok(store.programs.alloc(Self {
            store,
            session: session.clone(),
            snapshot,
            prefix: format!(r#"{{"snapshot":{snapshot},"project":{}"#, project.handle),
            file_names: project.parsed_command_line.file_names,
            options: project.parsed_command_line.options,
            texts,
            all_file_names: OnceCell::new(),
            code_files: OnceCell::new(),
            files: Memory::default(),
            references: Memory::default(),
            symbols: Memory::default(),
            types: Memory::default(),
            signatures: Memory::default(),
            names_at: Memory::default(),
            symbols_at: Memory::default(),
            types_at: Memory::default(),
            signatures_at: Memory::default(),
            declared_signatures: Memory::default(),
            contextual_types: Memory::default(),
            contextual_types_of_arguments: Memory::default(),
            shorthand_symbols: Memory::default(),
            types_of_symbols_at: Memory::default(),
            is_assignable: Memory::default(),
            properties: Memory::default(),
            modules: Memory::default(),
            metadata: Memory::default(),
            constants: Memory::default(),
            counts: Counts::default(),
        }))
    }

    /// The files that the config includes.
    pub fn file_names(&self) -> &[String] {
        &self.file_names
    }

    pub fn options(&self) -> &serde_json::Value {
        &self.options
    }

    /// Asks a question about this program. `fields` are the rest of it, each after a comma.
    pub(crate) fn ask(&self, method: &str, fields: &str) -> Vec<u8> {
        self.request(method, &self.question(fields))
    }

    fn question(&self, fields: &str) -> String {
        format!("{}{fields}}}", self.prefix)
    }

    /// Asks a question that says itself what it is about.
    pub(crate) fn request(&self, method: &str, content: &str) -> Vec<u8> {
        self.session
            .request(method, content)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    /// Asks one kind of question about many things. Gives nothing if TypeScript cannot
    /// answer one of them, so that each can still be asked by itself.
    pub(crate) fn ask_together(
        &self,
        method: &str,
        fields: impl Iterator<Item = String>,
        mut answer: impl FnMut(usize, &RawValue),
    ) {
        let method = quote(method);
        let requests: Vec<String> = fields
            .map(|fields| {
                format!(
                    r#"{{"method":{method},"params":{}}}"#,
                    self.question(&fields)
                )
            })
            .collect();
        if requests.is_empty() {
            return;
        }
        let mut content = format!(r#"{{"requests":[{}]}}"#, requests.join(","));
        let mut index = 0;
        loop {
            let Ok(bytes) = self.session.request("batchRequests", &content) else {
                return;
            };
            let Batch {
                responses,
                continuation_token,
            } = parse("batchRequests", &bytes);
            for BatchResponse { result } in responses {
                if let Some(result) = result {
                    answer(index, result);
                }
                index += 1;
            }
            let Some(token) = continuation_token else {
                return;
            };
            content = format!(r#"{{"requests":[],"continuationToken":{token}}}"#);
        }
    }

    pub fn file(&self, name: &str) -> Option<&'a File> {
        self.files.get(name.to_owned(), || {
            let answer = self.ask("getSourceFile", &format!(r#","file":{}"#, quote(name)));
            // An empty answer stands for no file.
            (!answer.is_empty()).then(|| {
                &*self
                    .store
                    .files
                    .alloc(File::new(answer).unwrap_or_else(|error| panic!("{name}: {error}")))
            })
        })
    }

    /// The names of all files, also those of libraries and of TypeScript itself.
    pub fn all_file_names(&self) -> &[String] {
        self.all_file_names
            .get_or_init(|| parse("getSourceFileNames", &self.ask("getSourceFileNames", "")))
    }

    /// Those that do not belong to TypeScript's standard library.
    pub fn own_file_names(&self) -> impl Iterator<Item = &str> {
        self.all_file_names()
            .iter()
            .map(String::as_str)
            .filter(|name| !is_standard(name))
    }

    /// Those with code, not only types.
    pub fn code_files(&self) -> &[&'a File] {
        self.code_files.get_or_init(|| {
            self.all_file_names()
                .iter()
                .filter(|name| !is_declaration_name(name))
                .filter_map(|name| self.file(name))
                .collect()
        })
    }

    /// The text of a file, without its syntax if that was not read yet.
    pub fn text_of(&self, name: &str) -> String {
        if let Some(text) = self.texts.get(name) {
            return text.clone();
        }
        if let Some(Some(file)) = self.files.known(&name.to_owned()) {
            return file.text.as_str().to_owned();
        }
        System::read_file(name)
            .or_else(|| self.file(name).map(|file| file.text.as_str().to_owned()))
            .unwrap_or_default()
    }

    pub fn metadata(&self, file: &File) -> FileMetadata {
        self.metadata.get(file.file_name.clone(), || {
            parse(
                "getSourceFileMetadata",
                &self.ask(
                    "getSourceFileMetadata",
                    &format!(r#","file":{}"#, quote(&file.file_name)),
                ),
            )
        })
    }

    /// Everything that TypeScript finds wrong.
    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        let mut found = self.setup_diagnostics();
        found.extend(self.diagnostics_from(&["getSemanticDiagnostics"]));
        found
    }

    /// What is wrong before types matter: in the `tsconfig.json`, the syntax, and with content mappers.
    pub fn setup_diagnostics(&self) -> Vec<Diagnostic> {
        self.diagnostics_from(&[
            "getConfigFileParsingDiagnostics",
            "getProgramDiagnostics",
            "getGlobalDiagnostics",
            "getSyntacticDiagnostics",
        ])
    }

    /// The type errors of one file.
    pub fn type_errors_in(&self, file: &File) -> Vec<Diagnostic> {
        let method = "getSemanticDiagnostics";
        let files = format!(r#","files":[{}]"#, quote(&file.file_name));
        parse::<Option<Vec<Diagnostic>>>(method, &self.ask(method, &files)).unwrap_or_default()
    }

    fn diagnostics_from(&self, methods: &[&str]) -> Vec<Diagnostic> {
        methods
            .iter()
            .flat_map(|&method| {
                parse::<Option<Vec<Diagnostic>>>(method, &self.ask(method, "")).unwrap_or_default()
            })
            .collect()
    }

    /// The file that TypeScript found for a text such as `"./name"` in an import.
    pub fn resolved_module(&self, specifier: Node<'a>) -> Option<ResolvedModule> {
        let method = "getResolvedModuleFromModuleSpecifier";
        parse(
            method,
            &self.ask(
                method,
                &format!(r#","moduleSpecifier":{}"#, location(specifier)),
            ),
        )
    }

    /// The place in the code that TypeScript names in an answer.
    pub(crate) fn resolve(&self, handle: &str) -> Option<Node<'a>> {
        let Handle {
            index,
            kind,
            file: id,
            path,
        } = Handle::parse(handle);
        // The path can be in lower case, where that makes no difference.
        let name = self
            .references
            .known(&id)
            .map_or(path, |reference| &*reference.file_name);
        let file = self.file(name).or_else(|| self.file(path))?;
        assert_eq!(
            file.id, id,
            "{name} is another version than TypeScript means"
        );
        Some(
            file.node_of_kind(index, kind)
                .unwrap_or_else(|| panic!("TypeScript names a declaration that is not in {name}")),
        )
    }

    pub(crate) fn symbol(&'a self, response: SymbolResponse<'_>) -> Symbol<'a> {
        let id = response.id();
        self.symbols.get(id, || {
            let file = response.reference.file.clone().map(|file| {
                let id = number(&file.node_id);
                self.references
                    .get(id, || self.store.references.alloc(file.into_owned()))
            });
            Symbol::new(
                self.store
                    .symbols
                    .alloc(SymbolData::new(self, response, file)),
            )
        })
    }

    pub(crate) fn r#type(&'a self, response: TypeResponse<'_>) -> Type<'a> {
        self.types.get(response.id, || {
            Type::new(self.store.types.alloc(TypeData::new(self, response)))
        })
    }

    pub(crate) fn signature(&'a self, response: SignatureResponse<'_>) -> Signature<'a> {
        self.signatures.get(response.id, || {
            Signature::new(
                self.store
                    .signatures
                    .alloc(SignatureData::new(self, response)),
            )
        })
    }

    pub(crate) fn ask_symbol(&'a self, method: &str, fields: &str) -> Option<Symbol<'a>> {
        parse::<Option<SymbolResponse<'_>>>(method, &self.ask(method, fields))
            .map(|found| self.symbol(found))
    }

    pub(crate) fn ask_symbols(&'a self, method: &str, fields: &str) -> Vec<Symbol<'a>> {
        let answer = self.ask(method, fields);
        parse::<Option<Vec<SymbolResponse<'_>>>>(method, &answer)
            .into_iter()
            .flatten()
            .map(|found| self.symbol(found))
            .collect()
    }

    pub(crate) fn ask_type(&'a self, method: &str, fields: &str) -> Option<Type<'a>> {
        parse::<Option<TypeResponse<'_>>>(method, &self.ask(method, fields))
            .map(|found| self.r#type(found))
    }

    /// For questions that always have an answer.
    pub(crate) fn ask_some_type(&'a self, method: &str, fields: &str) -> Type<'a> {
        self.ask_type(method, fields)
            .unwrap_or_else(|| panic!("TypeScript has no answer to `{method}`"))
    }

    pub(crate) fn ask_types(&'a self, method: &str, fields: &str) -> Vec<Type<'a>> {
        let answer = self.ask(method, fields);
        parse::<Option<Vec<TypeResponse<'_>>>>(method, &answer)
            .into_iter()
            .flatten()
            .map(|found| self.r#type(found))
            .collect()
    }

    fn constant(&'a self, method: &'static str) -> Type<'a> {
        self.constants
            .get(method, || self.ask_some_type(method, ""))
    }

    pub fn any_type(&'a self) -> Type<'a> {
        self.constant("getAnyType")
    }

    pub fn never_type(&'a self) -> Type<'a> {
        self.constant("getNeverType")
    }

    pub fn number_type(&'a self) -> Type<'a> {
        self.constant("getNumberType")
    }

    pub fn string_type(&'a self) -> Type<'a> {
        self.constant("getStringType")
    }

    pub fn undefined_type(&'a self) -> Type<'a> {
        self.constant("getUndefinedType")
    }

    /// What a name stands for at some place. `meaning` are the flags of the symbols that count.
    pub fn resolve_name(
        &'a self,
        name: &str,
        at: Option<Node<'a>>,
        meaning: u32,
        exclude_globals: bool,
    ) -> Option<Symbol<'a>> {
        let place = at
            .map(|node| format!(r#","location":{}"#, location(node)))
            .unwrap_or_default();
        self.ask_symbol(
            "resolveName",
            &format!(
                r#","name":{},"meaning":{meaning},"excludeGlobals":{exclude_globals}{place}"#,
                quote(name)
            ),
        )
    }

    /// What a file exports.
    pub(crate) fn module_of(&'a self, file_name: &str) -> Option<Symbol<'a>> {
        self.modules.get(file_name.to_owned(), || {
            self.ask_symbol(
                "getSymbolOfSourceFile",
                &format!(r#","file":{}"#, quote(file_name)),
            )
        })
    }

    /// The symbol that `value` gets in `{ value }`.
    pub fn shorthand_value_symbol(&'a self, node: Node<'a>) -> Option<Symbol<'a>> {
        self.shorthand_symbols.get(node, || {
            self.ask_symbol("getShorthandAssignmentValueSymbol", &at(node))
        })
    }

    /// The signature of a function where it is declared.
    pub fn signature_of(&'a self, declaration: Node<'a>) -> Option<Signature<'a>> {
        self.declared_signatures.get(declaration, || {
            if declaration.is_made() {
                return None;
            }
            let method = "getSignatureFromDeclaration";
            parse::<Option<SignatureResponse<'_>>>(method, &self.ask(method, &at(declaration)))
                .map(|found| self.signature(found))
        })
    }

    /// The type that is expected at this place.
    pub fn contextual_type(&'a self, node: Node<'a>) -> Option<Type<'a>> {
        self.contextual_types
            .get(node, || self.ask_type("getContextualType", &at(node)))
    }

    /// The type that is expected of an argument, from 0.
    pub fn contextual_type_of_argument(
        &'a self,
        call: Node<'a>,
        position: usize,
    ) -> Option<Type<'a>> {
        self.contextual_types_of_arguments
            .get((call, position), || {
                self.ask_type(
                    "getContextualTypeForArgument",
                    &format!(r#"{},"index":{position}"#, at(call)),
                )
            })
    }

    pub fn is_assignable(&'a self, from: Type<'a>, to: Type<'a>) -> bool {
        let method = "isTypeAssignableTo";
        self.is_assignable.get((from, to), || {
            parse(
                method,
                &self.ask(
                    method,
                    &format!(r#","source":{},"target":{}"#, from.id(), to.id()),
                ),
            )
        })
    }
}

/// How questions name a node.
pub(crate) fn location(node: Node<'_>) -> String {
    format!(r##""{}.#{}""##, node.index(), node.file.id)
}

pub(crate) fn at(node: Node<'_>) -> String {
    format!(r#","location":{}"#, location(node))
}

fn is_standard(name: &str) -> bool {
    name.contains("/@typescript/typescript-") && name.rsplit('/').nth(1) == Some("lib")
}

/// `.d.ts`, `.d.mts` and `.d.css.ts`.
pub(crate) fn is_declaration_name(name: &str) -> bool {
    let base = name.rsplit('/').next().unwrap_or(name);
    let Some((stem, extension)) = base.rsplit_once('.') else {
        return false;
    };
    let is_declaration = |stem: &str| {
        stem.ends_with(".d")
            || stem
                .rsplit_once('.')
                .is_some_and(|(first, _)| first.ends_with(".d"))
    };
    matches!(extension, "ts" | "mts" | "cts") && is_declaration(stem)
}
