//! The errors of `correctness`, each with a name of its own, and the options that TypeScript needs.

use std::fs;
use std::path::Path;

use pure_checker::Terminal;
use pure_typescript::System;
use serde_json::{Value, json};

/// Runs the command on a project, and returns the exit code and what is wrong where.
fn run(name: &str, files: &[(&str, &str)], check: &Value) -> (i32, Vec<String>) {
    run_with(name, files, check, &[])
}

fn run_with(
    name: &str,
    files: &[(&str, &str)],
    check: &Value,
    args: &[&str],
) -> (i32, Vec<String>) {
    let folder = std::env::temp_dir().join(format!("pure-checker-{name}-{}", std::process::id()));
    for (path, text) in files {
        let path = folder.join(path);
        fs::create_dir_all(path.parent().expect("it is in a folder")).expect("it can be made");
        fs::write(path, text).expect("it can be written");
    }
    let folder_name = System::real_path(folder.to_str().expect("it is a text"));
    let typescript = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/typescript");
    let input = json!({
        "folder": folder_name,
        "typescript": typescript,
        "config": { "folder": folder_name, "settings": {}, "check": check },
    });
    let mut lines = vec![];
    let args: Vec<_> = ["--format", "sarif"]
        .iter()
        .chain(args)
        .map(|&arg| arg.to_owned())
        .collect();
    let code = pure_checker::run(
        &args,
        &input.to_string(),
        Terminal::default(),
        &mut |line| lines.push(line.to_owned()),
    );
    fs::remove_dir_all(folder).expect("it can be removed");
    if code != 2 {
        let output: Value = serde_json::from_str(&lines.concat()).expect("it is JSON");
        let problems = output["runs"][0]["results"]
            .as_array()
            .expect("it is a list");
        lines = problems
            .iter()
            .map(|problem| {
                let place = &problem["locations"][0]["physicalLocation"];
                let file = place["artifactLocation"]["uri"]
                    .as_str()
                    .unwrap_or_default();
                let file = file.rsplit('/').next().unwrap_or_default();
                format!(
                    "{file}:{} {}",
                    place["region"]["startLine"],
                    problem["ruleId"].as_str().unwrap_or_default()
                )
            })
            .collect();
    }
    (code, lines)
}

const STRICT: &str = r#"{ "compilerOptions": { "strict": true, "noUncheckedIndexedAccess": true, "exactOptionalPropertyTypes": true, "noImplicitReturns": true, "noImplicitOverride": true, "noFallthroughCasesInSwitch": true, "allowUnreachableCode": false, "allowUnusedLabels": false, "target": "esnext", "module": "esnext", "moduleResolution": "bundler", "types": [] }, "include": ["*"] }"#;

#[test]
fn turns_errors_off_one_by_one_or_together() {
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
    let check = json!([{ "rules": { "no-any": false } }]);
    let left = ["a.ts:2 no-floating-promises", "b.ts:2 no-floating-promises"];
    assert_eq!(run("one-off", &files, &check).1, left);
    let check = json!([{ "rules": { "no-any": true, "correctness": false } }]);
    assert_eq!(
        run("one-on", &files, &check).1,
        ["a.ts:3 no-any", "b.ts:3 no-any"]
    );
    let check = json!([{ "rules": { "correctness": false } }, { "files": "b.ts", "rules": { "no-any": true } }]);
    assert_eq!(run("later", &files, &check).1, ["b.ts:3 no-any"]);
}

#[test]
fn takes_the_names_of_errors_in_comments_and_in_the_config() {
    let code = "// pure-program-ignore no-any: a reason\nexport const a: any = [1][0]!;\n// pure-program-ignore no-var: a reason\nexport const b = 1;";
    let files = [("tsconfig.json", STRICT), ("a.ts", code)];
    let (_, found) = run("comments", &files, &Value::Null);
    assert_eq!(found, ["a.ts:2 no-non-null", "a.ts:3 ignores"]);

    let mistake = |name: &str, rules: Value| {
        let (exit, lines) = run(name, &files, &json!([{ "rules": rules }]));
        assert_eq!(exit, 2);
        lines.concat()
    };
    let unknown = mistake("unknown", json!({ "no-anny": false }));
    assert!(
        unknown.contains("there is no rule \"no-anny\". These exist: allowed-effects"),
        "{unknown}"
    );
    let wrong = mistake("wrong", json!({ "no-any": "error" }));
    assert!(
        wrong.contains("\"no-any\": it must be true or false"),
        "{wrong}"
    );
}

