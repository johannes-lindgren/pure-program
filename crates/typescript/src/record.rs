//! Remembers everything that a check asks the disk, to find out later whether it would get the same answers.
//!
//! The answers decide the result, together with the input and this program. So if all of them are still the
//! same, so is the result. Whatever reads files has to do it with [`System`](crate::System), or call [`give_up`].

use std::hash::BuildHasher;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError, RwLock};

use rustc_hash::{FxBuildHasher, FxHashMap};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tsrs_vfs::{Entries, FS, FileInfo};

use crate::system::System;
use crate::tsrs::host::plain_disk;

/// What a question is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
enum Kind {
    IsFile,
    IsFolder,
    /// What a file contains, as text.
    Text,
    /// What is in a folder.
    Entries,
    RealPath,
    // The same for this program itself. TypeScript also knows other encodings, and only takes absolute paths.
    OwnIsFile,
    OwnIsFolder,
    OwnBytes,
    OwnRealPath,
}

/// `None` stands for "no", and for what is not there.
type Answer = Option<String>;
type Known = FxHashMap<(Kind, String), Answer>;

/// Threads mostly ask about different files, so they rarely wait for each other.
const PARTS: usize = 32;

#[derive(Default)]
struct Record {
    parts: [Mutex<Known>; PARTS],
    is_incomplete: AtomicBool,
    /// Programs that ran, and for which nobody recorded yet what they depend on.
    unknown_programs: AtomicUsize,
}

static CURRENT: LazyLock<RwLock<Option<Arc<Record>>>> = LazyLock::new(RwLock::default);
/// So that questions cost nothing when nobody records them.
static IS_ON: AtomicBool = AtomicBool::new(false);

/// What a thread leaves behind if it stops still counts, since each change is complete.
fn lock<Content>(mutex: &Mutex<Content>) -> MutexGuard<'_, Content> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn current() -> Option<Arc<Record>> {
    if !IS_ON.load(Ordering::Acquire) {
        return None;
    }
    let current = CURRENT.read().unwrap_or_else(PoisonError::into_inner);
    current.clone()
}

/// Whether a check is recorded now.
pub fn is_recording() -> bool {
    IS_ON.load(Ordering::Acquire)
}

/// Says that the result depends on more than what was asked, so that it does not count another time.
pub fn give_up() {
    if let Some(record) = current() {
        record.is_incomplete.store(true, Ordering::Relaxed);
    }
}

/// Before another program starts that can read files itself. The result does not count another time until
/// [`end_program`] says that everything is recorded that this program depends on.
pub(crate) fn start_program() {
    if let Some(record) = current() {
        record.unknown_programs.fetch_add(1, Ordering::Relaxed);
    }
}

pub(crate) fn end_program() {
    if let Some(record) = current() {
        record.unknown_programs.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Before this program changes a file itself. What it knew about that does not count any more.
pub fn forget(path: &str) {
    if let Some(record) = current() {
        for part in &record.parts {
            lock(part).retain(|(_, known), _| known != path);
        }
    }
}

fn note(kind: Kind, path: &str, answer: impl FnOnce() -> Answer) {
    if let Some(record) = current() {
        record.add(kind, path, answer());
    }
}

impl Record {
    fn add(&self, kind: Kind, path: &str, answer: Answer) {
        let key = (kind, path.to_owned());
        #[expect(
            clippy::cast_possible_truncation,
            reason = "only the part matters that is left"
        )]
        let index = FxBuildHasher.hash_one(&key) as usize % PARTS;
        let mut part = lock(&self.parts[index]);
        if part.get(&key).is_some_and(|known| *known != answer) {
            // Somebody changed the file during the check, and parts of the result are about each state.
            self.is_incomplete.store(true, Ordering::Relaxed);
        }
        part.insert(key, answer);
    }
}

/// Not a faster hash: nobody may be able to write another file that counts as the same one.
fn hash(bytes: &[u8]) -> String {
    hash_of([bytes])
}

