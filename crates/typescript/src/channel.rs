//! Sends questions to a TypeScript process, and reads its answers.

use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use crate::system::System;

const REQUEST: u8 = 1;
const CALL_RESPONSE: u8 = 2;
const RESPONSE: u8 = 4;
const ERROR: u8 = 5;
const CALL: u8 = 6;

/// Each message is a list of three things, in MessagePack: its type, the name of the question, and the content.
const START: u8 = 0x93;
const BINARY_8: u8 = 0xc4;
const BINARY_16: u8 = 0xc5;
const BINARY_32: u8 = 0xc6;
const NUMBER_8: u8 = 0xcc;

const TSRS_VERSION: &str = "7.1";

/// The files that TypeScript sees, instead of those on the disk.
pub trait Files {
    fn exists(&self, path: &str) -> bool;
    fn read(&self, path: &str) -> Option<String>;
}

/// A running TypeScript. It ends when this is dropped.
pub(crate) struct Channel {
    files: Option<Box<dyn Files>>,
    process: Child,
    /// Closed first when this is dropped, which ends the process.
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    message: Vec<u8>,
}

impl Channel {
    /// Starts TypeScript. Relative paths are from `folder`. It only starts content mappers, which are packages, if it `runs_external_code`.
    pub fn start(
        executable: &Path,
        folder: &str,
        runs_external_code: bool,
        files: Option<Box<dyn Files>>,
    ) -> Result<Self, String> {
        let mut command = Command::new(executable);
        command
            .args(["--api", "--cwd", folder])
            .arg(format!(
                "--useCaseSensitiveFileNames={}",
                System::is_case_sensitive()
            ))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        if std::env::var_os("GOGC").is_none() {
            // TypeScript runs on Go, which spends a sixth of the time on taking memory back otherwise.
            command.env("GOGC", "300");
        }
        if runs_external_code {
            command.arg("--runExternalCode");
        }
        if files.is_some() {
            command.arg("--callbacks=writeFile:noop,removeFile:noop,readFile,fileExists");
        }
        let mut process = command.spawn().map_err(|error| {
            format!(
                "Cannot start TypeScript at {}: {error}",
                executable.display()
            )
        })?;
        let input = process.stdin.take();
        let output = process.stdout.take().ok_or("TypeScript has no output")?;
        let mut channel = Self {
            files,
            process,
            input,
            output: BufReader::with_capacity(1 << 18, output),
            message: Vec::new(),
        };
        channel.request("initialize", b"null")?;
        Ok(channel)
    }

    /// `content` is JSON, and so are most answers.
    pub fn request(&mut self, method: &str, content: &[u8]) -> Result<Vec<u8>, String> {
        let failed = |error: std::io::Error| {
            format!("Lost the connection to TypeScript while asking `{method}`: {error}")
        };
        self.send(REQUEST, method.as_bytes(), content)
            .map_err(failed)?;
        loop {
            let (kind, name, answer) = self.read_message().map_err(failed)?;
            match kind {
                RESPONSE => return Ok(answer),
                ERROR => {
                    let text = String::from_utf8_lossy(&answer);
                    // The rest is where that was in the code of TypeScript.
                    return Err(format!(
                        "TypeScript cannot answer `{method}`: {}",
                        text.lines().next().unwrap_or_default()
                    ));
                }
                CALL => {
                    let result = self.call(&name, &answer).ok_or_else(|| {
                        format!("TypeScript asks something unknown while it answers `{method}`")
                    })?;
                    self.send(CALL_RESPONSE, &name, result.to_string().as_bytes())
                        .map_err(failed)?;
                }
                other => {
                    return Err(format!(
                        "TypeScript sent an unexpected message ({other}) after `{method}`"
                    ));
                }
            }
        }
    }

    /// Answers a question of TypeScript about a file.
    fn call(&self, name: &[u8], content: &[u8]) -> Option<serde_json::Value> {
        let files = self.files.as_ref()?;
        let path: String = serde_json::from_slice(content).ok()?;
        match name {
            b"fileExists" => {
                Some(serde_json::json!({ "kind": "value", "value": files.exists(&path) }))
            }
            b"readFile" => Some(match files.read(&path) {
                Some(text) => serde_json::json!({ "kind": "value", "value": text }),
                None => serde_json::json!({ "kind": "missing" }),
            }),
            _ => None,
        }
    }

