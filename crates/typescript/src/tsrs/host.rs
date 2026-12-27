//! What tsrs reads: the files on the disk, with some texts in their place, and what content mappers make of them.

use std::collections::BTreeMap;
use std::fmt::Display;
#[cfg(target_os = "wasi")]
use std::sync::LazyLock;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use rustc_hash::{FxHashMap, FxHashSet};
use tsrs_ast::{SourceFile, SourceFileParseOptions};
use tsrs_compiler::{CompilerHost, get_content_mapped_source_files_with, new_compiler_host};
use tsrs_contentmapper::{
    Error as MapperError, Host as Mappers, Mapper, OptionDiagnostic, Project as MapperProject,
    ProjectSpec, Request, SourceFiles, TransformResultFiles,
};
use tsrs_core::{P, tspath};
use tsrs_diagnostics::Message;
use tsrs_tsoptions::{ParseConfigHost, ParsedCommandLine};
#[cfg(target_os = "wasi")]
use tsrs_vfs::wrapvfs::WrappedFS;
use tsrs_vfs::wrapvfs::{Replacements, wrap};
use tsrs_vfs::{FS, FileInfo, FileMode, bundled, cachedvfs, osvfs};

use super::mapper_files::MapperFiles;
use crate::channel::Files;
use crate::record::{RecordedDisk, end_program, is_recording, start_program};
#[cfg(target_os = "wasi")]
use crate::system::System;

pub(super) type Texts = BTreeMap<String, String>;

fn folder_with_slash(path: &str) -> String {
    format!("{}/", tspath::normalize_path(path).trim_end_matches('/'))
}

/// The disk, where everything that a check asks is remembered.
fn disk() -> &'static dyn FS {
    &RecordedDisk
}

/// The disk itself.
pub(crate) fn plain_disk() -> &'static dyn FS {
    #[cfg(target_os = "wasi")]
    {
        // WebAssembly does not know what system it is on.
        static DISK: LazyLock<WrappedFS> = LazyLock::new(|| {
            let replacements = Replacements {
                use_case_sensitive_file_names: Some(Box::new(System::is_case_sensitive)),
                realpath: Some(Box::new(System::find_real_path)),
                ..Replacements::default()
            };
            wrap(osvfs::fs(), replacements)
        });
        &*DISK
    }
    #[cfg(not(target_os = "wasi"))]
    osvfs::fs()
}

/// The files on the disk, except that `texts` count instead, and the types of JavaScript itself.
pub(super) fn files_with(texts: &Arc<Texts>) -> Arc<dyn FS> {
    let disk = disk();
    if texts.is_empty() {
        return Arc::new(bundled::wrap_fs(cachedvfs::from(Arc::new(wrap(
            disk,
            Replacements::default(),
        )))));
    }
    let [exists, read, folders, entries, stat, real] = std::array::from_fn(|_| Arc::clone(texts));
    let replacements = Replacements {
        file_exists: Some(Box::new(move |path| {
            exists.contains_key(path) || disk.file_exists(path)
        })),
        read_file: Some(Box::new(move |path| {
            read.get(path).cloned().or_else(|| disk.read_file(path))
        })),
        directory_exists: Some(Box::new(move |path| {
            let folder = folder_with_slash(path);
            folders.keys().any(|name| name.starts_with(&folder)) || disk.directory_exists(path)
        })),
        get_accessible_entries: Some(Box::new(move |path| {
            let mut found = disk.get_accessible_entries(path);
            let folder = folder_with_slash(path);
            for rest in entries.keys().filter_map(|name| name.strip_prefix(&folder)) {
                match rest.split_once('/') {
                    Some((inner, _)) => found.directories.push(inner.into()),
                    None => found.files.push(rest.into()),
                }
            }
            for names in [&mut found.files, &mut found.directories] {
                names.sort_unstable();
                names.dedup();
            }
            found
        })),
        stat: Some(Box::new(move |path| match stat.get(path) {
            None => disk.stat(path),
            Some(text) => Some(FileInfo {
                name: path.into(),
                size: i64::try_from(text.len()).unwrap_or(i64::MAX),
                mode: FileMode::None,
                mod_time: None,
            }),
        })),
        realpath: Some(Box::new(move |path| {
            if real.contains_key(path) {
                path.into()
            } else {
                disk.realpath(path)
            }
        })),
        ..Replacements::default()
    };
    Arc::new(bundled::wrap_fs(cachedvfs::from(Arc::new(wrap(
        disk,
        replacements,
    )))))
}

