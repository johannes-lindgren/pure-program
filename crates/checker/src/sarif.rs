//! The format of the standard SARIF 2.1.0, which GitHub and other tools read.

use std::collections::BTreeMap;

use indexmap::IndexSet;
use serde_json::{Value, json};

use crate::rule::{Problem, Related};

/// Paths can have any character, but a URI cannot.
fn uri_of(path: &str) -> String {
    let encoded = path.bytes().fold(String::new(), |mut uri, byte| {
        if byte.is_ascii_alphanumeric() || b"/-._~:".contains(&byte) {
            uri.push(byte.into());
        } else {
            uri += &format!("%{byte:02X}");
        }
        uri
    });
    // On Windows, a path starts with the name of a drive.
    let slash = if path.starts_with('/') { "" } else { "/" };
    format!("file://{slash}{encoded}")
}

fn result_of(problem: &Problem, rules: &IndexSet<&str>) -> Value {
    let mut result = json!({
        "ruleId": problem.rule,
        "ruleIndex": rules.get_index_of(problem.rule.as_str()),
        "level": "error",
        "message": { "text": problem.message },
    });
    if !problem.file_name.is_empty() {
        result["locations"] = json!([{
            "physicalLocation": {
                "artifactLocation": { "uri": uri_of(&problem.file_name) },
                "region": {
                    "startLine": problem.line,
                    "startColumn": problem.column,
                    "endLine": problem.end_line,
                    "endColumn": problem.end_column,
                },
            },
        }]);
    }
    let related: Vec<_> = problem
        .related()
        .map(|Related { place, message }| {
            json!({
                "physicalLocation": {
                    "artifactLocation": { "uri": uri_of(&place.file_name) },
                    "region": {
                        "startLine": place.line,
                        "startColumn": place.column,
                        "endLine": place.end_line,
                        "endColumn": place.end_column,
                    },
                },
                "message": { "text": message },
            })
        })
        .collect();
    if !related.is_empty() {
        result["relatedLocations"] = related.into();
    }
    result
}

/// `descriptions` say what a rule is about.
pub fn sarif(problems: &[Problem], descriptions: &BTreeMap<String, String>) -> Value {
    let rules: IndexSet<_> = problems
        .iter()
        .map(|problem| problem.rule.as_str())
        .collect();
    let results: Vec<_> = problems
        .iter()
        .map(|problem| result_of(problem, &rules))
        .collect();
    let rules: Vec<_> = rules
        .iter()
        .map(|&rule| {
            let description = descriptions.get(rule).map_or(rule, String::as_str);
            json!({ "id": rule, "shortDescription": { "text": description } })
        })
        .collect();
    json!({
        "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
        "version": "2.1.0",
        "runs": [{
            "tool": {
                "driver": {
                    "name": "pure-program",
                    "informationUri": "https://github.com/johannes-lindgren/pure-program",
                    "rules": rules,
                },
            },
            "columnKind": "utf16CodeUnits",
            "results": results,
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::uri_of;

    #[test]
    fn writes_paths_as_uris() {
        assert_eq!(uri_of("/app/a b/ü.ts"), "file:///app/a%20b/%C3%BC.ts");
        assert_eq!(uri_of("C:/app/[id].ts"), "file:///C:/app/%5Bid%5D.ts");
    }
}