    fn send(&mut self, kind: u8, name: &[u8], content: &[u8]) -> std::io::Result<()> {
        self.message.clear();
        self.message.extend([START, kind]);
        write_binary(&mut self.message, name);
        write_binary(&mut self.message, content);
        let input = self.input.as_mut().ok_or(std::io::ErrorKind::BrokenPipe)?;
        input.write_all(&self.message)?;
        input.flush()
    }

    fn read_message(&mut self) -> std::io::Result<(u8, Vec<u8>, Vec<u8>)> {
        if self.read_byte()? != START {
            return Err(std::io::Error::other("the answer has another format"));
        }
        let kind = match self.read_byte()? {
            NUMBER_8 => self.read_byte()?,
            small => small,
        };
        Ok((kind, self.read_binary()?, self.read_binary()?))
    }

    fn read_byte(&mut self) -> std::io::Result<u8> {
        self.read_bytes().map(|[byte]| byte)
    }

    fn read_bytes<const COUNT: usize>(&mut self) -> std::io::Result<[u8; COUNT]> {
        let mut bytes = [0; COUNT];
        self.output.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    fn read_binary(&mut self) -> std::io::Result<Vec<u8>> {
        let length = match self.read_byte()? {
            BINARY_8 => usize::from(self.read_byte()?),
            BINARY_16 => usize::from(u16::from_be_bytes(self.read_bytes()?)),
            BINARY_32 => u32::from_be_bytes(self.read_bytes()?) as usize,
            _ => return Err(std::io::Error::other("the answer has another format")),
        };
        let mut content = vec![0; length];
        self.output.read_exact(&mut content)?;
        Ok(content)
    }
}

impl Drop for Channel {
    fn drop(&mut self) {
        self.input = None;
        // Nothing that it still does matters.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

fn write_binary(message: &mut Vec<u8>, content: &[u8]) {
    let length = content.len();
    if let Ok(length) = u8::try_from(length) {
        message.extend([BINARY_8, length]);
    } else if let Ok(length) = u16::try_from(length) {
        message.push(BINARY_16);
        message.extend(length.to_be_bytes());
    } else {
        message.push(BINARY_32);
        message.extend(
            u32::try_from(length)
                .expect("a question is never that long")
                .to_be_bytes(),
        );
    }
    message.extend(content);
}

/// The names that npm packages have for this system and processor.
fn system() -> (&'static str, &'static str) {
    let system = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let processor = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };
    (system, processor)
}

/// Where the executable of TypeScript 7 is, starting from the folder of a package that depends on it.
pub fn find_executable(folder: &Path) -> Option<PathBuf> {
    let (system, processor) = system();
    let typescript = ["typescript7", "typescript"]
        .into_iter()
        .find_map(|name| find_package(folder, name))?;
    let package = find_package(
        &typescript,
        &format!("@typescript/typescript-{system}-{processor}"),
    )?;
    let executable = package
        .join("lib")
        .join(if cfg!(windows) { "tsc.exe" } else { "tsc" });
    executable.is_file().then_some(executable)
}

/// Where the executable of tsrs is, a port of TypeScript 7 to Rust that answers the same questions.
/// The project in `folder` installs it itself.
pub fn find_tsrs(folder: &Path) -> Result<PathBuf, String> {
    let tsrs = find_package(folder, "tsrs").ok_or_else(|| {
        format!(
            "--tsrs needs the package `tsrs`, version {TSRS_VERSION}, which is not installed in {}",
            folder.display()
        )
    })?;
    let version = version_of(&tsrs).unwrap_or_default();
    // The questions and the numbers in the answers can change with each version.
    if !version.starts_with(&format!("{TSRS_VERSION}.")) {
        return Err(format!(
            "--tsrs needs version {TSRS_VERSION} of `tsrs`, but {version} is installed"
        ));
    }
    let (system, processor) = system();
    let library = if system == "linux" { "-gnu" } else { "" };
    let name = format!("@tsrs/{system}-{processor}{library}");
    let program = if cfg!(windows) { "tsrs.exe" } else { "tsrs" };
    find_package(&tsrs, &name)
        .map(|package| package.join(program))
        .filter(|executable| executable.is_file())
        .ok_or_else(|| {
            format!("The package {name} is missing. Install again with optional dependencies")
        })
}

fn version_of(package: &Path) -> Option<String> {
    let text = std::fs::read_to_string(package.join("package.json")).ok()?;
    let content: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(content.get("version")?.as_str()?.to_owned())
}

fn find_package(folder: &Path, name: &str) -> Option<PathBuf> {
    let found = folder
        .ancestors()
        .map(|parent| parent.join("node_modules").join(name))
        .find(|path| path.is_dir())?;
    found.canonicalize().ok()
}