/// The files on the disk as `files` gives them.
pub(crate) fn files_over(files: Option<Box<dyn Files>>) -> Arc<dyn FS> {
    let Some(files) = files else {
        return Arc::new(bundled::wrap_fs(disk()));
    };
    let files: Arc<dyn Files> = files.into();
    let reader = Arc::clone(&files);
    let replacements = Replacements {
        file_exists: Some(Box::new(move |path| files.exists(path))),
        read_file: Some(Box::new(move |path| reader.read(path))),
        ..Replacements::default()
    };
    Arc::new(bundled::wrap_fs(wrap(disk(), replacements)))
}

/// Reads a `tsconfig.json`.
pub(super) struct ConfigHost {
    pub files: Arc<dyn FS>,
    pub folder: String,
}

impl ParseConfigHost for ConfigHost {
    fn fs(&self) -> &dyn FS {
        &*self.files
    }

    fn get_current_directory(&self) -> &str {
        &self.folder
    }
}

/// The running content mappers of a project, which are packages, and of those that it refers to. They end when this
/// is dropped.
pub(super) struct RunningMappers {
    mappers: Arc<dyn Mappers>,
    projects: Arc<MapperProjects>,
    /// Records the packages that the mappers consist of, and those that they can look for.
    packages: Mutex<Option<JoinHandle<()>>>,
}

/// Each project has its own. A mapper belongs to the one that names it, which its address tells.
struct MapperProjects {
    projects: Vec<Arc<dyn MapperProject>>,
    owners: FxHashMap<usize, usize>,
}

fn address(mapper: &Mapper) -> usize {
    std::ptr::from_ref(mapper) as usize
}

/// A project, and all that it refers to.
fn projects_of(config: P<ParsedCommandLine>, host: &Host) -> Vec<P<ParsedCommandLine>> {
    let mut seen = FxHashSet::default();
    let mut found = vec![];
    let mut open = vec![config];
    while let Some(next) = open.pop() {
        let config = next.get();
        if seen.insert(config.config_name()) {
            found.push(next);
            let references = config.resolved_project_reference_paths().iter();
            open.extend(references.filter_map(|name| host.reference(name)));
        }
    }
    found
}

impl MapperProjects {
    fn of(mappers: &dyn Mappers, config: P<ParsedCommandLine>, host: &Host) -> Self {
        let mut found = Self {
            projects: vec![],
            owners: FxHashMap::default(),
        };
        for config in projects_of(config, host) {
            let config = config.get();
            let own = config.content_mappers();
            let project = (!own.is_empty()).then(|| {
                mappers.project(ProjectSpec {
                    config_file_name: config.config_name().to_string(),
                    mappers: own.iter().collect(),
                    compiler_options: config.compiler_options(),
                })
            });
            if let Some(project) = project.flatten() {
                let index = found.projects.len();
                let addresses = own.iter().map(|mapper| (address(mapper), index));
                found.owners.extend(addresses);
                found.projects.push(project);
            }
        }
        found
    }

    fn owner(&self, mapper: &Mapper) -> Option<&dyn MapperProject> {
        let &index = self.owners.get(&address(mapper))?;
        Some(&*self.projects[index])
    }
}

impl MapperProject for MapperProjects {
    fn identity(&self, mapper: &Mapper) -> Result<String, MapperError> {
        let owner = self.owner(mapper);
        owner.map_or_else(|| Ok(String::new()), |project| project.identity(mapper))
    }

    fn transform(
        &self,
        mapper: &Mapper,
        request: Request<'_>,
    ) -> Result<TransformResultFiles, MapperError> {
        let owner = self.owner(mapper).ok_or(MapperError::ProjectUnavailable)?;
        owner.transform(mapper, request)
    }

    fn identities(&self) -> Result<Vec<String>, MapperError> {
        let all = self.projects.iter().map(|project| project.identities());
        Ok(all.collect::<Result<Vec<_>, _>>()?.concat())
    }

    fn watched_files(&self) -> Result<Vec<String>, MapperError> {
        let mut files = vec![];
        self.collect_watched_files(&mut files)?;
        Ok(files)
    }

    fn collect_watched_files(&self, files: &mut Vec<String>) -> Result<(), MapperError> {
        let mut projects = self.projects.iter();
        projects.try_for_each(|project| project.collect_watched_files(files))
    }

    fn diagnostics(&self) -> Vec<OptionDiagnostic> {
        let projects = self.projects.iter();
        projects.flat_map(|project| project.diagnostics()).collect()
    }

