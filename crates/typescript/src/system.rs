//! The files on the disk.

use std::path::Path;

use tsrs_vfs::FS as _;

use crate::tsrs::host::files_over;

/// Reads files and folders. An editor could put files in front that are not saved yet.
pub struct System;

impl System {
    pub fn file_exists(path: &str) -> bool {
        Path::new(path).is_file()
    }

    pub fn directory_exists(path: &str) -> bool {
        Path::new(path).is_dir()
    }

    pub fn read_file(path: &str) -> Option<String> {
        let bytes = std::fs::read(path).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        Some(text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned())
    }

    /// The text of a file with code. Also one of the standard library, which is part of tsrs.
    pub fn read_source(path: &str) -> Option<String> {
        if path.starts_with("bundled:///") {
            return files_over(None).read_file(path);
        }
        Self::read_file(path)
    }

    /// The path that links lead to.
    #[cfg(target_os = "wasi")]
    pub fn real_path(path: &str) -> String {
        crate::sandbox::real_path(path).unwrap_or_else(|| path.to_owned())
    }

    /// The path that links lead to.
    #[cfg(not(target_os = "wasi"))]
    pub fn real_path(path: &str) -> String {
        std::fs::canonicalize(path).map_or_else(
            |_| path.to_owned(),
            |found| to_slashes(&found.to_string_lossy()),
        )
    }

    pub fn is_case_sensitive() -> bool {
        #[cfg(target_os = "wasi")]
        return crate::sandbox::is_case_sensitive();
        #[cfg(not(target_os = "wasi"))]
        !cfg!(any(windows, target_os = "macos"))
    }

    /// Tells processes that run at the same time apart.
    pub fn process_id() -> u32 {
        #[cfg(target_os = "wasi")]
        return crate::sandbox::process_id();
        #[cfg(not(target_os = "wasi"))]
        std::process::id()
    }

    /// How many threads can run at the same time.
    pub fn processors() -> usize {
        #[cfg(target_os = "wasi")]
        return crate::sandbox::processors();
        #[cfg(not(target_os = "wasi"))]
        std::thread::available_parallelism().map_or(1, usize::from)
    }
}

/// Paths have `/`, also on Windows, where the longest paths start with `\\?\`.
pub(crate) fn to_slashes(path: &str) -> String {
    if cfg!(windows) {
        path.trim_start_matches(r"\\?\").replace('\\', "/")
    } else {
        path.to_owned()
    }
}