/// A name for these parts together, as hexadecimal digits.
pub fn hash_of<'p>(parts: impl IntoIterator<Item = &'p [u8]>) -> String {
    let mut all = Sha256::new();
    for part in parts {
        all.update(part.len().to_le_bytes());
        all.update(part);
    }
    let digits = all.finalize();
    digits.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn yes_or_no(is_so: bool) -> Answer {
    is_so.then(String::new)
}

fn entries_hash(entries: &Entries) -> String {
    let links = entries.symlinks.iter().flatten().cloned().collect();
    let mut lists = [entries.files.clone(), entries.directories.clone(), links];
    let mut parts = vec![];
    for list in &mut lists {
        list.sort_unstable();
        // No name contains a slash, so it tells the lists apart.
        parts.push(&b"/"[..]);
        parts.extend(list.iter().map(String::as_bytes));
    }
    hash_of(parts)
}

/// Reads a file, for this program itself.
pub(crate) fn read(path: &str) -> Option<Vec<u8>> {
    let bytes = std::fs::read(path).ok();
    note(Kind::OwnBytes, path, || bytes.as_deref().map(hash));
    bytes
}

pub(crate) fn is_file(path: &str) -> bool {
    let is_file = Path::new(path).is_file();
    note(Kind::OwnIsFile, path, || yes_or_no(is_file));
    is_file
}

pub(crate) fn is_folder(path: &str) -> bool {
    let is_folder = Path::new(path).is_dir();
    note(Kind::OwnIsFolder, path, || yes_or_no(is_folder));
    is_folder
}

pub(crate) fn real_path(path: &str) -> String {
    let found = System::find_real_path(path);
    note(Kind::OwnRealPath, path, || Some(found.clone()));
    found
}

/// The disk as TypeScript sees it.
pub(crate) struct RecordedDisk;

impl FS for RecordedDisk {
    fn use_case_sensitive_file_names(&self) -> bool {
        plain_disk().use_case_sensitive_file_names()
    }

    fn file_exists(&self, path: &str) -> bool {
        let is_file = plain_disk().file_exists(path);
        note(Kind::IsFile, path, || yes_or_no(is_file));
        is_file
    }

    fn read_file(&self, path: &str) -> Option<String> {
        let text = plain_disk().read_file(path);
        note(Kind::Text, path, || {
            text.as_ref().map(|text| hash(text.as_bytes()))
        });
        text
    }

    fn write_file(&self, path: &str, data: &str) -> Result<(), String> {
        give_up();
        plain_disk().write_file(path, data)
    }

    fn append_file(&self, path: &str, data: &str) -> Result<(), String> {
        give_up();
        plain_disk().append_file(path, data)
    }

    fn remove(&self, path: &str) -> Result<(), String> {
        give_up();
        plain_disk().remove(path)
    }

    fn chtimes(
        &self,
        path: &str,
        accessed: std::time::SystemTime,
        modified: std::time::SystemTime,
    ) -> Result<(), String> {
        give_up();
        plain_disk().chtimes(path, accessed, modified)
    }

    fn directory_exists(&self, path: &str) -> bool {
        let is_folder = plain_disk().directory_exists(path);
        note(Kind::IsFolder, path, || yes_or_no(is_folder));
        is_folder
    }

    fn get_accessible_entries(&self, path: &str) -> Entries {
        let entries = plain_disk().get_accessible_entries(path);
        note(Kind::Entries, path, || Some(entries_hash(&entries)));
        entries
    }

    /// Nothing that belongs to a check asks this. The time of a change says little about what changed.
    fn stat(&self, path: &str) -> Option<FileInfo> {
        give_up();
        plain_disk().stat(path)
    }

    fn realpath(&self, path: &str) -> String {
        let found = plain_disk().realpath(path);
        note(Kind::RealPath, path, || Some(found.clone()));
        found
    }
}

/// Records what this program asks, until it is finished or dropped.
pub struct Recording(Arc<Record>);

impl Recording {
    /// `None` if there already is one, since questions do not tell who asks them.
    pub fn start() -> Option<Self> {
        let mut current = CURRENT.write().unwrap_or_else(PoisonError::into_inner);
        if current.is_some() {
            return None;
        }
        let record = Arc::new(Record::default());
        *current = Some(Arc::clone(&record));
        IS_ON.store(true, Ordering::Release);
        Some(Self(record))
    }

    /// `None` if the result depends on something else too.
    pub fn finish(self) -> Option<Answers> {
        if self.0.is_incomplete.load(Ordering::Relaxed)
            || self.0.unknown_programs.load(Ordering::Relaxed) > 0
        {
            return None;
        }
        let parts = self.0.parts.iter();
        let mut all: Vec<_> = parts
            .flat_map(|part| std::mem::take(&mut *lock(part)))
            .map(|((kind, path), answer)| (kind, path, answer))
            .collect();
        // Most changes are in the files of the project itself, and one difference is enough.
        all.sort_unstable_by_key(|(kind, path, _)| {
            (path.contains("/node_modules/"), *kind, path.clone())
        });
        Some(Answers(all))
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        IS_ON.store(false, Ordering::Release);
        *CURRENT.write().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// What the disk answered to all questions of a check.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
pub struct Answers(Vec<(Kind, String, Answer)>);

/// How many questions a thread takes at once.
const CHUNK: usize = 64;

fn answer_now(kind: Kind, path: &str) -> Answer {
    let disk = plain_disk();
    match kind {
        Kind::IsFile => yes_or_no(disk.file_exists(path)),
        Kind::IsFolder => yes_or_no(disk.directory_exists(path)),
        Kind::Text => disk.read_file(path).map(|text| hash(text.as_bytes())),
        Kind::Entries => Some(entries_hash(&disk.get_accessible_entries(path))),
        Kind::RealPath => Some(disk.realpath(path)),
        Kind::OwnIsFile => yes_or_no(Path::new(path).is_file()),
        Kind::OwnIsFolder => yes_or_no(Path::new(path).is_dir()),
        Kind::OwnBytes => std::fs::read(path).ok().as_deref().map(hash),
        Kind::OwnRealPath => Some(System::find_real_path(path)),
    }
}

impl Answers {
    /// Whether the disk gives the same answers now.
    pub fn are_current(&self) -> bool {
        let (next, is_changed) = (AtomicUsize::new(0), AtomicBool::new(false));
        let chunks: Vec<_> = self.0.chunks(CHUNK).collect();
        let work = || {
            while let Some(chunk) = chunks.get(next.fetch_add(1, Ordering::Relaxed)) {
                if is_changed.load(Ordering::Relaxed) {
                    return;
                }
                let mut each = chunk.iter();
                if !each.all(|(kind, path, answer)| answer_now(*kind, path) == *answer) {
                    is_changed.store(true, Ordering::Relaxed);
                }
            }
        };
        std::thread::scope(|scope| {
            for _ in 1..System::processors().min(chunks.len()) {
                // Without one, the others do its work.
                let _ = std::thread::Builder::new().spawn_scoped(scope, work);
            }
            work();
        });
        !is_changed.into_inner()
    }
}
