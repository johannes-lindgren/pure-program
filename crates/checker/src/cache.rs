//! Works out the effects of libraries during a check, and keeps them in a folder.
//!
//! Each import path has a file there. It counts as long as the files of the library, and of
//! everything that this uses, are the same. Only what the check has to know gets one.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Instant;

use pure_analysis::{
    EffectFiles, Generator, LibraryEffects, NotGenerated, Target, join, package_id_of,
    parse_library_effects,
};
use pure_typescript::{ResolvedModule, System};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::effect_index::write_lines;
use crate::generate::{content_of, read_apart};
use crate::project::Input;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CacheOptions {
    pub folder: String,
    /// The version of this program.
    pub version: String,
    /// Whether the config names the folder. Then its files can be under version control.
    pub is_chosen: bool,
}

/// The content of the file, or why there is none.
type Answer = Result<Value, Option<String>>;

/// By import path, and by the file that it leads to, since a library can be installed more than once.
type Known = HashMap<(String, String), Arc<OnceLock<Answer>>>;

pub struct Cache {
    options: CacheOptions,
    target: Target,
    is_frozen: bool,
    /// What the processes get that read libraries.
    input: Value,
    known: Mutex<Known>,
}

/// Such as `react-dom+client.json`. No name can lead out of the folder.
fn file_name_of(specifier: &str) -> String {
    let mut name = String::new();
    for byte in specifier.bytes() {
        match byte {
            b'/' => name.push('+'),
            b'@' | b'-' | b'_' | b'.' => name.push(byte.into()),
            _ if byte.is_ascii_alphanumeric() => name.push(byte.into()),
            _ => name += &format!("%{byte:02X}"),
        }
    }
    name + ".json"
}

/// Two checks can run at once, and none may read a part of a file.
fn write(folder: &str, name: &str, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    let part = join(folder, &format!("{name}.{}.part", std::process::id()));
    std::fs::write(&part, text)
        .and_then(|()| std::fs::rename(&part, join(folder, name)))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })
}

impl Cache {
    /// `None` if the one who asks does not want this.
    pub fn of(input: &Input) -> Option<Self> {
        let options = input.cache.clone()?;
        let target = input.config.settings.target();
        // Settings of the project do not go into the files.
        let own = json!({
            "folder": input.folder,
            "typescript": input.typescript,
            "memory": input.memory,
            "usesOfficial": input.uses_official,
            "generate": {
                "version": options.version,
                "target": {
                    "productionOnly": target.production_only,
                    "platform": target.platform.name(),
                },
            },
        });
        Some(Self {
            options,
            target,
            is_frozen: input.is_frozen,
            input: own,
            known: Mutex::default(),
        })
    }

    fn read(&self, files: &EffectFiles, name: &str, library: &ResolvedModule) -> Option<Value> {
        let text = System::read_file(&join(&self.options.folder, name))?;
        // One that is damaged is made again.
        let content: Value = serde_json::from_str(&text).ok()?;
        let made = parse_library_effects(content.clone(), name).ok()?;
        let is_current = made.checker.as_ref() == Some(&self.options.version)
            && files.staleness(&made, library).is_none();
        is_current.then_some(content)
    }

    fn make(
        &self,
        files: &EffectFiles,
        specifier: &str,
        name: &str,
        library: &ResolvedModule,
    ) -> Result<Value, String> {
        let start = Instant::now();
        let mut answer = read_apart(&self.input, &[&library.resolved_file_name])?;
        let made = answer.entry_points.pop().ok_or("it has no exports")?;
        let made_by = (&*self.options.version, self.target);
        let content = content_of(files, (specifier, library), &answer, made, made_by)?;
        let saved = write(&self.options.folder, name, &(write_lines(&content) + "\n"));
        let mut line = format!(
            "Read the code of {specifier} {} ({:.1} s)",
            package_id_of(library).version,
            start.elapsed().as_secs_f64()
        );
        if !answer.is_complete {
            line += ". It took too long, so some of its functions count as unknown";
        }
        if let Err(error) = saved {
            line += &format!(
                ". The next check has to do that again, because {} cannot be written: {error}",
                self.options.folder
            );
        }
        // The problems go to the standard output.
        eprintln!("{line}");
        Ok(content.into())
    }

    fn find(
        &self,
        files: &EffectFiles,
        specifier: &str,
        library: &ResolvedModule,
    ) -> Result<Value, Option<String>> {
        let name = &file_name_of(specifier);
        if let Some(content) = self.read(files, name, library) {
            return Ok(content);
        }
        if self.is_frozen {
            return Err(None);
        }
        self.make(files, specifier, name, library).map_err(Some)
    }
}

impl Generator for Cache {
    fn effects_of(
        &self,
        files: &EffectFiles,
        specifier: &str,
        library: &ResolvedModule,
    ) -> Result<LibraryEffects, NotGenerated> {
        let key = (specifier.to_owned(), library.resolved_file_name.clone());
        let known = self.known.lock();
        let cell = known
            .unwrap_or_else(PoisonError::into_inner)
            .entry(key)
            .or_default()
            .clone();
        // Other threads that need the same library wait here, and the rest goes on.
        let answer = cell.get_or_init(|| self.find(files, specifier, library));
        let made = match answer {
            Ok(content) => parse_library_effects(content.clone(), specifier).map_err(Some),
            Err(reason) => Err(reason.clone()),
        };
        let is_committed = self.is_frozen && self.options.is_chosen;
        made.map_err(|reason| NotGenerated {
            reason,
            todo: is_committed.then(|| {
                "run `pure-program check` without `--frozen`, and commit what it writes".to_owned()
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::file_name_of;

    #[test]
    fn stays_in_the_folder() {
        assert_eq!(
            file_name_of("@mui/material/Button"),
            "@mui+material+Button.json"
        );
        assert_eq!(file_name_of("a/../../b"), "a+..+..+b.json");
        assert_eq!(file_name_of("a\\..:b"), "a%5C..%3Ab.json");
    }
}
