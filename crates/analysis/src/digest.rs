//! Tells whether the files of a package are still those that were analyzed. The
//! version does not: a package can be patched, linked, or changed by hand, and a new
//! version can have the same code.

use pure_typescript::{Memory, System};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::paths::{find_package_file, folder_of, installed_at};

/// The digests of files that were read, by path. `None` for a file that does not exist.
#[derive(Default)]
pub struct Digests {
    files: Memory<String, Option<String>>,
    packages: Memory<String, Option<String>>,
}

const ALGORITHM: &str = "sha256-";
const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn sha256(text: &str) -> String {
    let bytes = Sha256::digest(text.as_bytes());
    bytes
        .chunks(3)
        .flat_map(|chunk| {
            let bits = (0..3).fold(0, |bits, index| {
                bits << 8 | u32::from(chunk.get(index).copied().unwrap_or(0))
            });
            (0..=chunk.len())
                .map(move |index| char::from(LETTERS[(bits >> (18 - 6 * index) & 63) as usize]))
        })
        .collect()
}

fn read(file_name: &str) -> Option<String> {
    let bytes = System::read_bytes(file_name)?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// What is in `package.json` and decides which file an import leads to. Package managers can add other fields.
const RESOLUTION: [&str; 8] = [
    "type",
    "main",
    "module",
    "jsnext:main",
    "jsnext",
    "browser",
    "exports",
    "imports",
];

fn resolution_in(text: &str) -> Option<String> {
    let content: Value = serde_json::from_str(text).ok()?;
    let fields = match &content {
        Value::Object(content) => RESOLUTION
            .iter()
            .map(|&name| content.get(name).cloned().unwrap_or(Value::Null))
            .collect(),
        _ => Value::Null,
    };
    Some(fields.to_string())
}

/// The folder of the package that a file is in, also if it is linked.
pub fn package_folder_of(file_name: &str) -> String {
    if let Some(folder) = installed_at(file_name) {
        return folder.to_owned();
    }
    let folder = folder_of(file_name);
    find_package_file(folder).map_or(folder.to_owned(), |path| folder_of(&path).to_owned())
}

impl Digests {
    /// For the file that an import leads to, and the files that were read. `None` if one of them does not exist.
    pub fn of(&self, entry: &str, names: &[String]) -> Option<String> {
        let folder = package_folder_of(entry);
        let package = self.packages.get(folder.clone(), || {
            read(&format!("{folder}/package.json"))
                .and_then(|text| resolution_in(&text))
                .map(|text| sha256(&text))
        });
        let mut parts = vec![
            crate::paths::relative(&folder, entry),
            package.unwrap_or("none".to_owned()),
        ];
        for name in names {
            let path = format!("{folder}/{name}");
            let digest = self.files.get(path.clone(), || {
                // Package managers can change how lines end.
                read(&path).map(|text| sha256(&text.replace("\r\n", "\n")))
            })?;
            parts.extend([name.clone(), digest]);
        }
        let all = serde_json::to_string(&parts).ok()?;
        Some(format!("{ALGORITHM}{}", sha256(&all)))
    }
}

/// One digest for a library and what it uses, by the imports that lead there. It starts with what the
/// name of an effect file has, which cannot have capital letters, since some systems do not tell them apart.
pub fn digest_of_all<'d>(digests: impl IntoIterator<Item = (&'d str, &'d str)>) -> String {
    let mut all: Vec<_> = digests.into_iter().collect();
    all.sort_unstable();
    let bytes = Sha256::digest(serde_json::json!(all).to_string());
    let text: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{ALGORITHM}{text}")
}

/// What is enough to tell the files for one version of a library apart.
pub fn short_digest(digest: &str) -> &str {
    let text = digest.strip_prefix(ALGORITHM).unwrap_or(digest);
    text.get(..8).unwrap_or(text)
}

/// Tells later whether these files are still the same. They are named from the package that `entry` belongs to.
pub fn digest_of(entry: &str, names: &[String]) -> Option<String> {
    Digests::default().of(entry, names)
}

#[cfg(test)]
#[test]
fn writes_digests_as_base64url() {
    assert_eq!(sha256("abc"), "ungWv48Bz-pBQUDeXa4iI7ADYaOWF3qctBD_YfIAFa0");
}