    fn refresh(&self) -> Result<(), MapperError> {
        self.projects
            .iter()
            .try_for_each(|project| project.refresh())
    }

    fn close(&self) -> Result<(), MapperError> {
        // Each has to end, whatever happens to the others.
        let results: Vec<_> = self
            .projects
            .iter()
            .map(|project| project.close())
            .collect();
        results.into_iter().collect()
    }
}

/// TypeScript code that counts instead of what a mapper would make of a file, by the name of the file, and the
/// extension that the code has.
pub(super) type MadeTexts = FxHashMap<String, (String, String)>;

/// Gives what is already made for some files.
struct WithMadeTexts<'a> {
    project: &'a dyn MapperProject,
    texts: &'a MadeTexts,
}

impl MapperProject for WithMadeTexts<'_> {
    fn identity(&self, mapper: &Mapper) -> Result<String, MapperError> {
        self.project.identity(mapper)
    }

    fn transform(
        &self,
        mapper: &Mapper,
        request: Request<'_>,
    ) -> Result<TransformResultFiles, MapperError> {
        let Some((text, extension)) = self.texts.get(request.file_name) else {
            return self.project.transform(mapper, request);
        };
        Ok(TransformResultFiles {
            text: text.clone(),
            virtual_extension: extension.clone(),
            // None of it comes from the file.
            mappings: Some(tsrs_spanmap::new(&[])),
            ..TransformResultFiles::default()
        })
    }

    fn identities(&self) -> Result<Vec<String>, MapperError> {
        self.project.identities()
    }

    fn watched_files(&self) -> Result<Vec<String>, MapperError> {
        self.project.watched_files()
    }

    fn collect_watched_files(&self, files: &mut Vec<String>) -> Result<(), MapperError> {
        self.project.collect_watched_files(files)
    }

    fn diagnostics(&self) -> Vec<OptionDiagnostic> {
        self.project.diagnostics()
    }

    fn refresh(&self) -> Result<(), MapperError> {
        self.project.refresh()
    }

    /// The mappers belong to the project.
    fn close(&self) -> Result<(), MapperError> {
        Ok(())
    }
}

#[cfg(all(target_os = "wasi", not(target_feature = "atomics")))]
fn start_mappers(_: &str) -> Arc<dyn Mappers> {
    Arc::new(super::page::PageMappers)
}

#[cfg(not(all(target_os = "wasi", not(target_feature = "atomics"))))]
fn start_mappers(locale: &str) -> Arc<dyn Mappers> {
    tsrs_contentmapper::new_host_with_options(
        &tsrs_core::context::Context::background(),
        Arc::new(tsrs_contentmapper::ProcessSpawner),
        tsrs_core::Locale(locale.to_owned()),
        tsrs_contentmapper::HostOptions::default(),
    )
}

/// Records what mappers read before they get a file. That takes about as long as they need to start, so it happens at
/// the same time.
fn record_packages(config: P<ParsedCommandLine>, host: &Host) -> Option<JoinHandle<()>> {
    let configs = projects_of(config, host);
    let record = move || {
        let mut files = MapperFiles::default();
        for config in configs {
            let config = config.get();
            let mappers = config.content_mappers();
            if !mappers.is_empty() {
                files.add_installed(&tspath::get_directory_path(config.config_name()));
            }
            for mapper in mappers {
                files.add_package(&mapper.package_directory);
            }
        }
    };
    std::thread::Builder::new().spawn(record).ok()
}

impl RunningMappers {
    /// Starts none if the project names none, or if the user does not allow it.
    fn start(config: P<ParsedCommandLine>, host: &Host) -> Option<Self> {
        let options = config.compiler_options()?;
        if !options.run_external_code.is_true() {
            return None;
        }
        let packages = is_recording()
            .then(|| record_packages(config, host))
            .flatten();
        let mappers = start_mappers(&options.locale);
        let projects = MapperProjects::of(&*mappers, config, host);
        if projects.projects.is_empty() {
            let _ = mappers.close();
            return None;
        }
        // These read files themselves.
        start_program();
        Some(Self {
            mappers,
            projects: Arc::new(projects),
            packages: Mutex::new(packages),
        })
    }
}

