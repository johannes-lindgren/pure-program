//! Asks tsrs, and the official TypeScript, about a small project.

use std::collections::BTreeMap;
use std::path::Path;

use pure_typescript::{
    Engine, File, Node, Program, Session, Store, SyntaxKind, System, element_flags,
    find_executable, symbol_flags, type_flags,
};

const FOLDER: &str = "/pure-program-test";

fn official() -> Engine {
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/typescript");
    Engine::Official(find_executable(&packages).expect("run `pnpm install` first"))
}

/// Opens a project with these files, which are not on the disk. The answers must be the same for both.
fn with_files(files: &[(&str, &str)], test: impl for<'a> Fn(&'a Program<'a>)) {
    for engine in [Engine::Tsrs, official()] {
        with_engine(&engine, files, &test);
    }
}

fn with_engine(engine: &Engine, files: &[(&str, &str)], test: impl for<'a> Fn(&'a Program<'a>)) {
    let config = r#"{ "compilerOptions": { "strict": true, "target": "esnext", "module": "esnext", "allowJs": true, "types": [] } }"#;
    let settings = [("tsconfig.json", config)];
    let all = files.iter().chain(&settings);
    let texts: BTreeMap<String, String> = all
        .map(|(name, text)| (format!("{FOLDER}/{name}"), (*text).to_owned()))
        .collect();
    let session = Session::start(engine, "/").expect("TypeScript starts");
    let store = Store::default();
    let program = Program::open(&store, &session, &format!("{FOLDER}/tsconfig.json"), texts)
        .expect("the project opens");
    test(program);
}

fn file<'a>(program: &'a Program<'a>, name: &str) -> &'a File {
    program
        .file(&format!("{FOLDER}/{name}"))
        .expect("the file is there")
}

fn nodes<'a>(file: &'a File, kind: SyntaxKind) -> Vec<Node<'a>> {
    file.root()
        .walk(|_| true)
        .filter(|node| node.is(kind))
        .collect()
}

/// The last place where a name is used.
fn last_named<'a>(file: &'a File, name: &str) -> Node<'a> {
    nodes(file, SyntaxKind::Identifier)
        .into_iter()
        .rfind(|node| node.text() == name)
        .expect("the name is there")
}

#[test]
fn follows_imports_to_declarations() {
    let files = [
        (
            "a.ts",
            "export const total = (a: number, b: number) => a + b;",
        ),
        ("b.ts", "import { total as sum } from './a';\nsum(1, 2);"),
    ];
    with_files(&files, |program| {
        let name = last_named(file(program, "b.ts"), "sum");
        let symbol = program.symbol_at(name).expect("it has a symbol");
        assert!(symbol.has_flags(symbol_flags::ALIAS));
        let declaration = symbol
            .aliased()
            .value_declaration()
            .expect("it is declared");
        assert_eq!(
            declaration.code(),
            "total = (a: number, b: number) => a + b"
        );
        assert_eq!(program.type_at(name.outer()).text(), "number");
        let signature = program.resolved_signature(name.outer());
        assert_eq!(
            signature
                .parameters()
                .iter()
                .map(|parameter| parameter.name())
                .collect::<Vec<_>>(),
            ["a", "b"]
        );
    });
}

#[test]
fn gives_one_file_for_names_that_differ_in_case() {
    if System::is_case_sensitive() {
        return;
    }
    with_files(&[("a.ts", "export const a = 1;")], |program| {
        let other = file(program, "A.TS");
        assert!(std::ptr::eq(other, file(program, "a.ts")));
    });
}

#[test]
fn asks_about_many_places_at_once() {
    let code = "export const list = [1, 2, 3];\n".to_owned() + &"list.map(String);\n".repeat(20);
    with_files(&[("a.ts", &code)], |program| {
        for access in nodes(file(program, "a.ts"), SyntaxKind::PropertyAccessExpression) {
            assert!(program.type_at(access.expression()).is_array());
            assert_eq!(
                program.symbol_at(access).map(|symbol| symbol.name()),
                Some("map")
            );
            assert_eq!(
                program
                    .resolved_signature(access.outer())
                    .return_type()
                    .text(),
                "string[]"
            );
        }
    });
}

