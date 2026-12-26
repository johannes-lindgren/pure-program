//! What is reported does not depend on the number of threads, nor on which files are checked first.

use std::fmt::Write;
use std::fs;
use std::path::Path;

use pure_typescript::System;
use serde_json::{Value, json};

/// The problems of each file, by its name.
fn problems_in(folder: &str, only: Option<&str>, workers: usize) -> Vec<(String, String)> {
    let typescript = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/typescript");
    let rules =
        json!({ "allowed-effects": [{ "allow": [] }], "require-pure": true, "correctness": false });
    let mut input = json!({
        "folder": folder,
        "typescript": typescript,
        "config": { "folder": folder, "settings": {}, "check": [{ "rules": rules }] },
    });
    if let Some(only) = only {
        input["files"] = json!([format!("{folder}/{only}")]);
    }
    let args = ["--format", "sarif", "--workers", &workers.to_string()].map(str::to_owned);
    let mut output = String::new();
    pure_checker::run(
        &args,
        &input.to_string(),
        pure_checker::Terminal::default(),
        &mut |line| output.push_str(line),
    );
    let output: Value = serde_json::from_str(&output).expect("it is JSON");
    let problems = output["runs"][0]["results"]
        .as_array()
        .expect("it is a list");
    let of_problem = |problem: &Value| {
        let place = &problem["locations"][0]["physicalLocation"];
        let file = place["artifactLocation"]["uri"].as_str().expect("a file");
        let name = file.rsplit('/').next().expect("it has a name").to_owned();
        let text = problem["message"]["text"].as_str().expect("a message");
        (name, format!("{} {text}", place["region"]))
    };
    problems.iter().map(of_problem).collect()
}

/// Numbers that look random, but are the same each time.
struct Random(u32);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 16) as usize % end
    }
}

/// Files with functions that call each other, and pass each other on, in many circles.
struct Program {
    random: Random,
    files: usize,
    functions: usize,
}

impl Program {
    fn function(&mut self) -> String {
        let file = self.random.below(self.files);
        format!("f{file}x{}", self.random.below(self.functions))
    }

    fn callback(&mut self) -> String {
        let function = self.function();
        match self.random.below(6) {
            0 => "cb".to_owned(),
            1 => format!("() => {function}(cb, n - 1)"),
            2 => function,
            3 => format!("{function}(cb, n - 1)"),
            4 => "() => 1".to_owned(),
            _ => "box.run".to_owned(),
        }
    }

    fn value(&mut self) -> String {
        let function = self.function();
        let (one, other) = (self.callback(), self.callback());
        match self.random.below(6) {
            0 => format!("{function}({one}, n - 1)"),
            1 => format!("{function}({one}, n)()"),
            2 => one,
            3 => format!("(n > 1 ? {one} : {other})"),
            4 => format!("pick({one}, {other})"),
            _ => "cb()".to_owned(),
        }
    }

    fn statement(&mut self) -> String {
        let function = self.function();
        let (one, other) = (self.callback(), self.callback());
        match self.random.below(12) {
            0..3 => format!("{function}({one}, n);"),
            3 | 4 => format!("use({});", self.value()),
            5 | 6 => "cb();".to_owned(),
            7 => format!("box.run = {one};"),
            8 => format!("items.push({one});"),
            _ => format!("[{one}, {other}].forEach((each: any) => each());"),
        }
    }

    fn file(&mut self, index: usize) -> String {
        let mut code = String::new();
        for file in (0..self.files).filter(|&file| file != index) {
            let names: Vec<_> = (0..self.functions)
                .map(|function| format!("f{file}x{function}"))
                .collect();
            let _ = writeln!(
                code,
                "import {{ {} }} from \"./m{file}\";",
                names.join(", ")
            );
        }
        code.push_str(
            "let count = 0;\n\
             const box: { run: any } = { run: () => count };\n\
             const items: any[] = [];\n\
             const use = (value: any): any => value;\n\
             const pick = (one: any, other: any): any => (count > 1 ? one : other);\n",
        );
        for function in 0..self.functions {
            let statements: Vec<_> = (0..self.random.below(3))
                .map(|_| self.statement())
                .collect();
            let _ = writeln!(
                code,
                "export const f{index}x{function} = (cb: any, n: number): any => {{ {} return {}; }};",
                statements.join(" "),
                self.value()
            );
        }
        code
    }
}

const CONFIG: &str = r#"{ "compilerOptions": { "strict": true, "target": "esnext", "module": "esnext", "moduleResolution": "bundler", "types": [] }, "include": ["*.ts"] }"#;

fn compare(seed: u32) {
    let folder = std::env::temp_dir().join(format!("pure-order-{seed}-{}", std::process::id()));
    fs::create_dir_all(&folder).expect("it can be made");
    fs::write(folder.join("tsconfig.json"), CONFIG).expect("it can be written");
    let mut random = Random(seed);
    let (files, functions) = (2 + random.below(4), 2 + random.below(4));
    let mut program = Program {
        random,
        files,
        functions,
    };
    for index in 0..files {
        let code = program.file(index);
        fs::write(folder.join(format!("m{index}.ts")), code).expect("it can be written");
    }
    let name = System::real_path(folder.to_str().expect("it is a text"));

    let all = problems_in(&name, None, 0);
    assert!(!all.is_empty(), "program {seed} has no problems");
    assert_eq!(problems_in(&name, None, 3), all, "threads, program {seed}");
    for index in 0..files {
        let file = format!("m{index}.ts");
        let alone = problems_in(&name, Some(&file), 0);
        let own = |found: &[(String, String)]| -> Vec<_> {
            let own = found.iter().filter(|(name, _)| *name == file);
            own.cloned().collect()
        };
        assert_eq!(own(&alone), own(&all), "{file} alone, program {seed}");
    }
    fs::remove_dir_all(folder).expect("it can be removed");
}

// Other programs are fine as well. With these, there was a difference before.

#[test]
fn reports_the_same_in_every_order() {
    for seed in [0, 195, 227, 278, 298] {
        compare(seed);
    }
}

#[test]
fn reports_the_same_in_every_order_too() {
    for seed in [5, 312, 358, 437, 484] {
        compare(seed);
    }
}
