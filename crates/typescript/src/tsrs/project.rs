//! A project that all threads share: its files, and one type checker for each thread.

use std::collections::BTreeMap;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;

use rustc_hash::FxHashMap;
use tsrs_api_codec::{NodeIndexTable, encode_source_file, set_source_file_id};
use tsrs_ast::{Kind as RawKind, Node as RawNode, SourceFile, get_node_id};
use tsrs_checker::{Checker, new_checker};
use tsrs_compiler::{CheckerHandle, Program as RawProgram, ProgramOptions, new_program};
use tsrs_core::arena::Region;
use tsrs_core::context::Context;
use tsrs_core::{CompilerOptions, P, Tristate, tspath};
use tsrs_tsoptions::{ParsedCommandLine, gojson};

use super::host::{ConfigHost, Host, MadeTexts, Texts, files_with};
use super::resolutions::Resolutions;
use crate::ast::File;
use crate::program::Resolution;
use crate::record::is_recording;
use crate::stack::spawn_deep;
use crate::system::to_slashes;

/// Bytes that a checker needs at least.
const REGION: usize = 1 << 20;

/// The nodes of tsrs for a file, by their number in ours.
pub(crate) struct Tree {
    pub source: P<SourceFile>,
    nodes: NodeIndexTable,
    /// How many nodes `index` looked at.
    seen: AtomicUsize,
}

/// `NodeIndexTable::get_index` sorts all nodes of a file at the first question. That takes about as long
/// as looking at each of them this many times.
const SORTING: usize = 4;

impl Tree {
    pub fn node(&self, index: u32) -> Option<P<RawNode>> {
        self.nodes.node(index)
    }

    /// The number of a node in ours.
    pub fn index(&self, node: P<RawNode>, file: &File) -> u32 {
        let known = if self.seen.load(Ordering::Relaxed) < SORTING * self.nodes.len() {
            self.index_from_above(node, file)
        } else {
            None
        };
        known.unwrap_or_else(|| self.nodes.get_index(node))
    }

    /// Finds a node in the one around it, and that one in the same way. `None` if that does not work,
    /// or if it is in a comment, which can belong to several nodes.
    fn index_from_above(&self, node: P<RawNode>, file: &File) -> Option<u32> {
        let mut around = vec![];
        let mut next = node;
        while next != self.source.as_node() {
            if next.kind() == RawKind::JSDoc {
                return None;
            }
            around.push(next);
            next = next.parent()?;
        }
        let mut found = file.root().index();
        let mut seen = 0;
        for wanted in around.into_iter().rev() {
            found = file.indexes_inside(found).find(|&index| {
                seen += 1;
                self.node(index) == Some(wanted)
            })?;
        }
        self.seen.fetch_add(seen, Ordering::Relaxed);
        Some(found)
    }
}

/// A file is only read into our form once somebody wants to see it.
type LazyFile = Arc<OnceLock<Arc<File>>>;

/// The project of a `tsconfig.json`, for any number of threads. Cheap to copy.
#[derive(Clone)]
pub struct SharedProject(Arc<Data>);

struct Data {
    program: &'static RawProgram,
    options: serde_json::Value,
    texts: Arc<Texts>,
    host: Host,
    files: FxHashMap<P<SourceFile>, LazyFile>,
    /// How many files with code `read_code` took so far.
    read: AtomicUsize,
    /// For each checker, the files that it knows best, which import each other.
    groups: Vec<Vec<P<SourceFile>>>,
}

/// A type checker, for one thread.
pub(super) enum Seat {
    Shared(CheckerHandle),
    /// What it learns is kept in the region, and goes with it.
    Own {
        checker: Box<Checker>,
        region: Region,
    },
}

impl Seat {
    pub fn with<Answer>(&mut self, work: impl FnOnce(&mut Checker) -> Answer) -> Answer {
        match self {
            Self::Shared(checker) => work(checker),
            Self::Own { checker, region } => {
                let _scope = region.enter_scratch();
                work(checker)
            }
        }
    }
}

/// The largest file of TypeScript itself. It declares names such as `console`, so nearly every
/// project needs it, and all threads would wait for the one that reads it.
const DOM: &str = "/lib.dom.d.ts";

fn read_file(source: P<SourceFile>) -> Result<File, String> {
    let (mut data, nodes) = encode_source_file(source.get())
        .map_err(|error| format!("{}: {error}", source.file_name()))?;
    set_source_file_id(&mut data, get_node_id(source.as_node()).0);
    let mut file = File::new(data)?;
    file.tree = Some(Tree {
        source,
        nodes,
        seen: AtomicUsize::new(0),
    });
    Ok(file)
}