#[test]
fn has_positions_as_in_javascript() {
    with_files(
        &[("a.ts", "/* 🎉 */ export const text = `é🎉`;")],
        |program| {
            let declaration = nodes(file(program, "a.ts"), SyntaxKind::VariableDeclaration)[0];
            assert_eq!((declaration.start(), declaration.end()), (22, 34));
            assert_eq!(declaration.code(), "text = `é🎉`");
            assert_eq!(program.type_at(declaration).text_value(), Some("é🎉"));
        },
    );
}

#[test]
fn finds_code_after_types_in_comments() {
    let code = "/** @type {() => void} */ const run = () => { stop(); };\nfunction stop() {}\nmodule.exports = { run };\nstop.now = function () {};";
    with_files(&[("a.js", code)], |program| {
        let file = file(program, "a.js");
        let body = nodes(file, SyntaxKind::ArrowFunction)[0]
            .body()
            .expect("it has code");
        assert_eq!(body.code(), "{ stop(); }");
        // Others can call it.
        let added = program
            .symbol_at(last_named(file, "now"))
            .expect("it has a symbol");
        assert!(added.has_flags(symbol_flags::METHOD));
        assert_eq!(added.declarations()[0].code(), "stop.now");
    });
}

#[test]
fn gives_errors_of_types() {
    with_files(
        &[("a.ts", "export const size: number = 'big';")],
        |program| {
            let [error] = &program.type_diagnostics(&[format!("{FOLDER}/a.ts")])[..] else {
                panic!("one error was expected")
            };
            assert_eq!((error.code, error.pos), (2322, 13));
            assert!(program.any_type().has_flags(type_flags::ANY));
        },
    );
}

#[test]
#[should_panic(expected = "Unhandled case in resolveSignature")]
fn does_not_take_a_missing_answer_for_a_fact() {
    ask_for_no_call(&Engine::Tsrs);
}

#[test]
#[should_panic(expected = "TypeScript cannot answer")]
fn does_not_take_a_missing_answer_of_the_official_one_for_a_fact() {
    ask_for_no_call(&official());
}

fn ask_for_no_call(engine: &Engine) {
    with_engine(engine, &[("a.ts", "export const size = 1;")], |program| {
        let declaration = nodes(file(program, "a.ts"), SyntaxKind::VariableDeclaration)[0];
        // This is no call.
        program.resolved_signature(declaration);
    });
}

#[test]
fn finds_comments() {
    let code = "// é\nconst a = 'http://b'; /* c */ const d = <p> // e {/* f */}</p>;\n/g\\//; `// ${1 /* h */}`";
    let files = [("a.tsx", code), ("b.ts", "let a = 1e20;")];
    with_files(&files, |program| {
        let found: Vec<_> = file(program, "a.tsx")
            .comments()
            .map(|comment| (comment.start, comment.text))
            .collect();
        let expected = [
            (0, "// é"),
            (27, "/* c */"),
            (55, "/* f */"),
            (84, "/* h */"),
        ];
        assert_eq!(found, expected);
        // TypeScript itself would stop at this one.
        assert_eq!(
            nodes(file(program, "b.ts"), SyntaxKind::NumericLiteral).len(),
            1
        );
    });
}

#[test]
fn finds_the_types_of_a_file_at_once() {
    let files = [("a.ts", "export const a = 1;\nexport const b = a + 1;")];
    with_files(&files, |program| {
        let file = file(program, "a.ts");
        program.prepare_types(file);
        assert_eq!(program.type_at(last_named(file, "a")).text(), "1");
        assert_eq!(program.type_at(last_named(file, "b")).text(), "number");
    });
}

