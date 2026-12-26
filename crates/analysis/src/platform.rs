//! What browsers, Node.js and Cloudflare Workers add to JavaScript.
//!
//! In the code of a project, the types that declare a function tell which list it is in. The
//! code of a library comes without types, so the program that reads it gets those of the
//! platforms. In both, only the functions of the platforms in the settings are known.

use std::fmt;

use indexmap::IndexMap;
use pure_typescript::{File, Node, SyntaxKind as K};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::modules::is_node_module;
use crate::paths::installed_at;

const NODE: &str = include_str!("../../../packages/builtins/node.d.ts");
const CLOUDFLARE: &str = include_str!("../../../packages/builtins/cloudflare.d.ts");

/// A folder that cannot exist, because it is in the place of a file.
const FOLDER: &str = "/__platform__/";

/// Something that code runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Platform {
    Browser,
    Node,
    /// Cloudflare Workers.
    Cloudflare,
}

const ALL: [Platform; 3] = [Platform::Browser, Platform::Node, Platform::Cloudflare];

/// All that some code runs on, such as Node.js with the DOM for tests. The first one decides
/// which build of a library counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Platforms {
    first: Platform,
    /// In the order of [`ALL`].
    is_known: [bool; ALL.len()],
}

impl Platforms {
    fn new(all: &[Platform]) -> Option<Self> {
        Some(Self {
            first: *all.first()?,
            is_known: ALL.map(|each| all.contains(&each)),
        })
    }

    pub fn first(self) -> Platform {
        self.first
    }

    pub fn has(self, platform: Platform) -> bool {
        self.iter().any(|each| each == platform)
    }

    /// The first one, and then the others in a fixed order.
    fn iter(self) -> impl Iterator<Item = Platform> {
        let others = ALL.into_iter().zip(self.is_known);
        let others = others.filter(move |&(each, is_known)| is_known && each != self.first);
        std::iter::once(self.first).chain(others.map(|(each, _)| each))
    }

    pub fn names(self) -> impl Iterator<Item = &'static str> {
        self.iter().map(|each| match each {
            Platform::Browser => "browser",
            Platform::Node => "node",
            Platform::Cloudflare => "cloudflare",
        })
    }
}

/// All of them, with the libraries for browsers.
impl Default for Platforms {
    fn default() -> Self {
        Self {
            first: Platform::Browser,
            is_known: [true; ALL.len()],
        }
    }
}

impl From<Platform> for Platforms {
    fn from(only: Platform) -> Self {
        Self {
            first: only,
            is_known: ALL.map(|each| each == only),
        }
    }
}

impl fmt::Display for Platforms {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<_> = self.names().collect();
        formatter.write_str(&names.join(" and "))
    }
}

impl Serialize for Platforms {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(self.iter())
    }
}

impl<'de> Deserialize<'de> for Platforms {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let all = Vec::deserialize(deserializer)?;
        Self::new(&all).ok_or_else(|| serde::de::Error::custom("the list is empty"))
    }
}

/// The setting `platform`.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum Setting {
    All(Platforms),
    /// By the full path of the `tsconfig.json`.
    Each(IndexMap<String, Platforms>),
}

/// Who declares something that is not part of a library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    /// TypeScript, with the types of JavaScript and of browsers.
    TypeScript,
    Node,
    Cloudflare,
}

impl Origin {
    /// Where the functions are that only this one has.
    pub fn platform(self) -> Platform {
        match self {
            Self::TypeScript => Platform::Browser,
            Self::Node => Platform::Node,
            Self::Cloudflare => Platform::Cloudflare,
        }
    }
}

/// The types for the code of libraries, as file names with their texts. `first` is one of the files that are read.
pub fn types_for(platforms: Platforms, first: &str) -> Vec<(String, String)> {
    let files = [
        (Platform::Node, "node", NODE),
        (Platform::Cloudflare, "cloudflare", CLOUDFLARE),
    ];
    let wanted = files.into_iter().filter(|(own, ..)| platforms.has(*own));
    wanted
        .map(|(_, name, text)| (format!("{first}{FOLDER}{name}.d.ts"), text.to_owned()))
        .collect()
}

/// Whether a platform itself has this module, so that no package is looked for.
pub fn is_built_in(platforms: Platforms, specifier: &str) -> bool {
    (platforms.has(Platform::Node) && is_node_module(specifier))
        || (platforms.has(Platform::Cloudflare) && is_cloudflare_module(specifier))
}

/// Whether an import path leads to a module that comes with Cloudflare Workers.
pub fn is_cloudflare_module(specifier: &str) -> bool {
    specifier.starts_with("cloudflare:")
}

/// Whether `wrangler types` wrote this file. It tells so in the comments at the start.
fn is_from_wrangler(file: &File) -> bool {
    installed_at(&file.file_name).is_none()
        && file
            .text
            .as_str()
            .lines()
            .map(str::trim)
            .take_while(|line| line.is_empty() || line.starts_with("//") || line.starts_with("/*"))
            .any(|line| line.starts_with("// Runtime types generated with workerd@"))
}

/// Whose types these are, apart from those that TypeScript brings.
pub fn origin_of(file: &File) -> Option<Origin> {
    let name = &file.file_name;
    if let Some((_, own)) = name.rsplit_once(FOLDER) {
        return Some(match own {
            "cloudflare.d.ts" => Origin::Cloudflare,
            _ => Origin::Node,
        });
    }
    match installed_at(name) {
        // `@types/node` takes `fetch` and what belongs to it from `undici-types`.
        Some(package) => ["@types/node", "undici-types"]
            .iter()
            .any(|own| is_package(package, own))
            .then_some(Origin::Node)
            .or_else(|| {
                is_package(package, "@cloudflare/workers-types").then_some(Origin::Cloudflare)
            }),
        None => {
            (file.is_declaration_file() && is_from_wrangler(file)).then_some(Origin::Cloudflare)
        }
    }
}

fn is_package(folder: &str, name: &str) -> bool {
    folder
        .strip_suffix(name)
        .is_some_and(|start| start.ends_with("/node_modules/"))
}

/// The module that a declaration is in: `fs` for `declare module "node:fs"`. What is in
/// `declare global` in there is in none.
pub fn module_around<'a>(declaration: Node<'a>) -> Option<&'a str> {
    let names = declaration
        .ancestors()
        .filter(|node| node.is(K::ModuleDeclaration))
        .filter_map(Node::name);
    let name = names
        .into_iter()
        .find(|name| name.is(K::StringLiteral) || name.text() == "global")?;
    let is_module = name.is(K::StringLiteral);
    is_module.then(|| without_node_prefix(name.text()))
}

pub fn without_node_prefix(specifier: &str) -> &str {
    specifier.strip_prefix("node:").unwrap_or(specifier)
}