#[test]
fn accepts_declare_only_in_declaration_files() {
    let code = "export declare const a: string;";
    let files = [
        ("tsconfig.json", STRICT),
        ("a.ts", code),
        ("b.tsx", code),
        ("c.mts", code),
        ("d.d.ts", code),
        ("e.d.mts", code),
        ("f.d.css.ts", code),
        ("globals.d.ts", "declare const version: string;"),
        ("use.ts", "export const length = version.length;"),
    ];
    let (exit, found) = run("declare", &files, &Value::Null);
    assert_eq!(
        found,
        [
            "a.ts:1 no-declare",
            "b.tsx:1 no-declare",
            "c.mts:1 no-declare"
        ]
    );
    assert_eq!(exit, 1);
    let check = json!([{ "rules": { "no-declare": false } }]);
    assert_eq!(run("declare-off", &files, &check), (0, vec![]));

    let code = "// pure-program-ignore no-declare: set by the build\ndeclare const a: string;\nexport const b = a;";
    let files = [("tsconfig.json", STRICT), ("a.ts", code)];
    assert_eq!(run("declare-ignored", &files, &Value::Null), (0, vec![]));
}

/// Uses values of the type `Deep` in many ways.
const USES: &str = r#"
/** @pure */ export const flat = (value: Deep): unknown => { if (Array.isArray(value)) return value.map((each) => flat(each)); return value; };
export const add = (values: Deep[], value: Deep): void => { values.push(value); };
export const copy = (values: Deep[]) => { const result = [...values]; result.push(...values); result.sort(); return result; };
export const text = (value: Deep) => `${value}` + String(value) + JSON.stringify(value);
export const wide = (value: Deep): unknown[] => { const all: unknown[] = [value]; add([value], value); return all; };
export const spread = (value: { a: Deep }) => ({ ...value, a: 1 });
export const is = (value: unknown): value is Deep => typeof value === "string";
export const narrow = (box: { a: Deep | undefined }, f: () => void) => { if (box.a !== undefined) { f(); return box.a; } return undefined; };
export const assign = (box: { a: Deep; b: Deep }, key: "a" | "b", value: Deep) => { box[key] = value; Object.assign(box, { a: value }); return { ...box, [key]: value }; };
export const claim = (value: Deep) => { const a: Deep = lib.get("/"); lib.pick<Deep>("/"); lib.wait<Deep>("/"); const b: Deep = lib.getDeep("/"); return [a, b, value]; };
export const wait = async (value: Deep) => { const a = await value; void Promise.reject(value); if (a) return a; throw value; };
const start: Deep[] = []; export const list = [start, start].concat([start]); for (const each of list) add(each, each[0]!);
enum Kind { One, Two }
class Point { x = 1; }
interface Holder { kind: Kind; point: Point; all: Deep }
export const hold = (all: Deep, holder: { kind: Kind; point: Point; all: Deep[] }): Holder => { const found: Holder = { ...holder, all }; return found; };
"#;

