//! A running TypeScript, which programs share.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde::Deserialize;

use crate::ast::{File, Node};
use crate::channel::{Channel, Files};
use crate::generated::SyntaxKind;
use crate::program::{Diagnostic, Memory, ResolvedModule, Store};
use crate::short_numbers::with_short_numbers;

/// Cheap to copy. The process ends with the last copy.
#[derive(Clone)]
pub struct Session(Rc<SessionData>);

struct SessionData {
    channel: RefCell<Channel>,
    executable: PathBuf,
    folder: String,
    count: Cell<usize>,
}

impl Session {
    /// Starts TypeScript. Relative paths are from `folder`.
    pub fn start(executable: &Path, folder: &str) -> Result<Self, String> {
        Self::create(executable, folder, false, None)
    }

    /// The same, but the project may choose packages that TypeScript runs, which are content mappers.
    pub fn start_with_external_code(executable: &Path, folder: &str) -> Result<Self, String> {
        Self::create(executable, folder, true, None)
    }

    /// Starts another one, which sees other files.
    pub fn with_files(&self, files: Box<dyn Files>) -> Result<Self, String> {
        Self::create(&self.0.executable, &self.0.folder, false, Some(files))
    }

    fn create(
        executable: &Path,
        folder: &str,
        runs_external_code: bool,
        files: Option<Box<dyn Files>>,
    ) -> Result<Self, String> {
        let channel = RefCell::new(Channel::start(
            executable,
            folder,
            runs_external_code,
            files,
        )?);
        Ok(Self(Rc::new(SessionData {
            channel,
            executable: executable.to_owned(),
            folder: folder.to_owned(),
            count: Cell::new(0),
        })))
    }

    pub(crate) fn request(&self, method: &str, content: &str) -> Result<Vec<u8>, String> {
        self.0.count.set(self.0.count.get() + 1);
        self.0
            .channel
            .borrow_mut()
            .request(method, content.as_bytes())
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
        Ok(store.files.alloc(File::new(answer)?))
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

/// The resolution mode of an import: `import` and `require` can lead to different files.
pub fn import_mode(specifier: Node) -> u32 {
    const COMMON_JS: u32 = 1;
    const ES_NEXT: u32 = 99;
    let parent = specifier.outer();
    let is_require = match parent.kind() {
        SyntaxKind::CallExpression => !parent.expression().is(SyntaxKind::ImportKeyword),
        SyntaxKind::ExternalModuleReference => true,
        _ => false,
    };
    if is_require { COMMON_JS } else { ES_NEXT }
}

/// Finds the files that imports lead to.
pub struct Resolver {
    session: Session,
    id: u64,
    known: Memory<(String, String, Option<u32>), Option<ResolvedModule>>,
}

impl Resolver {
    /// `options` are the ones in a `tsconfig.json`.
    pub fn new(session: &Session, options: &serde_json::Value) -> Result<Self, String> {
        let answer = session.request(
            "createModuleResolver",
            &serde_json::json!({ "compilerOptions": options }).to_string(),
        )?;
        let id = serde_json::from_slice(&answer).map_err(|error| error.to_string())?;
        Ok(Self {
            session: session.clone(),
            id,
            known: Memory::default(),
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
        self.known.get((folder.to_owned(), specifier.to_owned(), mode), || {
            let question = serde_json::json!({ "resolver": self.id, "moduleName": specifier, "containingDirectory": folder, "resolutionMode": mode });
            let answer = self.session.request("resolveModuleName", &question.to_string()).unwrap_or_else(|error| panic!("{error}"));
            serde_json::from_slice::<Answer>(&answer).unwrap_or_else(|error| panic!("{error}")).resolved_module
        })
    }
}
