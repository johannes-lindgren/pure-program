//! A running TypeScript, which programs share.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use rustc_hash::FxHashMap;
use serde::Deserialize;
use tsrs_api::{Handler, Response, SessionOptions};
use tsrs_contentmapper::ProcessSpawner;
use tsrs_vfs::bundled;

use crate::ast::{File, Node};
use crate::channel::{Channel, Files};
use crate::generated::SyntaxKind;
use crate::program::{Diagnostic, ResolvedModule, Store};
use crate::short_numbers::with_short_numbers;
use crate::table::Table;
use crate::tsrs::files_over;

/// Which TypeScript answers.
#[derive(Clone, Debug)]
pub enum Engine {
    /// tsrs, a port to Rust that is part of this program.
    Tsrs,
    /// The official one, at this path.
    Official(PathBuf),
}

/// Cheap to copy. TypeScript ends with the last copy.
#[derive(Clone)]
pub struct Session(Rc<SessionData>);

struct SessionData {
    engine: Engine,
    folder: String,
    runs_external_code: bool,
    files: RefCell<Option<Box<dyn Files>>>,
    /// Programs ask tsrs in another way, so it only starts here if there is a question that is not about one.
    connection: OnceCell<Connection>,
    count: Cell<usize>,
    resolved: RefCell<Arc<ResolvedModules>>,
    /// Whether it sees other files than those on the disk.
    has_files: bool,
}

enum Connection {
    Process(RefCell<Channel>),
    Tsrs(Arc<tsrs_api::Session>),
}

impl Session {
    /// Starts TypeScript. Relative paths are from `folder`.
    pub fn start(engine: &Engine, folder: &str) -> Result<Self, String> {
        Self::create(engine, folder, false, None, Arc::default())
    }

    /// The same, but the project may choose packages that TypeScript runs, which are content mappers.
    pub fn start_with_external_code(engine: &Engine, folder: &str) -> Result<Self, String> {
        Self::create(engine, folder, true, None, Arc::default())
    }

    /// Starts another one, which sees other files. Among those that share, all have to see the same ones.
    pub fn with_files(&self, files: Box<dyn Files>) -> Result<Self, String> {
        Self::create(
            &self.0.engine,
            &self.0.folder,
            false,
            Some(files),
            self.0.resolved.borrow().clone(),
        )
    }

    /// From now on, uses what other threads find out about imports. They have to see the same files.
    pub fn share(&self, resolved: &Arc<ResolvedModules>) {
        self.0.resolved.replace(resolved.clone());
    }

    fn create(
        engine: &Engine,
        folder: &str,
        runs_external_code: bool,
        files: Option<Box<dyn Files>>,
        resolved: Arc<ResolvedModules>,
    ) -> Result<Self, String> {
        let session = Self(Rc::new(SessionData {
            engine: engine.clone(),
            folder: folder.to_owned(),
            runs_external_code,
            has_files: files.is_some(),
            files: RefCell::new(files),
            connection: OnceCell::new(),
            count: Cell::new(0),
            resolved: RefCell::new(resolved),
        }));
        if matches!(engine, Engine::Official(_)) {
            session.connection()?;
        }
        Ok(session)
    }

    fn connection(&self) -> Result<&Connection, String> {
        let SessionData {
            engine,
            folder,
            runs_external_code,
            files,
            connection,
            ..
        } = &*self.0;
        if let Some(connection) = connection.get() {
            return Ok(connection);
        }
        let files = files.take();
        let started = match engine {
            Engine::Official(executable) => {
                let channel = Channel::start(executable, folder, *runs_external_code, files)?;
                Connection::Process(RefCell::new(channel))
            }
            Engine::Tsrs => {
                let library = bundled::default_lib_path();
                let mut options =
                    SessionOptions::new(folder.clone(), library, files_over(files), true);
                options.run_external_code = *runs_external_code;
                options.content_mapper_spawner = Some(Arc::new(ProcessSpawner));
                let session = tsrs_api::Session::new(options);
                session
                    .handle_request("initialize", b"null")
                    .map_err(|error| error.to_string())?;
                Connection::Tsrs(session)
            }
        };
        Ok(connection.get_or_init(|| started))
    }

    /// Whether programs ask tsrs without text in between, and then, whether content mappers may run.
    pub(crate) fn asks_directly(&self) -> Option<bool> {
        matches!(self.0.engine, Engine::Tsrs).then_some(self.0.runs_external_code)
    }

    pub(crate) fn request(&self, method: &str, content: &str) -> Result<Vec<u8>, String> {
        self.0.count.set(self.0.count.get() + 1);
        match self.connection()? {
            Connection::Process(channel) => {
                channel.borrow_mut().request(method, content.as_bytes())
            }
            Connection::Tsrs(session) => match session.handle_request(method, content.as_bytes()) {
                Ok(Response::Json(text)) => Ok(text.into_bytes()),
                Ok(Response::Binary(bytes)) => Ok(bytes),
                Err(error) => Err(format!("TypeScript cannot answer `{method}`: {error}")),
            },
        }
    }