impl SharedProject {
    /// Reads a project. `texts` count instead of what is on the disk. `threads` says how many there will
    /// be for a number of files. Content mappers, which are packages, only run if it `runs_external_code`.
    pub fn open(
        config_file: &str,
        texts: BTreeMap<String, String>,
        runs_external_code: bool,
        threads: impl FnOnce(usize) -> usize,
    ) -> Result<Self, String> {
        let config_file = &to_slashes(config_file);
        let folder = tspath::get_directory_path(config_file).to_string();
        let texts = Arc::new(texts);
        let files = files_with(&texts);
        let config_host = ConfigHost {
            files: Arc::clone(&files),
            folder: folder.clone(),
        };
        let existing = runs_external_code.then(|| CompilerOptions {
            run_external_code: Tristate::True,
            ..CompilerOptions::default()
        });
        let (config, errors) = tsrs_tsoptions::get_parsed_command_line_of_config_file(
            config_file,
            existing.as_ref(),
            None,
            &config_host,
            None,
        );
        let mut config: ParsedCommandLine = config.ok_or_else(|| {
            let reason = errors.first().map(|error| error.localize());
            format!(
                "TypeScript cannot open {config_file}: {}",
                reason.unwrap_or_default()
            )
        })?;
        if cfg!(all(target_os = "wasi", target_feature = "atomics"))
            && !config.content_mappers().is_empty()
        {
            return Err(format!(
                "{config_file} has `contentMappers`, which are programs. The WebAssembly version of the checker cannot start any, so remove @pure-program/checker-wasm to check this project"
            ));
        }
        let options = config
            .compiler_options()
            .ok_or_else(|| format!("{config_file} has no options"))?;
        let threads = threads(config.file_names().len()).max(1);
        config.parsed_config.compiler_options = Some(P::new(CompilerOptions {
            checkers: i64::try_from(threads).ok(),
            ..(*options).clone()
        }));
        let config = P::new(config);
        let host = Host::new(&folder, files, config);
        let mut program_options = ProgramOptions::new(config, Arc::new(host.clone()));
        // Another project that this one refers to counts as it is written, and not as it was last built.
        program_options.use_source_of_project_reference = true;
        let program = new_program(&Context::background(), program_options)
            .map_err(|error| error.to_string())?;
        program.bind_source_files();
        let options = tsrs_core::json::marshal(&gojson::compiler_options_to_go_json(&options))?;
        let sources = program.get_source_files();
        Ok(Self(Arc::new(Data {
            program,
            options: serde_json::from_str(&options).map_err(|error| error.to_string())?,
            texts,
            host,
            files: sources
                .iter()
                .map(|&source| (source, LazyFile::default()))
                .collect(),
            read: AtomicUsize::default(),
            groups: groups_of(program),
        })))
    }

    /// The project of a program that has no `tsconfig.json`, for one thread. `resolutions` says where each import leads.
    pub(crate) fn of_files(
        roots: &[String],
        options: &serde_json::Value,
        resolutions: &[Resolution],
        texts: BTreeMap<String, String>,
    ) -> Result<Self, String> {
        let raw = tsrs_core::json::unmarshal(&options.to_string())?;
        let parsed = CompilerOptions {
            checkers: Some(1),
            ..gojson::compiler_options_from_go_json(&raw)?
        };
        let folder = roots.first().map_or("/".into(), |root| {
            tspath::get_directory_path(root).to_string()
        });
        let texts = Arc::new(texts);
        let files = files_with(&texts);
        let compared = tspath::ComparePathsOptions {
            use_case_sensitive_file_names: files.use_case_sensitive_file_names(),
            current_directory: folder.clone(),
        };
        let config = P::new(tsrs_tsoptions::new_parsed_command_line(
            P::new(parsed),
            roots.to_vec(),
            vec![],
            compared,
        ));
        let host = Host::new(&folder, files, config);
        let mut program_options = ProgramOptions::new(config, Arc::new(host.clone()));
        program_options.create_module_resolver = Some(Resolutions::new(resolutions).factory());
        let program = new_program(&Context::background(), program_options)
            .map_err(|error| error.to_string())?;
        program.bind_source_files();
        let sources = program.get_source_files().iter();
        Ok(Self(Arc::new(Data {
            program,
            options: options.clone(),
            texts,
            host,
            files: sources
                .map(|&source| (source, LazyFile::default()))
                .collect(),
            read: AtomicUsize::default(),
            groups: vec![vec![]],
        })))
    }

    /// Records what content mappers read themselves. Without this, the result of a check with some does not count
    /// another time. It has to come after the check.
    pub fn record_mappers(&self) {
        if !is_recording() {
            return;
        }
        let sources = self.0.program.get_source_files().iter();
        let mapped = sources.filter(|source| source.is_content_mapped());
        // That can work the next time, for example if it took too long.
        if mapped
            .clone()
            .any(|source| source.is_content_mapper_failure_stub())
        {
            return;
        }
        let folders = mapped
            .map(|source| tspath::get_directory_path(source.file_name()).to_string())
            .collect();
        self.0.host.record_mappers(&folders);
    }

    /// How many threads can use it at once.
    pub fn threads(&self) -> usize {
        self.0.groups.len()
    }