impl RunningMappers {
    /// Records the rest of what the output of the mappers depends on. `folders` are those with files for them.
    fn record(&self, folders: &FxHashSet<String>) {
        // In a page, nobody keeps results.
        if cfg!(all(target_os = "wasi", not(target_feature = "atomics"))) {
            return;
        }
        let mut packages = self.packages.lock().unwrap_or_else(PoisonError::into_inner);
        if !packages.take().is_some_and(|thread| thread.join().is_ok()) {
            return;
        }
        // These are the files that a mapper names itself.
        let Ok(watched) = self.projects.watched_files() else {
            return;
        };
        let mut files = MapperFiles::default();
        for folder in folders {
            files.add_packages_around(folder);
        }
        if watched.iter().all(|name| MapperFiles::add_watched(name)) {
            end_program();
        }
    }
}

impl Drop for RunningMappers {
    fn drop(&mut self) {
        let _ = self.projects.close();
        let _ = self.mappers.close();
    }
}

type References = Mutex<FxHashMap<String, Option<P<ParsedCommandLine>>>>;

/// What a program asks for its files.
#[derive(Clone)]
pub(super) struct Host {
    inner: Arc<dyn CompilerHost>,
    config: P<ParsedCommandLine>,
    /// Each project that this one refers to is only read once, because mappers are known by their address.
    references: Arc<References>,
    mappers: Option<Arc<RunningMappers>>,
    made: Arc<MadeTexts>,
}

fn inner_host(folder: &str, files: Arc<dyn FS>) -> Arc<dyn CompilerHost> {
    let library = bundled::default_lib_path();
    new_compiler_host(folder, files, &library, None, None, None)
}

impl Host {
    pub fn new(folder: &str, files: Arc<dyn FS>, config: P<ParsedCommandLine>) -> Self {
        let host = Self {
            inner: inner_host(folder, files),
            config,
            references: Arc::default(),
            mappers: None,
            made: Arc::default(),
        };
        let mappers = RunningMappers::start(config, &host).map(Arc::new);
        Self { mappers, ..host }
    }

    /// The same for other files, and with other code for those that need a mapper.
    pub fn with_files(&self, files: Arc<dyn FS>, made: MadeTexts) -> Self {
        let inner = inner_host(self.inner.get_current_directory(), files);
        let before = self.made.iter();
        let before = before.map(|(name, made)| (name.clone(), made.clone()));
        Self {
            inner,
            made: Arc::new(before.chain(made).collect()),
            ..self.clone()
        }
    }

    /// Records what the content mappers read, if there are any. `folders` are those with files for them.
    pub fn record_mappers(&self, folders: &FxHashSet<String>) {
        if let Some(mappers) = &self.mappers {
            mappers.record(folders);
        }
    }

    fn reference(&self, name: &str) -> Option<P<ParsedCommandLine>> {
        let is_exact = self.fs().use_case_sensitive_file_names();
        let path = tspath::to_path(name, self.get_current_directory(), is_exact);
        self.get_resolved_project_reference(name, path)
    }
}

impl CompilerHost for Host {
    fn fs(&self) -> &dyn FS {
        self.inner.fs()
    }

    fn default_library_path(&self) -> &str {
        self.inner.default_library_path()
    }

    fn get_current_directory(&self) -> &str {
        self.inner.get_current_directory()
    }

    fn trace(&self, message: &'static Message, args: &[&dyn Display]) {
        self.inner.trace(message, args);
    }

    fn get_source_file(&self, options: SourceFileParseOptions) -> Option<P<SourceFile>> {
        self.inner.get_source_file(options)
    }

    fn get_content_mapped_source_files(
        &self,
        options: SourceFileParseOptions,
        mapper: &Mapper,
    ) -> Result<SourceFiles, MapperError> {
        let project = self.content_mapper_project();
        let with_made = project.as_deref().map(|project| WithMadeTexts {
            project,
            texts: &self.made,
        });
        let project = with_made
            .as_ref()
            .map(|project| project as &dyn MapperProject);
        get_content_mapped_source_files_with(self.fs(), project, options, mapper)
    }

    fn content_mapper_project(&self) -> Option<Arc<dyn MapperProject>> {
        let mappers = self.mappers.as_ref()?;
        Some(Arc::clone(&mappers.projects) as Arc<dyn MapperProject>)
    }

    fn get_resolved_project_reference(
        &self,
        name: &str,
        path: tspath::Path,
    ) -> Option<P<ParsedCommandLine>> {
        // Projects can refer to each other in a circle.
        let own = self.config.config_file;
        if own.is_some_and(|own| own.source_file.path() == &path) {
            return Some(self.config);
        }
        let known = || {
            self.references
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
        };
        if let Some(found) = known().get(name) {
            return *found;
        }
        let found = self.inner.get_resolved_project_reference(name, path);
        // Another thread can have been faster.
        *known().entry(name.to_owned()).or_insert(found)
    }
}