#[test]
fn finds_what_an_argument_has_to_be() {
    let code = "declare function run(first: string, ...rest: number[]): void;\nrun('a', 1, 2);";
    with_files(&[("a.ts", code)], |program| {
        let file = file(program, "a.ts");
        let call = nodes(file, SyntaxKind::CallExpression)[0];
        let expected = [0, 1, 2].map(|position| {
            program
                .contextual_type_of_argument(call, position)
                .expect("it is known")
                .text()
        });
        assert_eq!(expected, ["string", "number", "number"]);
        let arguments: Vec<Node> = call.arguments().iter().collect();
        program.prepare_contextual_types(arguments.iter().copied());
        assert_eq!(
            program
                .contextual_type(arguments[0])
                .map(|each| each.text()),
            Some("string")
        );
        assert!(program.contextual_type(call).is_none());
    });
}

#[test]
fn knows_the_parts_of_a_tuple() {
    let code = "declare const a: [string, number?, ...boolean[]];\na;\ndeclare const b: 'b';\nb;";
    with_files(&[("a.ts", code)], |program| {
        let file = file(program, "a.ts");
        let tuple = program.type_at(last_named(file, "a"));
        assert_eq!(
            tuple.element_flags(),
            [
                element_flags::REQUIRED,
                element_flags::OPTIONAL,
                element_flags::REST
            ]
        );
        let text = program.type_at(last_named(file, "b"));
        assert_eq!(text.base_of_literal(), program.string_type());
    });
}

#[test]
fn asks_what_a_value_seems_only_if_it_is_no_object() {
    let code = "declare const a: { b: 1 };\na;\ndeclare const c: string;\nc;";
    with_files(&[("a.ts", code)], |program| {
        let file = file(program, "a.ts");
        let object = program.type_at(last_named(file, "a"));
        assert_eq!(object.apparent(), object);
        let text = program.type_at(last_named(file, "c"));
        assert_eq!(text.apparent().text(), "String");
    });
}

#[test]
fn has_the_statements_of_a_file() {
    let files = [("a.ts", "let a;\nlet b;"), ("empty.ts", "// nothing")];
    with_files(&files, |program| {
        let count = |name| file(program, name).root().statements().len();
        assert_eq!((count("a.ts"), count("empty.ts")), (2, 0));
    });
}

/// Some of these types are known without a question.
#[test]
fn knows_the_types_of_operations() {
    let operators = [
        "+",
        "-",
        "*",
        "/",
        "%",
        "**",
        "&",
        "<<",
        "===",
        "!==",
        "==",
        "!=",
        "<",
        "<=",
        ">",
        ">=",
        "&&",
        "||",
        "??",
        "in",
        "instanceof",
    ];
    let values = [
        "count", "2", "large", "text", "anything", "unknown", "color", "either", "maybe", "Date",
        "never",
    ];
    let mut code = "enum Color { Red, Blue }
        declare const count: number, large: bigint, text: string, anything: any, unknown: unknown;
        declare const color: Color, either: number | bigint, maybe: 1 | 2 | undefined, never: never;\n"
        .to_owned();
    for left in values {
        for right in values {
            for operator in operators {
                code += &format!("({left} {operator} {right});\n");
            }
        }
    }
    let files = [("a.ts", code.as_str())];
    let types_in = |engine: &Engine| {
        let mut found = vec![];
        let found_in = std::cell::RefCell::new(&mut found);
        with_engine(engine, &files, |program| {
            for operation in nodes(file(program, "a.ts"), SyntaxKind::BinaryExpression) {
                let r#type = program.type_at(operation).text().to_owned();
                found_in
                    .borrow_mut()
                    .push(format!("{}: {type}", operation.code()));
            }
        });
        found
    };
    let known = types_in(&Engine::Tsrs);
    assert_eq!(known.len(), values.len() * values.len() * operators.len());
    assert_eq!(known, types_in(&official()));
}