    pub(super) fn program(&self) -> &'static RawProgram {
        self.0.program
    }

    pub(crate) fn options(&self) -> &serde_json::Value {
        &self.0.options
    }

    pub(crate) fn file_names(&self) -> Vec<String> {
        self.0.program.command_line().file_names().to_vec()
    }

    pub(crate) fn texts(&self) -> &BTreeMap<String, String> {
        &self.0.texts
    }

    pub(super) fn file(&self, source: P<SourceFile>) -> Option<Arc<File>> {
        let read = || Arc::new(read_file(source).unwrap_or_else(|error| panic!("{error}")));
        Some(Arc::clone(self.0.files.get(&source)?.get_or_init(read)))
    }

    /// Reads all files with code. Threads that ask for this at the same time divide them.
    pub(super) fn read_code(&self) {
        let sources = self.0.program.get_source_files();
        while let Some(&source) = sources.get(self.0.read.fetch_add(1, Ordering::Relaxed)) {
            if !source.is_declaration_file.get() {
                self.file(source);
            }
        }
    }

    /// Reads all files with code, and the largest one without, on as many threads as can use the project.
    /// With one, they are read when something needs them.
    pub fn read_ahead(&self) -> io::Result<()> {
        if self.threads() == 1 {
            return Ok(());
        }
        thread::scope(|scope| {
            let others = (1..self.threads()).map(|_| spawn_deep(scope, || self.read_code()));
            let others: Vec<_> = others.collect::<Result<_, _>>()?;
            let sources = self.0.program.get_source_files().iter();
            let dom = sources.filter(|source| source.file_name().ends_with(DOM));
            dom.for_each(|&source| {
                self.file(source);
            });
            self.read_code();
            for other in others {
                // A file that cannot be read stops the thread that needs it, which says why.
                other.join().ok();
            }
            Ok(())
        })
    }

    /// The checker for one of the threads. It waits until no other thread has it.
    pub(super) fn seat(&self, thread: usize) -> Seat {
        let program = self.0.program;
        match self.0.groups[thread].first() {
            Some(&file) => {
                let context = Context::background();
                Seat::Shared(program.get_type_checker_for_file_exclusive(&context, file))
            }
            None => own_seat(program),
        }
    }

    /// The same project with other code in some files, for one thread.
    pub(super) fn with_changes(&self, changes: Texts) -> Result<(Self, Seat), String> {
        let data = &*self.0;
        let names: Vec<String> = changes.keys().cloned().collect();
        let mut made = MadeTexts::default();
        let mut others = Texts::new();
        for (name, text) in changes {
            let source = data.program.get_source_file(&name);
            let extension = source
                .filter(|source| source.is_content_mapped())
                .and_then(|source| source.virtual_file_name().strip_prefix(&name));
            match extension {
                Some(extension) => {
                    let extension = extension.to_owned();
                    made.insert(name, (text, extension));
                }
                None => {
                    others.insert(name, text);
                }
            }
        }
        let texts = data
            .texts
            .iter()
            .map(|(name, text)| (name.clone(), text.clone()));
        let texts: Arc<Texts> = Arc::new(texts.chain(others).collect());
        let host = data.host.with_files(files_with(&texts), made);
        let reused = match &names[..] {
            [name] => data.program.get_source_file(name).and_then(|source| {
                let host = Arc::new(host.clone());
                data.program
                    .reuse_program(source.path(), host, None, None)
                    .0
            }),
            _ => None,
        };
        let program = match reused {
            Some(program) => program,
            None => {
                let mut options = {
                    let host = Arc::new(host.clone());
                    ProgramOptions::new(data.program.command_line(), host)
                };
                options.use_source_of_project_reference = true;
                new_program(&Context::background(), options).map_err(|error| error.to_string())?
            }
        };
        let files = program.get_source_files().iter().map(|source| {
            let known = data.files.get(source).cloned();
            (*source, known.unwrap_or_default())
        });
        let changed = Self(Arc::new(Data {
            program,
            options: data.options.clone(),
            texts,
            host,
            files: files.collect(),
            read: AtomicUsize::default(),
            groups: vec![vec![]],
        }));
        Ok((changed, own_seat(program)))
    }
}

fn own_seat(program: &'static RawProgram) -> Seat {
    let region = Region::new_scratch(REGION);
    let checker = {
        let _scope = region.enter_scratch();
        new_checker(program)
    };
    Seat::Own { checker, region }
}

/// The files of each checker of a program, in the order of the program.
fn groups_of(program: &'static RawProgram) -> Vec<Vec<P<SourceFile>>> {
    let context = Context::background();
    let mut groups: BTreeMap<u32, Vec<P<SourceFile>>> = BTreeMap::new();
    for &source in program.get_source_files() {
        let checker = program.get_type_checker_for_file_exclusive(&context, source);
        groups.entry(checker.id).or_default().push(source);
    }
    if groups.is_empty() {
        return vec![vec![]];
    }
    groups.into_values().collect()
}
