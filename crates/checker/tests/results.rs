//! A result counts another time if nothing changed, and only then.
//!
//! There is a single test, because questions about files do not tell which check asks them.

use std::fs;
use std::path::Path;

use pure_typescript::System;
use serde_json::{Value, json};

struct Repository {
    folder: String,
    is_for_linter: bool,
}

/// Stands in a kept result for what the check found, so that the output tells where that comes from.
const MARK: &str = "this was kept";

impl Repository {
    fn new(name: &str) -> Self {
        let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("it can be made");
        let folder = System::real_path(folder.to_str().expect("it is text"));
        Self {
            folder,
            is_for_linter: false,
        }
    }

    fn write(&self, name: &str, text: &str) {
        let path = Path::new(&self.folder).join(name);
        fs::create_dir_all(path.parent().expect("it is in a folder")).expect("it can be made");
        fs::write(path, text).expect("it can be written");
    }

    fn run(&self, args: &[&str]) -> String {
        let folder = &self.folder;
        let input = json!({
            "folder": folder,
            "config": {
                "folder": folder,
                "settings": {},
                "check": [{ "rules": { "typescript-options": false } }],
            },
            "isForLinter": self.is_for_linter,
            "results": format!("{folder}/kept"),
        });
        let args: Vec<_> = args.iter().map(|&arg| arg.to_owned()).collect();
        let mut output = String::new();
        let terminal = pure_checker::Terminal::default();
        pure_checker::run(&args, &input.to_string(), terminal, &mut |line| {
            output += line;
            output.push('\n');
        });
        output
    }

    /// Puts the mark in everything that is kept.
    fn mark(&self) {
        for entry in fs::read_dir(format!("{}/kept", self.folder)).expect("there is one") {
            let path = entry.expect("it can be read").path();
            let text = fs::read(&path).expect("it can be read");
            let mut kept: Value = serde_json::from_slice(&text).expect("it is JSON");
            for problem in kept["problems"].as_array_mut().expect("it is a list") {
                problem[0]["message"] = MARK.into();
            }
            fs::write(&path, kept.to_string()).expect("it can be written");
        }
    }

    /// Checks everything, and that the next check does not do that again.
    fn check(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(!output.contains(MARK), "an old result counts: {output}");
        self.mark();
        let again = self.run(args);
        assert!(again.contains(MARK), "nothing was kept: {again}");
        output
    }
}

const OPTIONS: &str = r#"{ "compilerOptions": { "strict": true, "module": "esnext", "moduleResolution": "bundler", "noEmit": true, "types": [] } }"#;

/// One after the other, since only one check at a time is recorded.
#[test]
fn keeps_results() {
    keeps_results_until_something_changes();
    keeps_results_for_editors_apart();
}

fn keeps_results_until_something_changes() {
    let repository = Repository::new("results");
    let write = |name: &str, text: &str| repository.write(name, text);
    let check = |args: &[&str]| repository.check(args);
    write("base.json", OPTIONS);
    write(
        "tsconfig.json",
        r#"{ "extends": "./base.json", "include": ["src"] }"#,
    );
    write(
        "src/a.ts",
        "import { b } from './b';\nexport const a: string = b as string;\n",
    );
    write("src/b.d.ts", "export declare const b: unknown;\n");
    assert!(check(&[]).contains("no-assertion"));

    // The number of threads changes nothing.
    assert!(repository.run(&["--workers", "1"]).contains(MARK));
    assert!(!repository.run(&["--no-cache"]).contains(MARK));
    // The same file can be written again.
    write("src/b.d.ts", "export declare const b: unknown;\n");
    assert!(repository.run(&[]).contains(MARK));

    // A file changes, one is new, and one is where an import looks first.
    write("src/b.d.ts", "export declare const b: number;\n");
    assert!(check(&[]).contains("TS2352"));
    write("src/c.ts", "export const c: number = '';\n");
    assert!(check(&[]).contains("TS2322"));
    write("src/b.ts", "export const b = '';\n");
    assert!(!check(&[]).contains("TS2352"));

    // So do the options, also those in another file.
    write(
        "base.json",
        &OPTIONS.replace("true, \"module", "false, \"module"),
    );
    check(&[]);
    fs::remove_file(format!("{}/src/b.ts", repository.folder)).expect("it is there");
    assert!(check(&[]).contains("TS2352"));

    // Other arguments have results of their own.
    check(&["--no-ignores"]);
    assert!(repository.run(&[]).contains(MARK));

    // What is damaged does not count.
    for entry in fs::read_dir(format!("{}/kept", repository.folder)).expect("there is one") {
        let path = entry.expect("it can be read").path();
        let text = fs::read_to_string(&path).expect("it can be read");
        let damaged = text.replace(&format!("{}/", repository.folder), "");
        fs::write(&path, damaged).expect("it can be written");
    }
    assert!(!repository.run(&[]).contains(MARK));
}

fn keeps_results_for_editors_apart() {
    let mut repository = Repository::new("results-for-editors");
    // Without `include`, the folder with the results would belong to the project.
    let options = OPTIONS.replacen('{', r#"{ "include": ["src"],"#, 1);
    repository.write("tsconfig.json", &options);
    repository.write(
        "src/a.ts",
        "export const a: string = JSON.parse('') as string;\nexport const b: string = 1;\n",
    );
    assert!(repository.check(&[]).contains("TS2322"));
    repository.is_for_linter = true;
    let output = repository.check(&[]);
    assert!(output.contains("no-assertion") && !output.contains("TS2322"));
    // Neither takes the place of the other.
    repository.is_for_linter = false;
    assert!(repository.run(&[]).contains(MARK));
}
