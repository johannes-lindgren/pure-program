//! Sends questions to a TypeScript process, and reads its answers.

use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const REQUEST: u8 = 1;
const RESPONSE: u8 = 4;
const ERROR: u8 = 5;

/// Each message is a list of three things, in MessagePack: its type, the name of the question, and the content.
const START: u8 = 0x93;
const BINARY_8: u8 = 0xc4;
const BINARY_16: u8 = 0xc5;
const BINARY_32: u8 = 0xc6;
const NUMBER_8: u8 = 0xcc;

/// A running TypeScript. It ends when this is dropped.
pub struct Channel {
    process: Child,
    /// Closed first when this is dropped, which ends the process.
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    message: Vec<u8>,
}

impl Channel {
    /// Starts TypeScript. Relative paths are from `folder`.
    pub fn start(executable: &Path, folder: &str, is_case_sensitive: bool) -> Result<Self, String> {
        let mut process = Command::new(executable)
            .args(["--api", "--cwd", folder])
            .arg(format!("--useCaseSensitiveFileNames={is_case_sensitive}"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|error| {
                format!(
                    "Cannot start TypeScript at {}: {error}",
                    executable.display()
                )
            })?;
        let input = process.stdin.take();
        let output = process.stdout.take().ok_or("TypeScript has no output")?;
        let mut channel = Self {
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
        self.message.clear();
        self.message.extend([START, REQUEST]);
        write_binary(&mut self.message, method.as_bytes());
        write_binary(&mut self.message, content);
        let input = self.input.as_mut().ok_or("TypeScript has no input")?;
        input
            .write_all(&self.message)
            .and_then(|()| input.flush())
            .map_err(failed)?;

        let (kind, answer) = self.read_message().map_err(failed)?;
        match kind {
            RESPONSE => Ok(answer),
            ERROR => {
                let text = String::from_utf8_lossy(&answer);
                // The rest is where that was in the code of TypeScript.
                Err(format!(
                    "TypeScript cannot answer `{method}`: {}",
                    text.lines().next().unwrap_or_default()
                ))
            }
            other => Err(format!(
                "TypeScript sent an unexpected message ({other}) after `{method}`"
            )),
        }
    }

    fn read_message(&mut self) -> std::io::Result<(u8, Vec<u8>)> {
        if self.read_byte()? != START {
            return Err(std::io::Error::other("the answer has another format"));
        }
        let kind = match self.read_byte()? {
            NUMBER_8 => self.read_byte()?,
            small => small,
        };
        self.read_binary()?;
        Ok((kind, self.read_binary()?))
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

/// Where the executable of TypeScript 7 is, starting from the folder of a package that depends on it.
pub fn find_executable(folder: &Path) -> Option<PathBuf> {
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

fn find_package(folder: &Path, name: &str) -> Option<PathBuf> {
    let found = folder
        .ancestors()
        .map(|parent| parent.join("node_modules").join(name))
        .find(|path| path.is_dir())?;
    found.canonicalize().ok()
}
