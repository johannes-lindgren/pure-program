//! Patterns for files, such as `*.test.ts` in any folder.

use regex::Regex;

fn to_expression(pattern: &str) -> String {
    let mut expression = String::new();
    let mut rest = pattern;
    while let Some(first) = rest.chars().next() {
        let group = rest
            .strip_prefix('{')
            .and_then(|inner| Some(&inner[..inner.find(['{', '}'])?]))
            .filter(|inner| rest[1 + inner.len()..].starts_with('}'));
        let length = if rest.starts_with("**/") {
            expression += "(?:[^/]+/)*";
            3
        } else if rest.starts_with("**") {
            expression += ".*";
            2
        } else if first == '*' {
            expression += "[^/]*";
            1
        } else if first == '?' {
            expression += "[^/]";
            1
        } else if let Some(group) = group {
            let choices: Vec<_> = group.split(',').map(to_expression).collect();
            expression += &format!("(?:{})", choices.join("|"));
            group.len() + 2
        } else {
            expression += &regex::escape(first.encode_utf8(&mut [0; 4]));
            first.len_utf8()
        };
        rest = &rest[length..];
    }
    expression
}

/// Paths have forward slashes, and start in the folder of the config. A folder stands for all files in it.
pub struct Matcher(Vec<Regex>);

impl Matcher {
    pub fn new(patterns: &[String]) -> Result<Self, String> {
        let expression = |pattern: &String| {
            let pattern = pattern.strip_prefix("./").unwrap_or(pattern);
            let expression = to_expression(pattern.strip_suffix('/').unwrap_or(pattern));
            Regex::new(&format!("(?s)^{expression}(?:/.*)?$")).map_err(|error| error.to_string())
        };
        Ok(Self(
            patterns.iter().map(expression).collect::<Result<_, _>>()?,
        ))
    }

    pub fn is_match(&self, path: &str) -> bool {
        self.0.iter().any(|expression| expression.is_match(path))
    }
}

#[cfg(test)]
mod tests {
    use super::Matcher;

    #[test]
    fn matches_files_and_folders() {
        let is_match =
            |pattern: &str, path: &str| Matcher::new(&[pattern.to_owned()]).unwrap().is_match(path);
        assert!(is_match("src", "src/a/b.ts"));
        assert!(is_match("./src/", "src/a.ts"));
        assert!(!is_match("src", "srcs/a.ts"));
        assert!(is_match("**/*.test.ts", "a/b/c.test.ts"));
        assert!(is_match("**/*.test.ts", "c.test.ts"));
        assert!(!is_match("*.ts", "a/b.ts"));
        assert!(is_match("src/{a,b*}.ts", "src/bc.ts"));
        assert!(!is_match("src/{a,b*}.ts", "src/c.ts"));
        assert!(is_match("a{b", "a{b"));
        assert!(is_match("**", "a/b.ts"));
        assert!(!is_match("a.ts", "abts"));
        assert!(!is_match("src", "a/src/a.ts"));
        assert!(is_match("**/src", "a/src/a.ts"));
        assert!(!is_match("**/*.test.ts", "a/btest.ts"));
        assert!(!is_match("src/*/a.ts", "src/b/c/a.ts"));
        assert!(is_match("src/**/a.ts", "src/a.ts"));
        assert!(!is_match("src/?.ts", "src/ab.ts"));
        assert!(is_match("src/[id]/+page.ts", "src/[id]/+page.ts"));
    }
}
