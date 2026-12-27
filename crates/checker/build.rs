//! Gives the source code of the checker a number, by which it recognizes results of another version.

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

fn add_files(path: &Path, found: &mut Vec<PathBuf>) {
    if path.is_dir() {
        let entries = fs::read_dir(path).expect("the folder can be read");
        for entry in entries {
            add_files(&entry.expect("the folder can be read").path(), found);
        }
    } else {
        found.push(path.to_owned());
    }
}

fn main() {
    let crates = Path::new("..");
    let mut files = vec![];
    for name in ["typescript", "core", "analysis", "correctness", "checker"] {
        for part in ["src", "Cargo.toml"] {
            let path = crates.join(name).join(part);
            println!("cargo::rerun-if-changed={}", path.display());
            add_files(&path, &mut files);
        }
    }
    // What standard functions do is part of the program too.
    let lists = crates.join("../packages/builtins");
    let entries = fs::read_dir(&lists).expect("the folder can be read");
    let lists = entries.map(|entry| entry.expect("the folder can be read").path());
    let is_list = |path: &PathBuf| {
        path.is_file()
            && path
                .extension()
                .is_some_and(|end| end == "json" || end == "ts")
    };
    for path in lists.filter(is_list).chain([crates.join("../Cargo.lock")]) {
        println!("cargo::rerun-if-changed={}", path.display());
        files.push(path);
    }
    files.sort();
    let mut hasher = DefaultHasher::new();
    for path in files {
        path.hash(&mut hasher);
        let content = fs::read(&path).expect("the file can be read");
        content.hash(&mut hasher);
    }
    println!(
        "cargo::rustc-env=PURE_PROGRAM_SOURCE={:016x}",
        hasher.finish()
    );
}
