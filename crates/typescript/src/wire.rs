//! The answers of TypeScript, as they are sent.

use std::borrow::Cow;

use serde::{Deserialize, Serialize};

/// Names a symbol in a question. Some belong to a file, and others only exist in the program.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Reference<'j> {
    pub kind: u8,
    #[serde(borrow, default, skip_serializing_if = "Option::is_none")]
    pub file: Option<FileReference<'j>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<u64>,
    pub id: u64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FileReference<'j> {
    #[serde(borrow)]
    pub file_name: Cow<'j, str>,
    #[serde(borrow)]
    pub path: Cow<'j, str>,
    #[serde(borrow)]
    pub content_hash: Cow<'j, str>,
    #[serde(borrow)]
    pub parse_options_key: Cow<'j, str>,
    pub script_kind: u32,
    #[serde(borrow)]
    pub node_id: Cow<'j, str>,
}

impl FileReference<'_> {
    pub fn into_owned(self) -> FileReference<'static> {
        FileReference {
            file_name: self.file_name.into_owned().into(),
            path: self.path.into_owned().into(),
            content_hash: self.content_hash.into_owned().into(),
            parse_options_key: self.parse_options_key.into_owned().into(),
            script_kind: self.script_kind,
            node_id: self.node_id.into_owned().into(),
        }
    }
}

/// Another symbol, which was not sent itself.
#[derive(Clone, Debug, Deserialize)]
pub(crate) struct SymbolLink<'j> {
    pub id: u64,
    #[serde(borrow, default)]
    pub file: Option<Cow<'j, str>>,
}

/// What a symbol is known by: its file, or 0 if it has none, and its own number.
pub(crate) type SymbolId = (u64, u64);

impl SymbolLink<'_> {
    pub fn id(&self) -> SymbolId {
        (self.file.as_deref().map_or(0, number), self.id)
    }
}

pub(crate) fn number(text: &str) -> u64 {
    text.parse().expect("files have numbers")
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SymbolResponse<'j> {
    #[serde(borrow)]
    pub reference: Reference<'j>,
    #[serde(borrow)]
    pub name: Cow<'j, str>,
    pub flags: u32,
    #[serde(borrow, default)]
    pub declarations: Vec<Cow<'j, str>>,
    #[serde(borrow, default)]
    pub value_declaration: Option<Cow<'j, str>>,
    #[serde(borrow, default)]
    pub parent: Option<SymbolLink<'j>>,
}

impl SymbolResponse<'_> {
    pub fn id(&self) -> SymbolId {
        (
            self.reference
                .file
                .as_ref()
                .map_or(0, |file| number(&file.node_id)),
            self.reference.id,
        )
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TypeResponse<'j> {
    pub id: u32,
    pub flags: u32,
    #[serde(default)]
    pub object_flags: u32,
    #[serde(default)]
    pub is_tuple_type: bool,
    #[serde(default)]
    pub element_flags: Option<Vec<u32>>,
    #[serde(default)]
    pub value: Option<serde_json::Value>,
    #[serde(default)]
    pub target: Option<u32>,
    #[serde(borrow, default)]
    pub symbol: Option<SymbolLink<'j>>,
    #[serde(borrow, default)]
    pub alias_symbol: Option<SymbolLink<'j>>,
    #[serde(default)]
    pub alias_type_arguments: Option<Vec<u32>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SignatureResponse<'j> {
    pub id: u32,
    #[serde(borrow, default)]
    pub declaration: Option<Cow<'j, str>>,
    #[serde(default)]
    pub type_parameters: Option<Vec<u32>>,
    #[serde(borrow, default)]
    pub parameters: Option<Vec<SymbolLink<'j>>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct IndexInfoResponse<'j> {
    #[serde(borrow)]
    pub key_type: TypeResponse<'j>,
    #[serde(borrow)]
    pub value_type: TypeResponse<'j>,
    #[serde(default)]
    pub is_readonly: bool,
    #[serde(borrow, default)]
    pub declaration: Option<Cow<'j, str>>,
}

/// Where a declaration is: `<number of the node>.<kind>.#<number of the file>.<path>`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Handle<'j> {
    pub index: u32,
    pub kind: u32,
    pub file: u64,
    pub path: &'j str,
}

impl<'j> Handle<'j> {
    pub fn parse(text: &'j str) -> Self {
        let read = || {
            let (index, rest) = text.split_once('.')?;
            let (kind, rest) = rest.split_once('.')?;
            let (file, path) = rest.strip_prefix('#')?.split_once('.')?;
            Some(Handle {
                index: index.parse().ok()?,
                kind: kind.parse().ok()?,
                file: file.parse().ok()?,
                path,
            })
        };
        read().unwrap_or_else(|| panic!("TypeScript names a declaration in an unknown way: {text}"))
    }
}
