//! The setting `correctness` turns on many errors, each with a name of its own.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

/// Runs the command on a project, and returns the exit code and the lines.
fn run(name: &str, files: &[(&str, &str)], check: &Value) -> (i32, Vec<String>) {
    let folder = std::env::temp_dir().join(format!("pure-checker-{name}-{}", std::process::id()));
    for (path, text) in files {
        let path = folder.join(path);
        fs::create_dir_all(path.parent().expect("it is in a folder")).expect("it can be made");
        fs::write(path, text).expect("it can be written");
    }
    let folder = folder.canonicalize().expect("it is there");
    let folder_name = folder.to_str().expect("it is a text").replace('\\', "/");
    let typescript = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/typescript");
    let input = json!({
        "folder": folder_name,
        "typescript": typescript,
        "config": { "folder": folder_name, "settings": {}, "check": check },
    });
    let mut lines = vec![];
    let code = pure_checker::run(&["--json".to_owned()], &input.to_string(), &mut |line| {
        lines.push(line.to_owned());
    });
    fs::remove_dir_all(folder).expect("it can be removed");
    if code != 2 {
        let problems: Vec<Value> = serde_json::from_str(&lines.concat()).expect("it is JSON");
        lines = problems
            .iter()
            .map(|problem| {
                let file = problem["fileName"].as_str().unwrap_or_default();
                let file = file.rsplit('/').next().unwrap_or_default();
                format!(
                    "{file}:{} {}",
                    problem["line"],
                    problem["rule"].as_str().unwrap_or_default()
                )
            })
            .collect();
    }
    (code, lines)
}

const STRICT: &str = r#"{ "compilerOptions": { "strict": true, "target": "esnext", "module": "esnext", "moduleResolution": "bundler", "types": [] }, "include": ["*"] }"#;

#[test]
fn has_one_setting_for_all_errors() {
    let code = "export const run = async () => 1;\nrun();\nexport const a: any = 1;";
    let files = [("tsconfig.json", STRICT), ("a.ts", code), ("b.ts", code)];
    let (exit, found) = run("setting", &files, &Value::Null);
    let of = |file: &str| {
        [
            format!("{file}:2 no-floating-promises"),
            format!("{file}:3 no-any"),
        ]
    };
    assert_eq!(found, [of("a.ts"), of("b.ts")].concat());
    assert_eq!(exit, 1);
    let check = json!([{ "files": "b.ts", "rules": { "correctness": false } }]);
    assert_eq!(run("off", &files, &check).1, of("a.ts"));
}

#[test]
fn takes_the_name_of_an_error_only_in_comments() {
    let code = "// pure-program-ignore no-any: a reason\nexport const a: any = [1][0]!;\n// pure-program-ignore no-var: a reason\nexport const b = 1;";
    let files = [("tsconfig.json", STRICT), ("a.ts", code)];
    let (_, found) = run("comments", &files, &Value::Null);
    assert_eq!(found, ["a.ts:2 no-non-null", "a.ts:3 ignores"]);

    let check = json!([{ "rules": { "no-any": false } }]);
    let (exit, lines) = run("names", &files, &check);
    assert_eq!(exit, 2);
    assert!(
        lines[0].contains("\"no-any\" is an error of the rule \"correctness\""),
        "{lines:?}"
    );
}

#[test]
fn says_once_that_types_have_to_be_strict() {
    let files = [
        (
            "tsconfig.json",
            r#"{ "include": ["*"], "compilerOptions": { "strict": false, "types": [] } }"#,
        ),
        ("a.ts", "export const a = 1;"),
        ("b.ts", "export const b = 1;"),
    ];
    assert_eq!(run("strict", &files, &Value::Null).1, [":1 correctness"]);
    let check = json!([{ "rules": { "correctness": false } }]);
    assert_eq!(run("strict-off", &files, &check), (0, vec![]));
}

#[test]
fn needs_types_in_vue_files() {
    let script = "\nconst data = JSON.parse('');\nconst name = data.name;\n</script>\n";
    let (typed, untyped) = (
        format!("<script setup lang=\"ts\">{script}"),
        format!("<script setup>{script}"),
    );
    let files = [
        ("tsconfig.json", STRICT),
        ("Typed.vue", typed.as_str()),
        ("Untyped.vue", untyped.as_str()),
        (
            "node_modules/vue/package.json",
            r#"{ "name": "vue", "version": "3.5.0", "types": "index.d.ts" }"#,
        ),
        (
            "node_modules/vue/index.d.ts",
            "export interface DefineComponent<A = {}, B = {}, C = any> { new (): { $props: A; $data: B; other: C } }",
        ),
    ];
    assert_eq!(
        run("vue", &files, &Value::Null).1,
        ["Typed.vue:3 no-unsafe-any"]
    );
}
