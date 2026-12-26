//! Checks code in which comments say which lines have an error.

use std::fs;
use std::path::Path;

use pure_typescript::System;
use serde_json::{Value, json};

const CONFIG: &str = r#"{ "compilerOptions": { "strict": true, "noUncheckedIndexedAccess": true, "exactOptionalPropertyTypes": true, "noImplicitReturns": true, "noImplicitOverride": true, "noFallthroughCasesInSwitch": true, "allowUnreachableCode": false, "allowUnusedLabels": false, "target": "esnext", "module": "esnext", "moduleResolution": "bundler", "jsx": "preserve", "lib": ["esnext", "dom"], "types": [] }, "include": ["*"] }"#;

/// A name, and code. A line that ends with `// error` is one that is reported.
pub type Case = (&'static str, &'static str);

/// What the checker finds in each case, each of which is a file of its own.
pub fn problems_in(name: &str, rules: &[&str], before: &str, cases: &[Case]) -> Vec<Vec<Found>> {
    let before = before.trim();
    let folder = std::env::temp_dir().join(format!("pure-cases-{name}-{}", std::process::id()));
    fs::create_dir_all(&folder).expect("it can be made");
    fs::write(folder.join("tsconfig.json"), CONFIG).expect("it can be written");
    let file_of = |index: usize| format!("case{index}.tsx");
    for (index, (_, code)) in cases.iter().enumerate() {
        let text = format!("{before}\n{code}\nexport {{}};\n");
        fs::write(folder.join(file_of(index)), text).expect("it can be written");
    }
    let folder_name = System::real_path(folder.to_str().expect("it is a text"));
    let typescript = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/typescript");
    let mut on = json!({ "correctness": false, "require-pure": false, "allowed-effects": false, "forbidden-effects": false });
    for rule in rules {
        on[rule] = json!(true);
    }
    let input = json!({
        "folder": folder_name,
        "typescript": typescript,
        "config": {
            "folder": folder_name,
            "settings": {},
            "check": [{ "rules": on }],
        },
    });
    let mut lines = String::new();
    let code = pure_checker::run(
        &["--format=sarif".to_owned()],
        &input.to_string(),
        pure_checker::Terminal::default(),
        &mut |line| {
            lines.push_str(line);
        },
    );
    fs::remove_dir_all(folder).expect("it can be removed");
    // The checker hides the message of a panic.
    if code == 2 {
        eprintln!("{name} was not checked: {lines}");
    }
    assert_ne!(code, 2);
    let found: Value = serde_json::from_str(&lines).expect("it is JSON");
    let problems = found["runs"][0]["results"].as_array().expect("it has some");
    let first = before.lines().count() + 1;
    let in_file = |index: usize| {
        let to_found = |problem: &Value| {
            let place = &problem["locations"][0]["physicalLocation"];
            let file = place["artifactLocation"]["uri"].as_str()?;
            let line = place["region"]["startLine"].as_u64()? as usize;
            let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
            file.ends_with(&format!("/{}", file_of(index)))
                .then(|| Found {
                    // An error before the code of the case is one in the test itself.
                    line: line.saturating_sub(first),
                    rule: text(&problem["ruleId"]),
                    message: text(&problem["message"]["text"]),
                })
        };
        problems.iter().filter_map(to_found).collect()
    };
    (0..cases.len()).map(in_file).collect()
}

/// Something that the checker reports. The code of a case starts with an empty line, which is line 0.
#[derive(Debug)]
pub struct Found {
    pub line: usize,
    pub rule: String,
    pub message: String,
}

/// Checks all cases at once.
pub fn check(name: &str, rule: &str, before: &str, cases: &[Case]) {
    check_together(name, &[rule], before, cases);
}

/// The same with several rules that are on.
pub fn check_together(name: &str, rules: &[&str], before: &str, cases: &[Case]) {
    let all = problems_in(name, rules, before, cases);
    let mut wrong = vec![];
    for ((name, code), here) in cases.iter().zip(all) {
        let mut found: Vec<_> = here.iter().map(|problem| problem.line).collect();
        found.dedup();
        let expected: Vec<_> = code
            .lines()
            .enumerate()
            .filter(|(_, line)| line.trim_end().ends_with("// error"))
            .map(|(index, _)| index)
            .collect();
        let is_other = |problem: &Found| !rules.contains(&problem.rule.as_str());
        if found != expected || here.iter().any(is_other) {
            let messages: Vec<_> = here
                .iter()
                .map(
                    |Found {
                         line,
                         rule,
                         message,
                     }| format!("  {line}: {rule} {message}"),
                )
                .collect();
            wrong.push(format!(
                "{name}: expected lines {expected:?}\n{}",
                messages.join("\n")
            ));
        }
    }
    let count = wrong.len();
    if count > 0 {
        eprintln!("{count} wrong:\n{}", wrong.join("\n\n"));
    }
    assert_eq!(count, 0);
}

/// Checks what each case reports, word by word.
#[allow(dead_code, reason = "not every test file has messages")]
pub fn check_messages(name: &str, rule: &str, before: &str, all: &[(Case, &str)]) {
    let cases: Vec<Case> = all.iter().map(|&(case, _)| case).collect();
    let found = problems_in(name, &[rule], before, &cases);
    for ((case, expected), found) in all.iter().zip(found) {
        let messages: Vec<_> = found.iter().map(|each| each.message.as_str()).collect();
        // The checker hides the message of a panic.
        if messages != [*expected] {
            eprintln!("{}:\n{}", case.0, messages.join("\n"));
        }
        assert_eq!(messages, [*expected]);
    }
}