#[test]
fn does_not_stop_at_types_that_contain_themselves() {
    let types = [
        "type Deep = string | readonly Deep[];",
        "type Deep = string | number | null | Deep[];",
        "type Deep = string | [Deep, Deep];",
        "type Deep = string | boolean | Deep[] | { [key: string]: Deep };",
        "type Deep = { value: string; next?: Deep; all: Deep[] };",
        "type Deep = (() => Deep) | string;",
        "type Deep = string | Promise<Deep>;",
        "type Deep = string | Map<string, Deep>;",
        // Each is another type than the one around it.
        "type Lists<T> = T | readonly Lists<T[]>[]; type Deep = Lists<string>;",
        "type Pairs<T> = T | [Pairs<T[]>, Pairs<T[]>]; type Deep = Pairs<string>;",
        "interface Box<T> { value: T; next: Box<T[]> } type Deep = Box<string>;",
    ];
    let options = json!({ "strict": true, "noUncheckedIndexedAccess": true, "exactOptionalPropertyTypes": true, "noImplicitReturns": true, "noImplicitOverride": true, "noFallthroughCasesInSwitch": true, "allowUnreachableCode": false, "allowUnusedLabels": false });
    let mut settings = json!({ "target": "esnext", "module": "esnext", "moduleResolution": "bundler", "types": [], "skipLibCheck": true });
    for (name, value) in options.as_object().expect("it is an object") {
        settings[name] = value.clone();
    }
    let config = json!({ "compilerOptions": settings, "include": ["src"] }).to_string();
    let check = json!([{ "rules": { "pure-modules": true } }]);
    for (index, r#type) in types.iter().enumerate() {
        let library = format!(
            "{} export declare function get<T>(url: string): T; export declare function getDeep<T = Deep>(url: string): T; export declare function pick<T>(url: string): {{ a: T }}; export declare function wait<T>(url: string): Promise<T>;",
            r#type
        );
        let code = format!("import * as lib from \"lib\";\n{type}\n{USES}");
        let files = [
            ("tsconfig.json", config.as_str()),
            (
                "node_modules/lib/package.json",
                r#"{ "name": "lib", "version": "1.0.0", "types": "index.d.ts" }"#,
            ),
            ("node_modules/lib/index.d.ts", &library),
            ("src/a.ts", &code),
        ];
        let name = format!("deep-{index}");
        let (code, found) = run(&name, &files, &check);
        assert_eq!(code, 1, "{type}\n{found:#?}");
        let official = run_with(&name, &files, &check, &["--tsc"]);
        assert_eq!((code, found), official, "{type}");
    }
}

#[test]
fn needs_options_of_typescript() {
    let files = [
        (
            "tsconfig.json",
            r#"{ "include": ["*"], "compilerOptions": { "types": [] } }"#,
        ),
        ("a.ts", "export const a = 1;"),
        ("b.ts", "export const b = 1;"),
    ];
    let expected = ["tsconfig.json:1 typescript-options"];
    assert_eq!(run("options", &files, &Value::Null).1, expected);
    // It is not about code, so the other rules change nothing about that.
    let check = json!([{ "rules": { "correctness": false } }]);
    assert_eq!(run("options-on", &files, &check).1, expected);
    let off = json!({ "typescript-options": false });
    let check = json!([{ "rules": off }]);
    assert_eq!(run("options-off", &files, &check), (0, vec![]));
    let check = json!([{ "files": "old", "rules": off }]);
    assert_eq!(run("options-elsewhere", &files, &check).1, expected);
    let check =
        json!([{ "rules": off }, { "files": "*.json", "rules": { "typescript-options": true } }]);
    assert_eq!(run("options-on-again", &files, &check).1, expected);
    // This one has no code of its own.
    let files = [
        (
            "tsconfig.json",
            r#"{ "files": [], "references": [{ "path": "./app" }] }"#,
        ),
        ("app/tsconfig.json", STRICT),
        ("app/a.ts", "export const a = 1;"),
    ];
    assert_eq!(run("references", &files, &Value::Null), (0, vec![]));
}

#[test]
fn can_forbid_all_comments_that_turn_errors_off() {
    let code = "// pure-program-ignore no-any: why\nexport const a: any = 1;\n// @ts-ignore\nexport const b: string = 1;\nexport const c = '// @ts-ignore';";
    let files = [
        ("tsconfig.json", STRICT),
        ("a.ts", code),
        (
            "types.d.ts",
            "// @ts-expect-error\ndeclare const a: Missing;",
        ),
    ];
    assert_eq!(
        run("ignores", &files, &Value::Null).1,
        ["a.ts:3 no-ts-comment"]
    );
    let all = [
        "a.ts:1 ignores",
        "a.ts:2 no-any",
        "a.ts:3 ignores",
        "types.d.ts:1 ignores",
    ];
    let forbid = ["--no-ignores"];
    assert_eq!(run_with("no-ignores", &files, &Value::Null, &forbid).1, all);
    // The config turns off errors, but not this.
    let check = json!([{ "rules": { "correctness": false, "allowed-effects": false, "require-pure": false } }]);
    assert_eq!(
        run_with("no-ignores-off", &files, &check, &forbid).1,
        ["a.ts:1 ignores", "a.ts:3 ignores", "types.d.ts:1 ignores"]
    );
}