    /// How many questions there were, to find out what takes time.
    pub fn count(&self) -> usize {
        self.0.count.get()
    }

    /// Reads code that is not part of a program, so it has no types.
    pub fn parse<'a>(
        &self,
        store: &'a Store<'a>,
        file_name: &str,
        text: &str,
    ) -> Result<&'a File, String> {
        let question = serde_json::json!({ "fileName": file_name, "sourceText": with_short_numbers(text), "options": {} });
        let answer = self.request("createSourceFile", &question.to_string())?;
        Ok(store.files.alloc(Arc::new(File::new(answer)?)))
    }

    /// Makes JavaScript of the code of one file. The question and the answer are JSON, as in the API of TypeScript.
    pub fn transpile(&self, question: &str) -> Result<String, String> {
        let answer = self.request("transpileModule", question)?;
        String::from_utf8(answer).map_err(|error| error.to_string())
    }

    /// Reads a `tsconfig.json`, which can have comments.
    pub fn parse_config(&self, file_name: &str, text: &str) -> Result<serde_json::Value, String> {
        #[derive(Deserialize)]
        struct Answer {
            #[serde(default)]
            config: serde_json::Value,
            error: Option<Diagnostic>,
        }
        let question = serde_json::json!({ "fileName": file_name, "jsonText": text });
        let answer = self.request("parseConfigFileTextToJson", &question.to_string())?;
        let Answer { config, error } =
            serde_json::from_slice(&answer).map_err(|error| error.to_string())?;
        error.map_or(Ok(config), |error| Err(error.text))
    }
}

/// The resolution mode of `import`.
pub const IMPORT: u32 = 99;

/// The resolution mode of an import: `import` and `require` can lead to different files.
pub fn import_mode(specifier: Node) -> u32 {
    const COMMON_JS: u32 = 1;
    let parent = specifier.outer();
    let is_require = match parent.kind() {
        SyntaxKind::CallExpression => !parent.expression().is(SyntaxKind::ImportKeyword),
        SyntaxKind::ExternalModuleReference => true,
        _ => false,
    };
    if is_require { COMMON_JS } else { IMPORT }
}

/// Finds the files that imports lead to.
pub struct Resolver {
    session: Session,
    id: u64,
    known: Table<ModuleKey, Option<ResolvedModule>>,
    /// What all threads know.
    shared: Arc<KnownModules>,
}

/// The folder where an import is, what it imports, and the mode.
type ModuleKey = (String, String, Option<u32>);
type KnownModules = Mutex<FxHashMap<ModuleKey, Arc<OnceLock<Option<ResolvedModule>>>>>;

/// What threads find out about imports for each other. For each, TypeScript has to look for files.
#[derive(Default)]
pub struct ResolvedModules {
    /// By the options, and whether these are for a session with other files.
    by_options: Mutex<FxHashMap<(String, bool), Arc<KnownModules>>>,
}

/// What a thread leaves behind if it stops still counts, since each change is complete.
fn lock<Content>(mutex: &Mutex<Content>) -> MutexGuard<'_, Content> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Resolver {
    /// `options` are the ones in a `tsconfig.json`.
    pub fn new(session: &Session, options: &serde_json::Value) -> Result<Self, String> {
        let answer = session.request(
            "createModuleResolver",
            &serde_json::json!({ "compilerOptions": options }).to_string(),
        )?;
        let id = serde_json::from_slice(&answer).map_err(|error| error.to_string())?;
        let resolved = session.0.resolved.borrow();
        let key = (options.to_string(), session.0.has_files);
        let shared = lock(&resolved.by_options).entry(key).or_default().clone();
        Ok(Self {
            session: session.clone(),
            id,
            known: Table::default(),
            shared,
        })
    }

    /// Imports mean the same in all files of a folder. `mode` is one of [`import_mode`].
    pub fn resolve(
        &self,
        specifier: &str,
        folder: &str,
        mode: Option<u32>,
    ) -> Option<ResolvedModule> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Answer {
            resolved_module: Option<ResolvedModule>,
        }
        let key = (folder.to_owned(), specifier.to_owned(), mode);
        let ask = || {
            let question = serde_json::json!({ "resolver": self.id, "moduleName": specifier, "containingDirectory": folder, "resolutionMode": mode });
            let answer = self
                .session
                .request("resolveModuleName", &question.to_string())
                .unwrap_or_else(|error| panic!("{error}"));
            serde_json::from_slice::<Answer>(&answer)
                .unwrap_or_else(|error| panic!("{error}"))
                .resolved_module
        };
        self.known.get(key.clone(), || {
            let cell = lock(&self.shared).entry(key).or_default().clone();
            // Other threads that need the same one wait here, and the rest goes on.
            cell.get_or_init(ask).clone()
        })
    }
}
