//! Small pieces of code, and what is reported in each. One project holds all of them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use pure_correctness::{
    Correctness, Errors, NAMES, Problem, UNSAFE_MUTATION, UNSAFE_NARROWING, UNSAFE_SPREAD,
    WRONG_DECLARATION, WRONG_EFFECTS,
};
use pure_typescript::{Engine, Program, Session, Store, find_executable};
use serde_json::{Value, json};

const FOLDER: &str = "/pure-correctness-test";

/// Code, and the places in it that are reported.
type Case = (&'static str, &'static [&'static str]);

/// The problems in each text. Each is a module of its own. tsrs and the official TypeScript must lead to the same.
fn problems_in(codes: &[String], options: &Value) -> Vec<Vec<Problem>> {
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../packages/typescript");
    let executable = find_executable(&packages).expect("run `pnpm install` first");
    let expected = problems_with(&Engine::Official(executable), codes, options);
    let found = problems_with(&Engine::Tsrs, codes, options);
    for ((code, expected), found) in codes.iter().zip(&expected).zip(&found) {
        assert_eq!(format!("{found:#?}"), format!("{expected:#?}"), "{code}");
    }
    found
}

fn problems_with(engine: &Engine, codes: &[String], options: &Value) -> Vec<Vec<Problem>> {
    let mut settings = json!({ "strict": true, "target": "esnext", "module": "esnext", "lib": ["esnext", "dom"], "jsx": "preserve", "types": [], "moduleResolution": "bundler" });
    for (name, value) in options.as_object().expect("it is an object") {
        settings[name] = value.clone();
    }
    let name_of = |index: usize| format!("{FOLDER}/case{index}.tsx");
    let mut texts: BTreeMap<String, String> = codes
        .iter()
        .enumerate()
        .map(|(index, code)| (name_of(index), format!("{code}\nexport {{}};")))
        .collect();
    let config = format!("{FOLDER}/tsconfig.json");
    texts.insert(
        config.clone(),
        json!({ "compilerOptions": settings }).to_string(),
    );
    let library = format!("{FOLDER}/node_modules/library");
    let package = json!({ "name": "library", "version": "1.0.0", "types": "index.d.ts" });
    texts.insert(format!("{library}/package.json"), package.to_string());
    texts.insert(format!("{library}/index.d.ts"), LIBRARY.to_owned());
    let session = Session::start(engine, "/").expect("TypeScript starts");
    let store = Store::default();
    let program = Program::open(&store, &session, &config, texts).expect("the project opens");
    let correctness = Correctness::new(program);
    let check = |index: usize| {
        let file = program.file(&name_of(index)).expect("the file is there");
        let problems = correctness.check(file, Errors::all());
        // Turning off all other errors does not change what one finds.
        for &name in NAMES {
            let mut expected = problems.clone();
            expected.retain(|problem| problem.name == name);
            let found = correctness.check(file, Errors::one(name));
            assert_eq!(found, expected, "only {name}: {}", codes[index]);
        }
        problems
    };
    (0..codes.len()).map(check).collect()
}

/// The places that one error names. The code has only ASCII characters, so all ways to count are the same.
fn places<'c>(code: &'c str, problems: &[Problem], name: &str) -> Vec<&'c str> {
    problems
        .iter()
        .filter(|problem| problem.name == name)
        .map(|problem| &code[problem.start as usize..problem.end as usize])
        .collect()
}

fn check_all(rules: &[(&str, &[Case])], before: &str, options: &Value) {
    let all: Vec<(&str, String, &[&str])> = rules
        .iter()
        .flat_map(|(name, cases)| {
            cases
                .iter()
                .map(move |(code, expected)| (*name, format!("{before}{code}"), *expected))
        })
        .collect();
    let codes: Vec<String> = all.iter().map(|(_, code, _)| code.clone()).collect();
    let found = problems_in(&codes, options);
    let wrong: Vec<String> = all
        .iter()
        .zip(&found)
        .filter_map(|((name, code, expected), problems)| {
            let actual = places(code, problems, name);
            let messages: Vec<&str> = problems
                .iter()
                .filter(|problem| problem.name == *name)
                .map(|problem| problem.message.as_str())
                .collect();
            (actual != *expected).then(|| {
                format!(
                    "{name}: {code}\n  expected {expected:?}\n  found    {actual:?}\n  {messages:?}"
                )
            })
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n\n"));
}

/// Values that the code of [`UNSAFE`] can use.
const BEFORE_UNSAFE: &str = "interface User { name: string; age?: number } declare const user: User; declare const text: string | undefined; declare const unknown: unknown; declare const data: any; ";

const UNSAFE: &[(&str, &[Case])] = &[
    (
        "no-assertion",
        &[
            ("export const a = {} as User;", &["{} as User"]),
            ("export const a = text as string;", &["text as string"]),
            ("export const a = unknown as User;", &["unknown as User"]),
            (
                "export const a = 1 as unknown as User;",
                &["1 as unknown as User"],
            ),
            ("export const a = data as User;", &["data as User"]),
            (
                "export const a = user as unknown as Map<string, User>;",
                &["user as unknown as Map<string, User>"],
            ),
            (
                "export const f = ((x: string) => x) as (x: string) => number;",
                &["((x: string) => x) as (x: string) => number"],
            ),
            ("export const f = <T,>(x: unknown) => x as T;", &["x as T"]),
            (
                r#"export const f = (x: string) => x as "a" | "b";"#,
                &[r#"x as "a" | "b""#],
            ),
            (
                r#"export const a = user as { name: string }; export const b = "a" as string;"#,
                &[],
            ),
            ("export const a = [] as string[];", &[]),
            ("export const a = { b: 1 } as const;", &[]),
            (r#"export const a = { name: "a" } satisfies User;"#, &[]),
            ("export const a = user as unknown;", &[]),
        ],
    ),
    (
        "no-non-null",
        &[
            ("export const a = text!;", &["text!"]),
            ("export const a = text!.length;", &["text!"]),
            ("export const a = [1][0]!;", &["[1][0]!"]),
            ("let a!: string; export const f = () => a;", &["a"]),
            ("export class A { b!: string }", &["b"]),
            ("export const a = !text; export const b = !!text;", &[]),
            ("export const a = text !== undefined;", &[]),
            (
                "export class A { b?: string } export const c = text?.length;",
                &[],
            ),
        ],
    ),
    (
        "no-unsafe-any",
        &[
            ("export const a = data.name;", &["data"]),
            ("export const a = data.user.name.first();", &["data"]),
            ("export const a = data[0];", &["data"]),
            ("data();", &["data"]),
            ("new data();", &["data"]),
            ("data`a`;", &["data"]),
            (
                r#"export const a: User = JSON.parse("{}");"#,
                &[r#"JSON.parse("{}")"#],
            ),
            (
                r#"export const a = JSON.parse("{}").name;"#,
                &[r#"JSON.parse("{}")"#],
            ),
            ("const f = (x: string) => x; f(data);", &["data"]),
            (
                "export const f = (): string => { return data; };",
                &["data"],
            ),
            ("export const f = (): string => data;", &["data"]),
            (
                "const list: any[] = []; export const a: string[] = list;",
                &["list"],
            ),
            (
                r#"let a = ""; a = data; export const f = () => a;"#,
                &["data"],
            ),
            ("export const a: User = { name: data };", &["data"]),
            ("export const { name } = data;", &["data"]),
            ("export const f = ({ name }: any) => 1;", &["{ name }"]),
            (
                "declare global { namespace JSX { interface IntrinsicElements { p: { title: string } } interface Element {} } } export const a = <p title={data} />; export const b = <p {...data} />;",
                &["data", "data"],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async () => { const a: User = await load(); return a; };"#,
                &[r#"await load()"#],
            ),
            (
                r#"declare const load: () => Promise<any>; let a: User = { name: "" }; export const f = async () => { a = await load(); return a; };"#,
                &[r#"await load()"#],
            ),
            (
                r#"declare const load: () => Promise<any>; const use = (user: User) => user; export const f = async () => use(await load());"#,
                &[r#"await load()"#],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async (): Promise<{ user: User }> => ({ user: await load() });"#,
                &[r#"await load()"#],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async (): Promise<User> => await load();"#,
                &[r#"await load()"#],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async (): Promise<User> => load();"#,
                &[r#"load()"#],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async (): Promise<User> => { return load(); };"#,
                &[r#"load()"#],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async (): Promise<User> => { return await load(); };"#,
                &[r#"await load()"#],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async (ok: boolean): Promise<User> => (ok ? load() : { name: "" });"#,
                &[r#"load()"#],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = (): Promise<User> => Promise.resolve().then<User>(() => load());"#,
                &[r#"load()"#],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async (ok: boolean) => { const a: User = await (ok ? load() : load()); return a; };"#,
                &[r#"await (ok ? load() : load())"#],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async () => { const a: User = await JSON.parse(""); return a; };"#,
                &[r#"JSON.parse("")"#],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async () => { const a: string[] = await (async (): Promise<any[]> => [])(); return a; };"#,
                &[r#"await (async (): Promise<any[]> => [])()"#],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async () => (await load()).name;"#,
                &[r#"(await load())"#],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async () => { const a = await load(); return a; };"#,
                &[],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async (): Promise<unknown> => load(); export const g = async (): Promise<unknown> => await load();"#,
                &[],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async () => { const a: unknown = await load(); await load(); return a; };"#,
                &[],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async <T,>(is: (a: unknown) => a is T) => { const a: unknown = await load(); return is(a) ? a : undefined; };"#,
                &[],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async (): Promise<User> => Promise.resolve({ name: "" });"#,
                &[],
            ),
            (
                r#"declare const load: () => Promise<any>; export const f = async (): Promise<void> => { await load(); };"#,
                &[],
            ),
            ("export const a = data; export const f = () => data;", &[]),
            (
                "const f = (x: unknown) => x; f(data); export const a: unknown = data;",
                &[],
            ),
            (
                r#"export const a = typeof data === "string" ? data.length : 0;"#,
                &[],
            ),
            ("export const a = data === 1;", &[]),
            ("export const a: Map<string, User> = new Map();", &[]),
            (
                "export const a: Map<string, User> = new Map(data);",
                &["data"],
            ),
        ],
    ),
];

const RULES: &[(&str, &[Case])] = &[
    (
        "await-thenable",
        &[
            ("await 1;", &["await 1"]),
            ("const f = async () => 1; await f;", &["await f"]),
            ("await Promise.all([1, Promise.resolve(2)]);", &["1"]),
            (
                "for await (const a of [1]) console.log(a);",
                &["for await (const a of [1]"],
            ),
            ("await Promise.resolve(1);", &[]),
            ("declare const a: number | Promise<number>; await a;", &[]),
            ("declare const a: unknown; await a;", &[]),
            ("await { then(run: (a: number) => void) { run(1); } };", &[]),
            (
                "for await (const a of [Promise.resolve(1)]) console.log(a);",
                &["for await (const a of [Promise.resolve(1)]"],
            ),
            (
                "declare const all: AsyncIterable<number>; for await (const a of all) console.log(a);",
                &[],
            ),
        ],
    ),
    (
        "no-any",
        &[
            ("export const a: any = 1;", &["any"]),
            ("export const a: Map<string, any[]> = new Map();", &["any"]),
            ("export const f = (x: any): any => x;", &["any", "any"]),
            ("export const a = 1 as any;", &["any"]),
            ("export const a = new Set<any>();", &["any"]),
            ("export type A = { b: any };", &["any"]),
            ("export const f = <T extends any>(x: T) => x;", &["any"]),
            ("export const a: unknown = 1;", &[]),
            ("export const any = { any: 1 }; any.any;", &[]),
        ],
    ),
    (
        "no-array-delete",
        &[
            ("const a = [1, 2]; delete a[0];", &["delete a[0]"]),
            (
                "const a: Record<string, number> = {}; delete a.b; delete a['c'];",
                &[],
            ),
        ],
    ),
    (
        "no-base-to-string",
        &[
            ("console.log(`${{}}`);", &["{}"]),
            ("const a = { b: 1 }; console.log('' + a);", &["a"]),
            ("console.log(String({}));", &["{}"]),
            ("const a = { b: 1 }; a.toString();", &["a"]),
            ("console.log([{}].join(','));", &["[{}]"]),
            (
                "class A { toString() { return 'a'; } } console.log(`${new A()}`);",
                &[],
            ),
            ("console.log(`${new Date()} ${[1]} ${/a/}`);", &[]),
        ],
    ),
    (
        "no-confusing-void-expression",
        &[
            ("const a = console.log(1);", &["console.log(1)"]),
            (
                "const f = (): number => { return console.log(1) ?? 1; };",
                &["console.log(1)"],
            ),
            ("const f = () => console.log(1);", &[]),
            ("const f = (): void => { return console.log(1); };", &[]),
            ("declare const a: boolean; a && console.log(1);", &[]),
            ("const a = void console.log(1);", &[]),
            ("const f = (a: number) => (console.log(a), a);", &[]),
            ("const f = (a: number) => (a, console.log(a), a);", &[]),
            (
                "declare const next: () => void; for (;; next()) break;",
                &[],
            ),
        ],
    ),
    (
        "no-declare",
        &[
            ("declare const a: string; a.length;", &["declare"]),
            ("export declare let a: string;", &["declare"]),
            ("declare var a: string;", &["declare"]),
            ("declare const a: string, b: number;", &["declare"]),
            (
                "declare const a: string; declare const b: number;",
                &["declare", "declare"],
            ),
            (
                "declare const brand: unique symbol; export type Id = string & { [brand]: true };",
                &["declare"],
            ),
            ("declare function f(a: string): number;", &["declare"]),
            (
                "export declare function f(a: string): number; export declare function f(a: number): number;",
                &["declare", "declare"],
            ),
            (
                "export default interface A { b: string } declare class B { c: string; d(): void }",
                &["declare"],
            ),
            (
                "export declare abstract class A { abstract b: string }",
                &["declare"],
            ),
            ("declare enum A { B }", &["declare"]),
            ("declare const enum A { B = 1 }", &["declare"]),
            (
                "declare namespace A { const b: string; namespace C { function d(): void } }",
                &["declare"],
            ),
            (
                "export function f() {} export declare namespace f { type Options = string }",
                &["declare"],
            ),
            (
                "declare global { interface Window { config: string } }",
                &["declare"],
            ),
            ("declare global { var config: string; }", &["declare"]),
            (
                r#"declare module "other" { export const a: string; }"#,
                &["declare"],
            ),
            ("declare type A = string;", &["declare"]),
            ("declare interface A { b: string }", &["declare"]),
            ("export class A { declare b: string }", &["declare"]),
            (
                "export class A { declare static readonly b: string; private declare c: number }",
                &["declare", "declare"],
            ),
            (
                "class A { b: unknown = 1 } export const c = class extends A { declare b: string };",
                &["declare"],
            ),
            (
                r#"export type Id = string & { readonly __brand: "Id" };"#,
                &[],
            ),
            ("export namespace A { export type B = string }", &[]),
            (
                "export function f(a: string): void; export function f(a: number): void; export function f() {}",
                &[],
            ),
            (
                "export abstract class A { abstract b: string; abstract c(): void }",
                &[],
            ),
            (
                "export type A = string; export interface B { c: string }",
                &[],
            ),
            (
                "const declare = (a: number) => a; declare(1); export const a = { declare };",
                &[],
            ),
            ("export class A { declare = 1; b = this.declare }", &[]),
            (
                r#"export class A { declare() { return "declare"; } } // declare const a: string;"#,
                &[],
            ),
        ],
    ),
    (
        "no-duplicate-enum-values",
        &[
            ("enum A { B = 1, C = 1 }", &["C = 1"]),
            ("enum A { B = 'a', C = `a` }", &["C = `a`"]),
            // Both are the member `A[0]`.
            ("enum A { B = -0, C = 0 }", &["C = 0"]),
            ("enum A { B = 1, C = 2, D }", &[]),
        ],
    ),
    (
        "no-empty-object-type",
        &[
            ("type A = {};", &["{}"]),
            ("interface A {}", &["A"]),
            ("type A = string & {};", &[]),
            ("interface A { b: string } interface C extends A {}", &[]),
            ("const a = {}; class B {}", &[]),
        ],
    ),
    (
        "no-floating-promises",
        &[
            ("Promise.resolve(1);", &["Promise.resolve(1);"]),
            ("const f = async () => 1; f();", &["f();"]),
            (
                "const f = async () => 1; f().then(() => 2);",
                &["f().then(() => 2);"],
            ),
            (
                "const f = async () => 1; f().catch(undefined);",
                &["f().catch(undefined);"],
            ),
            ("const f = async () => 1; [1].map(f);", &["[1].map(f);"]),
            ("const f = async () => 1; await f(); void f();", &[]),
            ("const f = async () => 1; f().catch(() => 2);", &[]),
            ("const f = async () => 1; f().then(() => 2, () => 3);", &[]),
            ("const a = Promise.resolve(1);", &[]),
        ],
    ),
    (
        "no-for-in-array",
        &[
            (
                "for (const a in [1]) console.log(a);",
                &["for (const a in [1]"],
            ),
            ("for (const a in { b: 1 }) console.log(a);", &[]),
            ("for (const a of [1]) console.log(a);", &[]),
        ],
    ),
    (
        "no-generated-empty-object-type",
        &[
            ("type A = Omit<{ a: 1 }, 'a'>;", &["Omit<{ a: 1 }, 'a'>"]),
            ("type A = Omit<{ a: 1; b: 1 }, 'a'>;", &[]),
        ],
    ),
    (
        "no-implied-eval",
        &[
            ("setTimeout('run()', 1);", &["'run()'"]),
            (
                "new Function('a', 'return a');",
                &["new Function('a', 'return a')"],
            ),
            ("setTimeout(() => {}, 1);", &[]),
            ("const setTimeout = (a: string) => a; setTimeout('a');", &[]),
        ],
    ),
    (
        "no-invalid-void-type",
        &[
            ("let a: void;", &["void"]),
            ("const f = (a: void) => a;", &["void"]),
            ("type A = string | void;", &["void"]),
            (
                "const f = (): void => {}; type A = Promise<void>; type B = () => void;",
                &[],
            ),
        ],
    ),
    (
        "no-misused-new",
        &[
            ("interface A { new (): A; }", &["new (): A;"]),
            (
                "interface A { constructor(): void; }",
                &["constructor(): void;"],
            ),
            (
                "class A { constructor() {} } interface B { new (): A; }",
                &[],
            ),
        ],
    ),
    (
        "no-misused-promises",
        &[
            (
                "if (Promise.resolve(true)) console.log(1);",
                &["Promise.resolve(true)"],
            ),
            ("[1].filter(async () => true);", &["async () => true"]),
            ("[1].forEach(async () => {});", &["async () => {}"]),
            (
                "[1].forEach(async function () {});",
                &["async function () {}"],
            ),
            (
                "[1].forEach(() => Promise.resolve(1));",
                &["() => Promise.resolve(1)"],
            ),
            (
                "[1].forEach((): Promise<number> => Promise.resolve(1));",
                &["(): Promise<number> => Promise.resolve(1)"],
            ),
            (
                "const a: { b: () => void } = { b: async () => {} };",
                &["async () => {}"],
            ),
            ("const a: { b(): void } = { async b() {} };", &["b"]),
            (
                "let a: () => void; a = async () => {};",
                &["async () => {}"],
            ),
            (
                "interface A { b(): void } class C implements A { async b() {} }",
                &["async b() {}"],
            ),
            ("await Promise.all([1].map(async () => {}));", &[]),
            ("[1].forEach(() => { void Promise.resolve(1); });", &[]),
            (
                "declare const f: (run: () => void | Promise<void>) => void; f(async () => {});",
                &[],
            ),
            ("await Promise.resolve(1).finally(async () => {});", &[]),
        ],
    ),
    (
        "no-misused-spread",
        &[
            ("const a = [...'text'];", &["...'text'"]),
            (
                "const a = { ...Promise.resolve({}) };",
                &["...Promise.resolve({})"],
            ),
            (
                "const a = { ...new Map([[1, 2]]) };",
                &["...new Map([[1, 2]])"],
            ),
            ("const a = { ...[1] };", &["...[1]"]),
            ("const f = () => ({}); const a = { ...f };", &["...f"]),
            (
                "class A { b = 1; } const a = { ...new A() };",
                &["...new A()"],
            ),
            (
                "const a = [...[1], ...new Set([1])]; const b = { ...{ c: 1 } };",
                &[],
            ),
        ],
    ),
    (
        "no-mixed-enums",
        &[
            ("enum A { B = 1, C = 'c' }", &["'c'"]),
            ("enum A { B = 1, C = 2 } enum D { E = 'e' }", &[]),
        ],
    ),
    (
        "no-ts-comment",
        &[
            (
                "// @ts-ignore\nexport const a: string = 1;",
                &["// @ts-ignore"],
            ),
            (
                "// @ts-expect-error: later\nexport const a: string = 1;",
                &["// @ts-expect-error: later"],
            ),
            ("/* @ts-nocheck */", &["/* @ts-nocheck */"]),
            (
                "/**\n * @ts-ignore\n */\nexport const a = 1;",
                &["/**\n * @ts-ignore\n */"],
            ),
            ("// @ts-check\nexport const a = 1;", &[]),
            ("// @ts-ignored", &["// @ts-ignored"]),
            ("// @TS-nocheck", &["// @TS-nocheck"]),
            ("export const a = '// @ts-ignore';", &[]),
            ("// Do not use @ts-ignore here\nexport const a = 1;", &[]),
        ],
    ),
    (
        "no-unnecessary-condition",
        &[
            ("declare const a: { b: 1 }; if (a) console.log(1);", &["a"]),
            ("declare const a: null; if (!a) console.log(1);", &["!a"]),
            ("declare const a: string; a ?? 'b';", &["a"]),
            ("declare const a: { b: 1 }; a?.b;", &["?."]),
            (
                "declare const a: { b: { c: 1 } } | undefined; a?.b?.c;",
                &["?."],
            ),
            (
                "declare const a: string; if (a === null) console.log(1);",
                &["a === null"],
            ),
            ("const a = 1; if (a === 1) console.log(1);", &["a === 1"]),
            ("[1].filter(() => true);", &["true"]),
            (
                "declare const a: string | undefined; if (a) console.log(1); a ?? 'b'; a?.length;",
                &[],
            ),
            ("declare const a: unknown; if (a) console.log(1);", &[]),
            ("const f = <T,>(a: T) => (a ? 1 : 2);", &[]),
            ("while (true) break;", &[]),
            // Without `noUncheckedIndexedAccess`, the type does not say that these can be missing.
            (
                "const a: string[] = []; a[0]?.length; a[0] ?? 'b'; if (a[0]) console.log(1);",
                &[],
            ),
            (
                "type A = { [key in Lowercase<string>]?: A }; declare const a: A; a.b?.c?.d;",
                &[],
            ),
            (
                "class A { #b?: string; c() { return (this.#b ??= 'b'); } }",
                &[],
            ),
        ],
    ),
    (
        "no-unsafe-class-instance-assignment",
        &[
            ("class A { b = 1; } const a: A = { b: 1 };", &["{ b: 1 }"]),
            (
                "class A { b = 1; } class C { b = 1; } const a: A = new C();",
                &["new C()"],
            ),
            (
                "class A { b = 1; } class C extends A {} const a: A = new C();",
                &[],
            ),
            ("class A { b = 1; } const a: { b: number } = new A();", &[]),
            (
                "class A { kind = 'a' as const; } class B { kind = 'b' as const; } declare const f: (b: B) => void; declare const a: (A | B) & { kind: 'b' }; f(a);",
                &[],
            ),
        ],
    ),
    (
        "no-unsafe-declaration-merging",
        &[
            ("interface A { b: string } class A {}", &["A", "A"]),
            ("interface A { b: string } class C {}", &[]),
        ],
    ),
    (
        "no-unsafe-enum-assignment",
        &[
            ("enum A { B, C } const a: A = 0;", &["a: A = 0"]),
            ("enum A { B, C } let a = A.B; a++;", &["a++"]),
            (
                "enum A { B, C } declare const f: (a: A) => void; f(1);",
                &["1"],
            ),
            ("enum A { B, C } const a: A = A.B; let b: A = a;", &[]),
        ],
    ),
    (
        "no-unsafe-enum-comparison",
        &[
            ("enum A { B, C } declare const a: A; a === 0;", &["a === 0"]),
            (
                "enum A { B, C } declare const a: A; switch (a) { case 0: break; }",
                &["case 0: break;"],
            ),
            ("enum A { B, C } declare const a: A; a === A.B;", &[]),
        ],
    ),
    (
        "no-unsafe-function-type",
        &[
            ("let a: Function;", &["Function"]),
            ("class A implements Function {}", &["Function"]),
            ("let a: () => void;", &[]),
            ("type Function = () => void; let a: Function;", &[]),
        ],
    ),
    (
        "no-unsafe-type-parameter",
        &[
            ("declare const get: <T>() => T;", &["T"]),
            ("declare const get: <T>(url: string) => Promise<T>;", &["T"]),
            ("const f = <T,>(a: T): T => a;", &[]),
            ("const f = <T,>(): T[] => [];", &[]),
        ],
    ),
    (
        "no-unsafe-unary-minus",
        &[
            ("declare const a: string; -a;", &["-a"]),
            ("declare const a: number | bigint; -a;", &[]),
        ],
    ),
    (
        "no-unused-expressions",
        &[
            ("declare const a: number; a;", &["a;"]),
            ("declare const a: number; a === 1;", &["a === 1;"]),
            ("declare const a: () => void; a;", &["a;"]),
            (
                "declare const a: () => void; a(); true && a(); true ? a() : a();",
                &[],
            ),
            ("declare let a: number; a = 1; a++;", &[]),
            ("function f() { 'use strict'; }", &[]),
        ],
    ),
    (
        "no-useless-default-assignment",
        &[
            ("[1].map((a = 1) => a);", &["1"]),
            (
                "declare const a: { b: string }; const { b = '' } = a;",
                &["''"],
            ),
            ("declare const a: [string]; const [b = ''] = a;", &["''"]),
            (
                "declare const a: { b?: string }; const { b = '' } = a;",
                &[],
            ),
            ("const f = (a = 1) => a;", &[]),
            ("declare const a: string[]; const [b = ''] = a;", &[]),
        ],
    ),
    (
        "no-var",
        &[
            ("var a = 1;", &["var a = 1"]),
            ("for (var a = 1; a < 2; a++);", &["var a = 1"]),
            ("let a = 1; const b = 1;", &[]),
            ("declare global { var a: number; }", &[]),
        ],
    ),
    (
        "no-wrapper-object-types",
        &[
            ("let a: String;", &["String"]),
            ("let a: Object;", &["Object"]),
            ("let a: string; let b: object;", &[]),
        ],
    ),
    (
        "only-throw-error",
        &[
            ("throw 'a';", &["'a'"]),
            ("throw { message: 'a' };", &["{ message: 'a' }"]),
            ("throw new Error('a');", &[]),
            ("class A extends TypeError {} throw new A();", &[]),
            (
                "try { console.log(1); } catch (error) { throw error; }",
                &[],
            ),
            (
                "Promise.reject(new Error()).catch((error: string) => { throw error; });",
                &[],
            ),
            (
                "Promise.reject(new Error()).catch((...all) => { throw all; });",
                &["all"],
            ),
        ],
    ),
    (
        "prefer-promise-reject-errors",
        &[
            ("Promise.reject('a');", &["Promise.reject('a')"]),
            ("Promise.reject();", &["Promise.reject()"]),
            (
                "new Promise((resolve, reject) => reject(1));",
                &["reject(1)"],
            ),
            ("Promise.reject(new Error('a'));", &[]),
            (
                "declare const a: Readonly<Error> | Readonly<Readonly<TypeError>>; Promise.reject(a);",
                &[],
            ),
        ],
    ),
    (
        "related-getter-setter-pairs",
        &[
            (
                "interface A { get b(): string; set b(c: number); }",
                &["string"],
            ),
            (
                "interface A { get b(): string; set b(c: string | number); }",
                &[],
            ),
        ],
    ),
    (
        "restrict-plus-operands",
        &[
            ("const a = 1 + 'a';", &["1 + 'a'"]),
            ("const a = {} + 'a';", &["{}"]),
            ("declare const a: string | undefined; a + 'b';", &["a"]),
            (
                "const a = 1 + 2; const b = 'a' + 'b'; const c = 1n + 2n;",
                &[],
            ),
        ],
    ),
    (
        "restrict-template-expressions",
        &[
            (
                "declare const a: string | undefined; console.log(`${a}`);",
                &["a"],
            ),
            ("console.log(`${null} ${true}`);", &["null", "true"]),
            ("console.log(`${'a'} ${1} ${1n}`);", &[]),
        ],
    ),
    (
        "return-await",
        &[
            (
                "const f = async () => { try { return Promise.resolve(1); } catch { return 2; } };",
                &["Promise.resolve(1)"],
            ),
            (
                "const f = async () => { try { return await Promise.resolve(1); } catch { return 2; } };",
                &[],
            ),
            ("const f = async () => { return Promise.resolve(1); };", &[]),
        ],
    ),
    (
        "unbound-method",
        &[
            ("class A { b() {} } const c = new A().b;", &["new A().b"]),
            ("class A { b() {} } const { b } = new A();", &["b"]),
            (
                "class A { b() {} } new A().b(); const c = () => new A().b();",
                &[],
            ),
            ("class A { b = () => {}; } const c = new A().b;", &[]),
            ("class A { b(this: void) {} } const c = new A().b;", &[]),
            ("const a = Math.max; const { parse } = JSON;", &[]),
        ],
    ),
    (
        "use-unknown-in-catch-callback-variable",
        &[
            ("Promise.resolve(1).catch(error => error);", &["error"]),
            (
                "Promise.resolve(1).then(() => 1, error => error);",
                &["error"],
            ),
            ("Promise.resolve(1).catch((error: unknown) => error);", &[]),
        ],
    ),
];

/// Types and values that the code of [`METHODS`] can use.
const BEFORE_METHODS: &str = "interface Animal { name: string } interface Dog extends Animal { bark(): void } interface Handler { handle(animal: Animal): void } interface DogHandler { handle(dog: Dog): void } interface Cage<T> { get(): T; set(value: T): void } class Box<T> { constructor(readonly value: T) {} } declare const cat: Animal; declare const dog: Dog; declare const handler: Handler; declare const dogHandler: DogHandler; declare function use(handler: Handler): void; ";

const METHODS: &[(&str, &[Case])] = &[(
    "no-unsafe-method",
    &[
        (
            "const h: Handler = { handle(dog: Dog) { dog.bark(); } }; h.handle(cat);",
            &["dog: Dog"],
        ),
        (
            "const h: Handler = { handle: (dog: Dog) => dog.bark() };",
            &["dog: Dog"],
        ),
        (
            "const h: Handler = { handle: function (dog: Dog) { dog.bark(); } };",
            &["dog: Dog"],
        ),
        (
            "const h = { handle(dog: Dog) { dog.bark(); } }; const i: Handler = h;",
            &["h"],
        ),
        ("const h: Handler = dogHandler;", &["dogHandler"]),
        ("const h: Handler = (dogHandler);", &["dogHandler"]),
        ("let h: Handler; h = dogHandler;", &["dogHandler"]),
        ("use(dogHandler);", &["dogHandler"]),
        ("use({ handle(dog: Dog) { dog.bark(); } });", &["dog: Dog"]),
        ("new Box<Handler>(dogHandler);", &["dogHandler"]),
        ("const f = (): Handler => dogHandler;", &["dogHandler"]),
        (
            "const f = (): Handler => { return { handle(dog: Dog) {} }; };",
            &["dog: Dog"],
        ),
        (
            "const f = async (): Promise<Handler> => dogHandler;",
            &["dogHandler"],
        ),
        (
            "const f: () => Handler = () => dogHandler;",
            &["dogHandler"],
        ),
        (
            "declare const f: () => DogHandler; const g: () => Handler = f;",
            &["f"],
        ),
        ("const f = (h: Handler = dogHandler) => h;", &["dogHandler"]),
        (
            "const a: Handler[] = [handler, dogHandler];",
            &["dogHandler"],
        ),
        (
            "declare const d: DogHandler[]; const a: readonly Handler[] = d;",
            &["d"],
        ),
        (
            "declare const d: DogHandler[]; const a: Handler[] = [...d];",
            &["...d"],
        ),
        (
            "declare const d: Map<string, DogHandler>; const a: ReadonlyMap<string, Handler> = d;",
            &["d"],
        ),
        (
            "declare const d: Promise<DogHandler>; const a: Promise<Handler> = d;",
            &["d"],
        ),
        (
            "declare const d: Set<DogHandler>; const a: Iterable<Handler> = d;",
            &["d"],
        ),
        (
            "const a: { inner: Handler } = { inner: dogHandler };",
            &["dogHandler"],
        ),
        (
            "const inner = dogHandler; const a: { inner: Handler } = { inner };",
            &["inner"],
        ),
        (
            "const a: { inner: Handler } = { inner: { handle(dog: Dog) {} } };",
            &["dog: Dog"],
        ),
        (
            "declare const d: { inner: DogHandler }; const a: { inner: Handler } = d;",
            &["d"],
        ),
        (
            "const a: Handler = { ...dogHandler };",
            &["{ ...dogHandler }"],
        ),
        (
            "declare const d: Record<string, DogHandler>; const a: Record<string, Handler> = d;",
            &["d"],
        ),
        (
            "const a: Record<string, Handler> = { b: { handle(dog: Dog) {} } };",
            &["dog: Dog"],
        ),
        (
            "const a: Handler | undefined = dogHandler;",
            &["dogHandler"],
        ),
        (
            "const a: Handler | string | { b: 1 } = dogHandler;",
            &["dogHandler"],
        ),
        ("const a: Partial<Handler> = dogHandler;", &["dogHandler"]),
        (
            "const a: Handler & { b: number } = { b: 1, handle(dog: Dog) {} };",
            &["dog: Dog"],
        ),
        (
            "const a = { handle(dog: Dog) {} } satisfies Handler;",
            &["dog: Dog"],
        ),
        ("const a = dogHandler as Handler;", &["dogHandler"]),
        (
            "declare const isIt: boolean; const a: Handler = isIt ? handler : dogHandler;",
            &["dogHandler"],
        ),
        ("handler.handle = (dog: Dog) => dog.bark();", &["dog: Dog"]),
        (
            "class A implements Handler { handle(dog: Dog) { dog.bark(); } }",
            &["dog: Dog"],
        ),
        (
            "const a = class implements Handler { handle(dog: Dog) { dog.bark(); } };",
            &["dog: Dog"],
        ),
        (
            "class A implements Handler { handle = (dog: Dog) => { dog.bark(); }; }",
            &["dog: Dog"],
        ),
        (
            "class A implements Handler { handle(dog: Dog) {} } const h: Handler = new A();",
            &["dog: Dog"],
        ),
        (
            "class A { handle(dog: Dog) {} } const h: Handler = new A();",
            &["new A()"],
        ),
        (
            "class A { handle(dog: Dog) {} } class B extends A implements Handler {}",
            &["Handler"],
        ),
        (
            "class A { handle(animal: Animal) {} } class B extends A { override handle(dog: Dog) {} }",
            &["dog: Dog"],
        ),
        (
            "class A { protected handle(animal: Animal) {} } class B extends A { protected override handle(dog: Dog) {} }",
            &["dog: Dog"],
        ),
        (
            "abstract class A<T> { abstract handle(value: T): void } class B extends A<Animal> { handle(dog: Dog) {} }",
            &["dog: Dog"],
        ),
        (
            "interface A extends Handler { handle(dog: Dog): void }",
            &["dog: Dog"],
        ),
        (
            "interface A extends Handler { handle(dog: Dog): void } declare const a: A; const h: Handler = a;",
            &["dog: Dog"],
        ),
        (
            "interface Two { set(name: string, value: string | number): void } const a: Two = { set(name: string, value: string) {} };",
            &["value: string"],
        ),
        (
            "interface Maybe { set(name?: string): void } const a: Maybe = { set(name: string) {} };",
            &["name: string"],
        ),
        (
            "interface All { log(...values: unknown[]): void } const a: All = { log(...values: string[]) {} };",
            &["...values: string[]"],
        ),
        (
            "interface All { log(...values: (string | number)[]): void } const a: All = { log(first: string) {} };",
            &["first: string"],
        ),
        (
            r#"interface Over { on(name: "a", value: Animal): void; on(name: "b", value: Dog): void } const a: Over = { on(name: string, value: Dog) {} };"#,
            &["value: Dog"],
        ),
        (
            "declare const d: Cage<Dog>; const a: Cage<Animal> = d;",
            &["d"],
        ),
        (
            "const proxy = new Proxy({}, { get(target, name: string) { return name.length; } });",
            &["name: string"],
        ),
        (
            "interface List { push(value: Animal): void } declare const dogs: Dog[]; const a: List = dogs;",
            &["dogs"],
        ),
        (
            r#"interface Hack { on: { method(animal: Animal): void }["method"] } const a: Hack = { on: (dog: Dog) => {} };"#,
            &["dog: Dog"],
        ),
        (
            "const a: Handler = { handle(animal: Animal) {} }; const b: Handler = { handle(animal) {} };",
            &[],
        ),
        (
            "const a: Handler = { handle() {} }; const b: Handler = { handle: () => {} };",
            &[],
        ),
        (
            "const a: Handler = { handle(animal: { name: string }) {} }; const b: Handler = { handle(animal: unknown) {} };",
            &[],
        ),
        ("const a: Handler = { handle(animal: any) {} };", &[]),
        ("const a: Handler | DogHandler = dogHandler;", &[]),
        ("const a: DogHandler = handler;", &[]),
        (
            "const a: Handler = { handle(animal: Animal, more?: number) {} };",
            &[],
        ),
        (
            r#"interface Maybe { set(name?: string): void } const a: Maybe = { set(name = "a") {} }; const b: Maybe = { set(name?: string) {} }; const c: Maybe = { set(name: string = "b") {} };"#,
            &[],
        ),
        (
            "interface Mapper { map<T>(list: T[], f: (each: T) => T): T[] } const a: Mapper = { map: <U,>(list: U[], f: (each: U) => U) => list.map(f) };",
            &[],
        ),
        (
            r#"interface Over { on(name: "a", value: Animal): void; on(name: "b", value: Dog): void } const a: Over = { on(name: string, value: Animal) {} };"#,
            &[],
        ),
        (
            r#"interface Over { on(name: "a", value: Animal): void; on(name: "b", value: Dog): void } declare const d: { on(name: "b", value: Dog): void; on(name: "a", value: Animal): void }; const a: Over = d;"#,
            &[],
        ),
        (
            "interface Each { each(f: (dog: Dog) => void): void } const a: Each = { each(f: (dog: Dog) => void) {} };",
            &[],
        ),
        (
            "class A { is(other: this) { return other === this; } } class B extends A { b = 1; } const a: A = new B();",
            &[],
        ),
        (
            "declare const dogs: Dog[]; const a: Animal[] = dogs; const b: readonly Animal[] = dogs; const c: Iterable<Animal> = dogs;",
            &[],
        ),
        (
            "declare const d: Map<string, Dog>; const a: ReadonlyMap<string, Animal> = d; const p: Promise<Animal> = Promise.resolve(dog);",
            &[],
        ),
        (
            "class A<T> implements Iterable<T> { constructor(readonly list: T[]) {} [Symbol.iterator]() { return this.list[Symbol.iterator](); } }",
            &[],
        ),
        (
            "class A<T> { constructor(readonly value: T) {} set(value: T) {} } class B<T> extends A<T> { override set(value: T) {} } const a: A<Dog> = new B(dog);",
            &[],
        ),
        (
            "class A extends Error { constructor(readonly code: number) { super(); } } const e: Error = new A(1);",
            &[],
        ),
        (
            "interface Tree { add(child: Tree): Tree; parent: Tree | undefined } interface Named extends Tree { name: string } declare const n: Named; const t: Tree = n;",
            &[],
        ),
        (
            "interface All { [name: string]: { on(value: Animal): void }[\"on\"]; dog: { on(value: Dog): void }[\"on\"] } const a: All = { dog: (value: Dog) => {} };",
            &[],
        ),
        (
            r#"interface Watcher<T> { next(value: T): void } class Stream<T> { constructor(readonly first: T) {} watch(watcher: Watcher<T>) { watcher.next(this.first); } } const a: Stream<Animal> = new Stream<Dog>(dog);"#,
            &[],
        ),
        (
            r#"interface Store<T> { get(): T; replace(next: { reduce(value: T): T }): void } declare const d: Store<Dog>; const a: Store<Animal> = d;"#,
            &["d"],
        ),
        (
            r#"declare const both: Handler | DogHandler; const a = both as Handler;"#,
            &["both"],
        ),
        (
            r#"declare const both: Handler | string; const a = both as DogHandler & string;"#,
            &[],
        ),
        (
            r#"class A<T> { set(value: T, more: Animal) {} } class B<T> extends A<T> { override set(value: T, more: Dog) {} } const a: A<Dog> = new B<Dog>();"#,
            &["more: Dog"],
        ),
        (
            r#"class B<T> extends Array<T> { list(value: T) {} } const a: Animal[] = new B<Dog>();"#,
            &[],
        ),
        (
            "class Flow<T> { constructor(readonly first: T) {} step: { call(value: { next(value: T): void }): void } | undefined; lift<R>(step: { call(value: { next(value: R): void }): void }): Flow<R> { const flow: Flow<R> = new Flow<any>(1); flow.step = step; return flow; } } const a: Flow<Animal> = new Flow<Dog>(dog);",
            &[],
        ),
        (
            "interface Part { is(other: Part): boolean } class One implements Part { size = 1; is(other: One) { return other === this; } } class Two implements Part { one = new One(); is(other: Part) { return other === this; } } interface Whole { one: Part } class Three implements Whole { one = new One(); }",
            &["other: One"],
        ),
        (
            "class A { constructor(animal: Animal) {} } class B extends A { constructor(dog: Dog) { super(dog); } } const a: A = new B(dog);",
            &[],
        ),
    ],
)];

/// The types of a library that the code of [`CLAIMS`] can use.
const LIBRARY: &str = r#"
export interface Schema<T> { parse(data: unknown): T }
export interface Answer<T, D = any> { data: T; status: number; config: Options<D> }
export interface Options<D = any> { url?: string; body?: D }
export interface Client {
    get<T = any, R = Answer<T>, D = any>(url: string, options?: Options<D>): Promise<R>;
    <T = any, R = Answer<T>, D = any>(options: Options<D>): Promise<R>;
}
export declare const client: Client;
export interface Config { port: number }
export declare function get<T>(url: string): T;
export declare function load<T>(url: string): Promise<T>;
export declare function loadAny<T = any>(url: string): Promise<T>;
/** @deprecated */
export declare const old: () => void;
export declare const fresh: () => void;
export declare function getConfig<T = Config>(): T;
export declare function getObject<T extends object>(name: string): T;
export declare function parse<T>(schema: Schema<T>, data: unknown): T;
export declare function parseWith<S extends Schema<T>, T>(schema: S, data: unknown): T;
export declare function parseMaybe<T>(data: string, schema?: Schema<T>): T;
export declare function find<T>(name: string): T | null;
export declare function all<T>(name: string): T[];
export declare function either<T, S>(value: S): T | S;
export declare function neither<T, S>(value: string): T | Promise<S>;
export declare function pair<T>(name: string): [string, T];
export declare function maybePair<T>(name: string): [string, T?];
export declare function wrapped<T>(name: string): { value: T; name: string };
export declare function optional<T>(name: string): { value?: T };
export declare function marked<T>(name: string): { _type: T; name: string };
export declare function later<T>(name: string): () => T;
export declare function fail<T = never>(reason: unknown): Promise<T>;
export declare function defer<T>(): { promise: Promise<T>; resolve: (value: T) => void };
export declare function listen<T>(name: string, handler: (value: T) => void): void;
export declare function request<T>(name: string, handler: (value: T) => void): T;
export declare function compute<T>(name: string, make: () => T): T;
export declare function transform<T>(name: string, use: (give: (value: T) => void) => void): T;
export declare function keyed<T>(key: keyof T): T;
export declare function many<T>(name: string, ...schemas: Schema<T>[]): T;
export declare function awaited<T>(name: string): Promise<Awaited<T>>;
export declare function branded<T>(name: string): T & { id: string };
export interface Store<S> { getState(): S }
export declare function createStore<S, T extends {} = {}>(reducer: (state?: S) => S, more?: Schema<T>): Store<S> & T;
export declare function extended<S, T = {}>(value: S): { value: S } & T;
export declare function doubled<S, T = { id: string }>(value: S): Store<S> & { value: S } & T;
export declare function over(name: "a"): string;
export declare function over<T>(name: string): T;
export declare function sql<T = unknown>(texts: TemplateStringsArray, ...values: unknown[]): Promise<T>;
export declare function sqlOf<T>(texts: TemplateStringsArray, ...values: Schema<T>[]): Promise<T>;
export interface Task<T> extends Promise<T> { cancel(): void }
export declare function start<T>(url: string): Task<T>;
export declare class Holder<T> { constructor(name: string); readonly value: T }
export declare class Child<T> extends Holder<T> {}
export declare class Cell<T> { constructor(value?: T); value: T }
export declare class Slot<T> { value: T; set(value: T): void }
export declare class Hidden<T> { private value; protected other: T; get(): T }
export declare class Reply<B = unknown> { json<J = B>(): Promise<J>; self<T>(this: Schema<T>): T }
export declare function send<B>(url: string): Promise<Reply<B>>;
export interface Repository<E> { first(): Promise<E>; raw<T = E>(query: string): Promise<T> }
declare const none: unique symbol;
export interface None { readonly [none]: true }
type Result<T, R> = R extends None ? Answer<T> : R;
export declare function fetchIt<T = any, R = None>(url: string): Promise<Result<T, R>>;
type Mapped<R extends string, T> = R extends "text" ? string : T;
export declare function fetchAs<T = any, R extends string = "json">(url: string, as?: R): Promise<Mapped<R, T>>;
export declare function present<T = any>(name: string): Exclude<T, undefined>;
type Shown<T> = T extends string ? T : { shown?: T };
export declare function show<T>(name: string): Shown<T>;
export declare const users: Repository<{ name: string }>;
"#;

/// Types and values that the code of [`CLAIMS`] can use.
const BEFORE_CLAIMS: &str = r#"import * as lib from "library"; interface User { name: string } declare const schema: lib.Schema<User>; declare const user: User; declare function use(user: User): void; "#;

const CLAIMS: &[(&str, &[Case])] = &[(
    "no-unsafe-type-argument",
    &[
        // The type is written.
        (r#"lib.get<User>("/a");"#, &["User"]),
        (r#"lib.get<string>("/a");"#, &["string"]),
        (r#"lib.get<User[]>("/a");"#, &["User[]"]),
        (
            r#"lib.get<{ name: unknown }>("/a");"#,
            &["{ name: unknown }"],
        ),
        (
            r#"lib.get<unknown>("/a"); lib.get<any>("/a"); lib.get("/a");"#,
            &[],
        ),
        (r#"void lib.load<void>("/a");"#, &[]),
        (r#"void lib.load<User>("/a");"#, &["User"]),
        (
            r#"const f = <T,>(url: string) => lib.load<T>(url);"#,
            &["T"],
        ),
        (r#"const { get } = lib; get<User>("/a");"#, &["User"]),
        (
            r#"const a: { b?: typeof lib } = {}; a.b?.get<User>("/a");"#,
            &["User"],
        ),
        // In an intersection, only one part is claimed.
        (
            r#"export const a = lib.createStore((n: number = 0) => n), b = lib.extended(1), c = lib.doubled(1);"#,
            &[],
        ),
        (
            r#"const a: lib.Store<number> = lib.createStore((n: number = 0) => n); const b: { value: number } = lib.extended(1);"#,
            &[],
        ),
        (
            r#"lib.createStore<number, User>((n = 0) => n); lib.extended<number, User>(1); lib.extended<number, {}>(1);"#,
            &["User", "User"],
        ),
        (
            r#"const a: lib.Store<number> & User = lib.createStore((n: number = 0) => n);"#,
            &["lib.createStore((n: number = 0) => n)"],
        ),
        (
            r#"const a: { value: number } & User = lib.extended(1);"#,
            &["lib.extended(1)"],
        ),
        (
            r#"const a: { value: string } & { value: "a" } = lib.extended("b" as string);"#,
            &[r#"lib.extended("b" as string)"#],
        ),
        (
            r#"const a: User & { id: string } = lib.branded("a");"#,
            &[r#"lib.branded("a")"#],
        ),
        // The type is the one that is expected.
        (r#"const a: User = lib.get("/a");"#, &[r#"lib.get("/a")"#]),
        (r#"const a: unknown = lib.get("/a");"#, &[]),
        (r#"let a: User; a = lib.get("/a");"#, &[r#"lib.get("/a")"#]),
        (r#"use(lib.get("/a"));"#, &[r#"lib.get("/a")"#]),
        (
            r#"const f = (): User => lib.get("/a");"#,
            &[r#"lib.get("/a")"#],
        ),
        (
            r#"const f = (): User => { return lib.get("/a"); };"#,
            &[r#"lib.get("/a")"#],
        ),
        (
            r#"const f = (): Promise<User> => lib.load("/a");"#,
            &[r#"lib.load("/a")"#],
        ),
        (
            r#"const f = async (): Promise<User> => lib.load("/a");"#,
            &[r#"lib.load("/a")"#],
        ),
        (
            r#"const a: User = await lib.load("/a");"#,
            &[r#"lib.load("/a")"#],
        ),
        (
            r#"const f = async (): Promise<User> => { const a: User = await lib.loadAny("/a"); return a; };"#,
            &[r#"lib.loadAny("/a")"#],
        ),
        (
            r#"const a: { user: User } = { user: lib.get("/a") };"#,
            &[r#"lib.get("/a")"#],
        ),
        (
            r#"const a: User[] = [lib.get("/a")];"#,
            &[r#"lib.get("/a")"#],
        ),
        (
            r#"const a = lib.get("/a") satisfies User;"#,
            &[r#"lib.get("/a")"#],
        ),
        (
            r#"const f = (a: User = lib.get("/a")) => a;"#,
            &[r#"lib.get("/a")"#],
        ),
        (
            r#"const a = await lib.load("/a"); void lib.load("/b"); const b = lib.get("/c");"#,
            &[],
        ),
        (
            r#"const { b } = lib.getObject("/a") as { b?: unknown };"#,
            &[],
        ),
        // Defaults, and what a type parameter extends.
        (
            "lib.getConfig(); const a: lib.Config = lib.getConfig();",
            &[],
        ),
        (
            "lib.getConfig<lib.Config>(); lib.getConfig<{ port: number }>();",
            &[],
        ),
        (
            "lib.getConfig<{ port: number; host: string }>();",
            &["{ port: number; host: string }"],
        ),
        ("const a: User = lib.getConfig<User>();", &["User"]),
        (
            r#"lib.getObject("a"); const a: object = lib.getObject("a");"#,
            &[],
        ),
        (r#"lib.getObject<User>("a");"#, &["User"]),
        (
            r#"const f = (): Promise<User> => lib.fail(new Error()); void lib.fail<User>(1);"#,
            &[],
        ),
        (
            r#"const f = (): Promise<User> => Promise.reject(new Error()); void Promise.reject<User>(new Error());"#,
            &[],
        ),
        // As in axios.
        (r#"void lib.client.get<User>("/a");"#, &["User"]),
        (
            r#"void lib.client.get<User>("/a", { body: 1 });"#,
            &["User"],
        ),
        (r#"void lib.client<User>({ url: "/a" });"#, &["User"]),
        (
            r#"void lib.client.get("/a"); void lib.client.get<unknown>("/a"); const { data } = await lib.client.get("/a");"#,
            &[],
        ),
        (r#"void lib.client.get<User, User>("/a");"#, &["User"]),
        (
            r#"void lib.client.get<unknown, lib.Answer<User>>("/a");"#,
            &["lib.Answer<User>"],
        ),
        (
            r#"void lib.client.get<unknown, lib.Answer<unknown>>("/a");"#,
            &[],
        ),
        (
            r#"const a: User = await lib.client.get("/a");"#,
            &[r#"lib.client.get("/a")"#],
        ),
        (
            r#"const a: lib.Answer<User> = await lib.client.get("/a");"#,
            &[r#"lib.client.get("/a")"#],
        ),
        (
            r#"const a: lib.Answer<unknown> = await lib.client.get("/a");"#,
            &[],
        ),
        // The function gets something that can have such a value.
        (
            "lib.parse(schema, 1); lib.parse<User>(schema, 1); const a: User = lib.parse(schema, 1);",
            &[],
        ),
        ("lib.parseWith<lib.Schema<User>, User>(schema, 1);", &[]),
        (r#"lib.parseMaybe<User>("a", schema);"#, &[]),
        (r#"lib.parseMaybe<User>("a");"#, &["User"]),
        (
            r#"lib.many<User>("a", schema); lib.many<User>(...(["a", schema] as const));"#,
            &[],
        ),
        (r#"lib.many<User>("a");"#, &["User"]),
        (
            r#"lib.compute<User>("a", () => user); lib.transform<User>("a", (give) => give(user));"#,
            &[],
        ),
        (r#"lib.request<User>("a", (user) => use(user));"#, &["User"]),
        (r#"lib.keyed<User>("name");"#, &["User"]),
        (r#"lib.listen<User>("a", (user) => use(user));"#, &[]),
        (
            "structuredClone<User>(user); new Promise<User>((resolve) => resolve(user));",
            &[],
        ),
        // The type can be true.
        (
            r#"lib.find<User>("a"); lib.all<User>("a"); lib.optional<User>("a"); lib.maybePair<User>("a"); lib.later<User>("a");"#,
            &[],
        ),
        (
            r#"document.querySelector<HTMLInputElement>("a"); new Set<User>(); new Map<string, User>(); new Array<User>(); Promise.withResolvers<User>();"#,
            &[],
        ),
        (
            r#"lib.either<User, string>("a"); lib.defer<User>(); lib.marked<User>("a");"#,
            &[],
        ),
        (r#"lib.neither<User, User>("a");"#, &["User"]),
        // The value is inside of the result.
        (r#"lib.pair<User>("a");"#, &["User"]),
        (
            r#"const [a, b]: [string, User] = lib.pair("a");"#,
            &[r#"lib.pair("a")"#],
        ),
        (r#"lib.wrapped<User>("a");"#, &["User"]),
        (
            r#"const a: { value: User } = lib.wrapped("a");"#,
            &[r#"lib.wrapped("a")"#],
        ),
        (r#"void lib.awaited<User>("a");"#, &["User"]),
        (r#"lib.branded<User>("a");"#, &["User"]),
        (r#"void lib.start<User>("a");"#, &["User"]),
        (
            r#"const a: User = await lib.start("a");"#,
            &[r#"lib.start("a")"#],
        ),
        // Several ways to call it.
        (r#"lib.over("a"); const a: string = lib.over("a");"#, &[]),
        (r#"lib.over<User>("b");"#, &["User"]),
        // Templates.
        ("void lib.sql<User[]>`a ${1}`;", &["User[]"]),
        ("void lib.sql`a`; void lib.sqlOf<User>`a ${schema}`;", &[]),
        ("void lib.sqlOf<User>`a`;", &["User"]),
        // Classes.
        (r#"new lib.Holder<User>("a");"#, &["User"]),
        (
            r#"const a: lib.Holder<User> = new lib.Holder("a");"#,
            &[r#"new lib.Holder("a")"#],
        ),
        (r#"new lib.Holder("a"); new lib.Holder<unknown>("a");"#, &[]),
        ("new lib.Cell<User>();", &["User"]),
        (
            "new lib.Cell<User>(user); new lib.Cell(user); new lib.Slot<User>(); new lib.Hidden<User>();",
            &[],
        ),
        // Methods.
        (
            r#"const a = await lib.send<User>("a"); void a.json<string>(); a.self.call(schema);"#,
            &["string"],
        ),
        (r#"void lib.users.first(); void lib.users.raw("a");"#, &[]),
        (
            r#"void lib.users.raw<User & { age: number }>("a");"#,
            &["User & { age: number }"],
        ),
        // Types that depend on others.
        (r#"void lib.fetchIt<User>("a");"#, &["User"]),
        (r#"void lib.fetchIt<User, User>("a");"#, &["User"]),
        (r#"void lib.fetchIt<unknown, User>("a");"#, &["User"]),
        (
            r#"const a: User = await lib.fetchIt("a");"#,
            &[r#"lib.fetchIt("a")"#],
        ),
        (
            r#"const a: lib.Answer<User> = await lib.fetchIt("a");"#,
            &[r#"lib.fetchIt("a")"#],
        ),
        (
            r#"const { data } = await lib.fetchIt("a"); void lib.fetchIt("a"); void lib.fetchIt<unknown>("a");"#,
            &[],
        ),
        (r#"void lib.fetchAs<User>("a");"#, &["User"]),
        (
            r#"void lib.fetchAs("a"); void lib.fetchAs("a", "text"); void lib.fetchAs<User, "text">("a", "text");"#,
            &[],
        ),
        (r#"lib.present<string>("a");"#, &["string"]),
        (
            r#"lib.show<User>("a"); lib.show<string>("a"); lib.present("a");"#,
            &[],
        ),
        // The function itself gets the error.
        (
            r#"declare const get: <T>(url: string) => T; get<User>("/a");"#,
            &[],
        ),
    ],
)];

#[test]
fn finds_types_that_nothing_checks() {
    check_all(CLAIMS, BEFORE_CLAIMS, &json!({}));
}

/// Types and values that the code of [`GUARDS`] can use.
const BEFORE_GUARDS: &str = r#"interface User { name: string; age?: number } type Circle = { kind: "circle"; radius: number }; type Square = { kind: "square"; side: number }; type Shape = Circle | Square; const TAGS = ["a", "b"] as const; type Tag = (typeof TAGS)[number]; declare const TAG_LIST: readonly string[]; type Email = string & { readonly __brand: "email" }; declare function isOther(value: unknown): value is bigint; declare function isUser(value: unknown): value is User; "#;

const GUARDS: &[(&str, &[Case])] = &[(
    "no-unsafe-type-guard",
    &[
        (
            r#"export const f = (x: unknown): x is string => typeof x === "string";"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is User => typeof x === "object" && x !== null && "name" in x && typeof x.name === "string" && (!("age" in x) || typeof x.age === "number");"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is User => { if (typeof x !== "object" || x === null) return false; if (!("name" in x) || typeof x.name !== "string") return false; if ("age" in x && typeof x.age !== "number") return false; return true; };"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is User => { if (typeof x !== "object" || x === null) return false; const y = x as Partial<User>; return typeof y.name === "string" && (y.age === undefined || typeof y.age === "number"); };"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is User => { if (typeof x !== "object" || x === null) return false; const { name, age } = x as Partial<User>; return typeof name === "string" && (age === undefined || typeof age === "number"); };"#,
            &[],
        ),
        (
            r#"export const f = (x: any): x is { name: string } => x !== null && typeof x === "object" && typeof x.name === "string";"#,
            &[],
        ),
        (
            r#"export const f = (x: any): x is { name: string } => typeof x?.name === "string";"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is { name: string } => typeof (x as any)?.name === "string";"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is { a: { b: string } } => typeof x === "object" && x !== null && "a" in x && typeof x.a === "object" && x.a !== null && "b" in x.a && typeof x.a.b === "string";"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is Record<string, unknown> => typeof x === "object" && x !== null && !Array.isArray(x);"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is Record<string, unknown> => typeof x === "object" && x !== null;"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is string[] => Array.isArray(x) && x.every((y) => typeof y === "string");"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is unknown[] => Array.isArray(x);"#,
            &[],
        ),
        (
            r#"export const f = (x: string): x is "a" | "b" => x === "a" || x === "b";"#,
            &[],
        ),
        (
            r#"export const f = (x: string): x is Tag => (TAGS as readonly string[]).includes(x);"#,
            &[],
        ),
        (
            r#"export const f = (x: string): x is "a" | "b" => { switch (x) { case "a": case "b": return true; default: return false; } };"#,
            &[],
        ),
        (
            r#"export const f = (x: string | undefined): x is string => x !== undefined;"#,
            &[],
        ),
        (
            r#"export const f = <T,>(x: T | undefined): x is T => x !== undefined;"#,
            &[],
        ),
        (
            r#"export const f = <T,>(x: T | null | undefined): x is T => x !== null && x !== undefined;"#,
            &[],
        ),
        (
            r#"export const f = <T,>(x: T): x is NonNullable<T> => x !== null && x !== undefined;"#,
            &[],
        ),
        (
            r#"export const f = <T,>(x: T): x is NonNullable<T> => x != null;"#,
            &[],
        ),
        (
            r#"export const f = (x: Shape): x is Circle => x.kind === "circle";"#,
            &[],
        ),
        (
            r#"export const f = (x: Shape): x is Circle => "radius" in x;"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is Date => x instanceof Date;"#,
            &[],
        ),
        (
            r#"export const f = (x: Date | string): x is Date => { if (typeof x === "string") { return false; } else { return true; } };"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is string | number => ["string", "number"].length === 2 ? typeof x === "string" || typeof x === "number" : typeof x === "string" || typeof x === "number";"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is Shape => typeof x === "object" && x !== null && "kind" in x && (x.kind === "circle" && "radius" in x && typeof x.radius === "number" || x.kind === "square" && "side" in x && typeof x.side === "number");"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): asserts x is string => { if (typeof x !== "string") throw new Error("a"); };"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): asserts x => { if (!x) throw new Error("a"); };"#,
            &[],
        ),
        (
            r#"export const f = (x: boolean): asserts x => { if (x) return; throw new Error("a"); };"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is bigint => isOther(x);"#,
            &[],
        ),
        (r#"export const f = (x: unknown): boolean => true;"#, &[]),
        (
            r#"export const f = (x: unknown): x is unknown => true;"#,
            &[],
        ),
        (
            r#"export const f = (x: unknown): x is User => { try { if (!isUser(x)) return false; } catch { return false; } return true; };"#,
            &["x is User"],
        ),
        (
            r#"export const f = (x: unknown): x is string => true;"#,
            &[r#"x is string"#],
        ),
        (
            r#"export const f = (x: unknown): x is string => typeof x === "number";"#,
            &[r#"x is string"#],
        ),
        (
            r#"export const f = (x: unknown): x is User => typeof x === "object" && x !== null && "name" in x;"#,
            &[r#"x is User"#],
        ),
        (
            r#"export const f = (x: unknown): x is User => typeof x === "object" && x !== null && "name" in x && typeof x.name === "string";"#,
            &[r#"x is User"#],
        ),
        (
            r#"export const f = (x: unknown): x is User => (x as User).name !== undefined;"#,
            &[r#"x is User"#],
        ),
        (
            r#"export const f = (x: any): x is User => x.name;"#,
            &[r#"x is User"#],
        ),
        (
            r#"export const f = (x: unknown): x is string[] => Array.isArray(x);"#,
            &[r#"x is string[]"#],
        ),
        (
            r#"export const f = (x: unknown): x is string => typeof x === "string" && x.length > 0;"#,
            &[r#"x is string"#],
        ),
        (
            r#"export const f = (x: string | undefined): x is string => !!x;"#,
            &[r#"x is string"#],
        ),
        (
            r#"export const f = (x: string | undefined): x is string => Boolean(x);"#,
            &[r#"x is string"#],
        ),
        (
            r#"export const f = (x: string): x is "a" | "b" => x === "a";"#,
            &[r#"x is "a" | "b""#],
        ),
        (
            r#"export const f = (x: string): x is "a" => TAGS.includes(x as Tag);"#,
            &[r#"x is "a""#],
        ),
        (
            r#"export const f = (x: string): x is Tag => TAG_LIST.includes(x);"#,
            &[r#"x is Tag"#],
        ),
        (
            r#"export const f = (x: string): x is Email => /@/.test(x);"#,
            &[r#"x is Email"#],
        ),
        (
            r#"export const f = <T,>(x: unknown): x is T => typeof x === "object";"#,
            &[r#"x is T"#],
        ),
        (
            r#"export const f = <T,>(x: T | undefined): x is T => x !== undefined && x !== null;"#,
            &[r#"x is T"#],
        ),
        (
            r#"export const f = (x: Shape): x is Circle => x.kind === "square";"#,
            &[r#"x is Circle"#],
        ),
        (
            r#"export const f = (x: Shape): x is Circle => x.kind !== "circle";"#,
            &[r#"x is Circle"#],
        ),
        (
            r#"export const f = (x: unknown): x is string => { if (Math.random() > 0.5) return true; return typeof x === "string"; };"#,
            &[r#"x is string"#],
        ),
        (
            r#"export const f = (x: unknown): x is string => { x = "a"; return typeof x === "string"; };"#,
            &[r#"x is string"#],
        ),
        (
            r#"export const f = (x: unknown): x is { age?: number } => typeof x === "object" && x !== null;"#,
            &[r#"x is { age?: number }"#],
        ),
        (
            r#"export const f = (x: unknown): x is () => string => typeof x === "function";"#,
            &[r#"x is () => string"#],
        ),
        (
            r#"export const f = (x: unknown): asserts x is string => { if (typeof x === "number") throw new Error("a"); };"#,
            &[r#"asserts x is string"#],
        ),
        (
            r#"export const f = (x: unknown): asserts x is string => {};"#,
            &[r#"asserts x is string"#],
        ),
        (
            r#"export const f = (x: unknown): asserts x => { if (x === undefined) throw new Error("a"); };"#,
            &[r#"asserts x"#],
        ),
        (
            r#"export const f = (x: unknown): asserts x is string => { if (typeof x === "number") return; if (typeof x !== "string") throw new Error("a"); };"#,
            &[r#"asserts x is string"#],
        ),
        (
            r#"export class A { constructor(readonly kind: string) {} isB(): this is B { return this instanceof B; } } export class B extends A { b = 1; }"#,
            &[],
        ),
        (
            r#"export class A { isB(): this is B { return true; } } export class B extends A { b = 1; }"#,
            &["this is B"],
        ),
        (
            r#"export const a = [1, undefined].filter((x): x is number => x !== undefined);"#,
            &[],
        ),
        (
            r#"export const a = ["a", 1].filter((x): x is string => typeof x === "string" && x.length > 0);"#,
            &[],
        ),
        (
            r#"interface A { a?: string } interface B extends A { a: string; b?: number } export const f = (x: A): x is B => x.a !== undefined;"#,
            &[],
        ),
        (
            r#"export const f = (x: Record<string, unknown>): x is { a: string; b?: number } => typeof x.a === "string";"#,
            &["x is { a: string; b?: number }"],
        ),
        (
            r#"export const a = [1, undefined].filter((x): x is number => true);"#,
            &["x is number"],
        ),
        (
            r#"export const f = (x: unknown): x is string => { { const x = "a"; return typeof x === "string"; } };"#,
            &["x is string"],
        ),
        (
            r#"export function f(x: unknown): x is string; export function f(y: unknown) { return true; }"#,
            &["x is string"],
        ),
        (
            r#"export function f(x: unknown): x is string; export function f(y: unknown) { return typeof y === "string"; }"#,
            &[],
        ),
        (
            r#"export function f(x: unknown): x is string { const g = (y: unknown): y is number => true; return typeof x === "string" && !g(x); }"#,
            &["y is number"],
        ),
        (
            r#"export function f(x: unknown): x is string { const g = (x: unknown) => { return true; }; g(1); return typeof x === "string"; }"#,
            &[],
        ),
        (
            "export declare function f(x: unknown): x is string; export type G = (x: unknown) => x is string;",
            &[],
        ),
        (
            "/* a */ export const f = (x: unknown): x is string => true; // the end",
            &["x is string"],
        ),
    ],
)];

/// Types and values that the code of [`PROPERTY_VALUES`] can use.
const BEFORE_VALUES: &str = r#"interface Form { name: string; age: number } interface Names { first: string; last: string } interface Loose { name?: string; age?: number } type Shape = { kind: "circle"; radius: number } | { kind: "square"; side: number }; type Change = { key: "name"; value: string } | { key: "age"; value: number }; interface State { a: { status: "idle" | "busy" }; b: { status: "idle" | "busy" } } declare const form: Form; declare const names: Names; declare const other: Form; declare const loose: Loose; declare const key: keyof Form; declare const either: string | number; declare const text: string; declare const change: Change; declare const yes: boolean; "#;

const PROPERTY_VALUES: &[(&str, &[Case])] = &[(
    "no-unsafe-property-value",
    &[
        // A key that can be one of several names.
        (
            "export const f = (key: keyof Form, value: string): Form => ({ ...form, [key]: value });",
            &["[key]: value"],
        ),
        (
            "export const a = { ...form, [key]: text };",
            &["[key]: text"],
        ),
        ("export const a = { ...form, [(key)]: 1 };", &["[(key)]: 1"]),
        ("export const a: Loose = { [key]: text };", &["[key]: text"]),
        (
            "export const a: Form = { name: 'a', age: 1, [key]: text };",
            &["[key]: text"],
        ),
        (
            "export const a = { name: 'a', age: 1, [key]: text };",
            &["[key]: text"],
        ),
        (
            "export const a: Form | undefined = { ...form, [key]: text };",
            &["[key]: text"],
        ),
        (
            "export const a: Form[] = [{ ...form, [key]: text }];",
            &["[key]: text"],
        ),
        (
            "export const a = [form].map((each) => ({ ...each, [key]: text }));",
            &["[key]: text"],
        ),
        (
            "export const a = async (): Promise<Form> => ({ ...form, [key]: text });",
            &["[key]: text"],
        ),
        (
            "export const a = { ...form, [key]: text } satisfies Form;",
            &["[key]: text"],
        ),
        (
            "declare function set(next: Form | ((old: Form) => Form)): void; set({ ...form, [key]: text }); set((old) => ({ ...old, [key]: text }));",
            &["[key]: text", "[key]: text"],
        ),
        (
            "declare function use<T>(value: T): T; export const a = use({ ...form, [key]: text });",
            &["[key]: text"],
        ),
        (
            "export const a = { ...form, [key]: either };",
            &["[key]: either"],
        ),
        (
            "export const a = { ...form, [key]: yes ? text : 1 };",
            &["[key]: yes ? text : 1"],
        ),
        (
            "export const a = { ...form, [key]() { return 1; } };",
            &["[key]() { return 1; }"],
        ),
        (
            "export const a: Record<string, number> = { ...{ b: 1, c: 2 }, [text]: 'd' };",
            &["[text]: 'd'"],
        ),
        (
            "const one = Symbol(), two = Symbol(); interface Both { [one]: string; [two]: number } declare const both: Both; declare const either_: typeof one | typeof two; export const a: Both = { ...both, [either_]: 'a' };",
            &["[either_]: 'a'"],
        ),
        (
            "enum Field { Name = 'name', Age = 'age' } declare const field: Field; export const a = { ...form, [field]: text, [Field.Name]: text };",
            &["[field]: text"],
        ),
        // Values that fit all of them.
        (
            "declare const part: keyof Names; export const a: Names = { ...names, [part]: text };",
            &[],
        ),
        (
            "declare const part: 'name'; export const a: Form = { ...form, [part]: text, ['age']: 1 };",
            &[],
        ),
        (
            "export const a: Record<string, unknown> = { ...form, [key]: text };",
            &[],
        ),
        ("export const a: unknown = { ...form, [key]: text };", &[]),
        (
            "export const a: string = JSON.stringify({ ...form, [key]: text });",
            &[],
        ),
        (
            "export const a: { name: string | number; age: string | number } = { ...form, [key]: text };",
            &[],
        ),
        (
            "declare const all: Record<string, number>; export const a = { ...all, [text]: 1 };",
            &[],
        ),
        ("export const a = { [key]: text };", &[]),
        (
            "if (key === 'name') console.log({ ...form, [key]: text });",
            &[],
        ),
        // The same name comes again.
        ("export const a: Form = { [key]: text, ...form };", &[]),
        (
            "export const a: Form = { ...form, [key]: text, age: 1 };",
            &[],
        ),
        (
            "export const a: Form = { ...form, [key]: text, ['age']: 1 };",
            &[],
        ),
        (
            "export const a: Form = { ...form, [key]: text, ...loose };",
            &["[key]: text"],
        ),
        // Any text.
        (
            "export const a: Form = { ...form, [text]: text };",
            &["[text]: text"],
        ),
        ("export const a: Names = { ...names, [text]: text };", &[]),
        (
            "export const a = { color: 'red', [text]: { color: 'blue' } };",
            &[],
        ),
        (
            "interface Style { color: string; [selector: string]: string | Style } export const a: Style = { color: 'red', [text]: { color: 'blue' } };",
            &[],
        ),
        // The type of the value depends on that of the key.
        (
            "export const f = <K extends keyof Form>(key: K, value: Form[K]): Form => ({ ...form, [key]: value });",
            &[],
        ),
        (
            "export const f = <K extends keyof Form>(key: K, value: string): Form => ({ ...form, [key]: value });",
            &["[key]: value"],
        ),
        (
            "export const f = <K extends 'age'>(key: K, value: string): Form => ({ ...form, [key]: value });",
            &["[key]: value"],
        ),
        (
            "export const f = <K extends keyof Form, V extends Form[K]>(key: K, value: V): Form => ({ ...form, [key]: value });",
            &[],
        ),
        (
            "export const f = <K extends keyof Form>(key: K, value?: Form[K]): Form => ({ ...form, [key]: value });",
            &["[key]: value"],
        ),
        (
            "export const f = <K extends keyof Form>(key: K, value?: Form[K]): Form => ({ ...form, [key]: value ?? form[key] });",
            &[],
        ),
        (
            "export const f = <K extends keyof Form, L extends keyof Form>(key: K, value: Form[L]): Form => ({ ...form, [key]: value });",
            &["[key]: value"],
        ),
        (
            "export const f = <K extends keyof Form>(key: K, change: (old: Form[K]) => Form[K]): Form => ({ ...form, [key]: change(form[key]) });",
            &[],
        ),
        (
            "export const f = <T, K extends keyof T>(all: T, key: K, value: T[K]): T => ({ ...all, [key]: value });",
            &[],
        ),
        (
            "export const f = <T extends Form, K extends keyof T>(all: T, key: K, value: T[K]): T => ({ ...all, [key]: value });",
            &[],
        ),
        (
            "export const f = <T, K extends keyof T>(all: T, key: K, value: string): T => ({ ...all, [key]: value });",
            &["[key]: value"],
        ),
        (
            "export const f = <T extends { name: string }>(all: T, key: keyof T, value: string): T => ({ ...all, [key]: value });",
            &["[key]: value"],
        ),
        (
            "export const f = <T,>(all: T, key: keyof T, value: T[keyof T]): T => ({ ...all, [key]: value });",
            &["[key]: value"],
        ),
        (
            "export const f = <T,>(all: T, more: T, key: keyof T): T => ({ ...all, [key]: more[key] });",
            &[],
        ),
        (
            "export const f = <T, K extends keyof T>(all: Partial<T>, key: K, value: T[K]): Partial<T> => ({ ...all, [key]: value });",
            &[],
        ),
        (
            "export const f = <T,>(all: Partial<Record<keyof T, string>>, key: keyof T): Partial<Record<keyof T, string>> => ({ ...all, [key]: 'Required' });",
            &[],
        ),
        (
            "export const f = <T,>(all: Partial<Record<keyof T, string>>, key: keyof T): Partial<Record<keyof T, string>> => ({ ...all, [key]: 1 });",
            &["[key]: 1"],
        ),
        // The value comes from the same place as the key.
        (
            "export const a: Form = { ...form, [key]: other[key] };",
            &[],
        ),
        (
            "export const a: Form = { ...form, [key]: loose[key] };",
            &["[key]: loose[key]"],
        ),
        (
            "export const a: Form = { ...form, [key]: loose[key] ?? other[key] };",
            &[],
        ),
        (
            "export const a: Form = { ...form, [key]: yes ? form[key] : other[key] };",
            &[],
        ),
        (
            "declare const last: keyof Form; export const a: Form = { ...form, [key]: other[last] };",
            &["[key]: other[last]"],
        ),
        (
            "declare const maybe: Form | undefined; export const a: Loose = { ...loose, [key]: maybe?.[key] }; export const b: Form = { ...form, [key]: maybe?.[key] };",
            &["[key]: maybe?.[key]"],
        ),
        (
            "export const a: Form = { ...form, [change.key]: change.value };",
            &[],
        ),
        (
            "declare const last: Change; export const a: Form = { ...form, [change.key]: last.value };",
            &["[change.key]: last.value"],
        ),
        (
            "export const f = ({ key, value }: Change): Form => ({ ...form, [key]: value });",
            &[],
        ),
        (
            "export const f = ({ key, value }: Change): Form => { value = 1; return { ...form, [key]: value === 1 ? value : value }; };",
            &["[key]: value === 1 ? value : value"],
        ),
        (
            "export const f = ({ key: k, value: v }: { key: keyof Form; value: string | number }): Form => ({ ...form, [k]: v });",
            &["[k]: v"],
        ),
        (
            "declare const all: (['name', string] | ['age', number])[]; let next: Form = form; for (const [key, value] of all) next = { ...next, [key]: value };",
            &[],
        ),
        // Objects and lists that are written there.
        (
            "declare const state: State; declare const part: keyof State; export const a: State = { ...state, [part]: { status: 'idle' } };",
            &[],
        ),
        (
            "declare const state: State; declare const part: keyof State; export const a: State = { ...state, [part]: { status: 'gone' } };",
            &["[part]: { status: 'gone' }"],
        ),
        (
            "declare const state: State; declare const part: keyof State; export const a: State = { ...state, [part]: {} };",
            &["[part]: {}"],
        ),
        (
            "declare const lists: { a: ('x' | 'y')[]; b: ['x'] }; declare const part: 'a' | 'b'; export const a: typeof lists = { ...lists, [part]: ['x'] };",
            &[],
        ),
        (
            "declare const lists: { a: ('x' | 'y')[]; b: ['x'] }; declare const part: 'a' | 'b'; export const a: typeof lists = { ...lists, [part]: ['y'] };",
            &["[part]: ['y']"],
        ),
        // Patterns, and other things that are no values.
        (
            "export const { [key]: a } = form; let b: string | number; ({ [key]: b } = form); console.log(b);",
            &[],
        ),
        // `Object.assign`
        ("Object.assign(form, { age: 'old' });", &["age: 'old'"]),
        (
            "Object.assign(form, { name: 'a' }, { ['age']: 'old' });",
            &["['age']: 'old'"],
        ),
        ("const age = 'old'; Object.assign(form, { age });", &["age"]),
        (
            "Object.assign(form, { age: 1, more: 'b' }, undefined, null, loose, other);",
            &[],
        ),
        (
            "declare const wrong: { age: string }; Object.assign(form, wrong); Object.assign(form, { ...wrong }); Object.assign(form, yes && wrong); Object.assign(form, yes ? other : wrong);",
            &["wrong", "wrong", "wrong", "wrong"],
        ),
        (
            "declare const wrong: { age: string }; Object.assign(form, { ...wrong, age: 1 });",
            &[],
        ),
        (
            "declare const wrong: { age?: number | null }; Object.assign(form, wrong);",
            &["wrong"],
        ),
        (
            "Object.assign(form, { [key]: text }); Object.assign(form, { [key]: other[key] });",
            &["[key]: text"],
        ),
        (
            "declare const shape: Shape; Object.assign(shape, { kind: 'circle' });",
            &[],
        ),
        (
            "declare const all: Record<string, number>; Object.assign(all, { a: 1 }, { b: 'c' });",
            &["b: 'c'"],
        ),
        (
            "declare const all: Record<string, number>; declare const texts: Record<string, string>; Object.assign(all, texts);",
            &["texts"],
        ),
        (
            "class User { name = 'a'; constructor(values: Partial<User>) { Object.assign(this, values); } set(name: number) { Object.assign(this, { name }); } }  export const a = User;",
            &["name"],
        ),
        (
            "class Other { age = 1; name() { return 1; } } Object.assign(form, new Other());",
            &[],
        ),
        (
            "export const a = Object.assign({}, form, { age: 'old' }); export const b = Object.assign(() => 1, { displayName: 'b' });",
            &[],
        ),
        (
            "declare const element: HTMLElement; Object.assign(element.style, { color: 'red', [text]: 'blue' }); Object.assign(element, { id: 1 });",
            &["id: 1"],
        ),
        (
            "const Object = { assign: (a: Form, b: { age: string }) => [a, b] }; Object.assign(form, { age: 'old' });",
            &[],
        ),
        (
            "declare const data: any; Object.assign(data, { age: 'old' }); Object.assign(form, data);",
            &[],
        ),
    ],
)];

#[test]
fn checks_values_of_properties() {
    check_all(PROPERTY_VALUES, BEFORE_VALUES, &json!({}));
}

#[test]
fn checks_type_guards() {
    check_all(
        GUARDS,
        BEFORE_GUARDS,
        &json!({ "exactOptionalPropertyTypes": true }),
    );
}

#[test]
fn explains_how_to_replace_declare() {
    let code = "declare const a: string;\ndeclare type B = string;\nexport class C { declare d: string }\ndeclare global { var e: string; }";
    let found = problems_in(&[code.to_owned()], &json!({}));
    let messages: Vec<&str> = found[0]
        .iter()
        .filter(|problem| problem.name == "no-declare")
        .map(|problem| problem.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "Nothing checks that what this declares exists. Import the real thing, or move this to a `.d.ts` file.",
            "`declare` does nothing in front of a type. Remove it.",
            "Nothing checks that this field has a value of its type. Remove `declare`, and give the field a value.",
            "Nothing checks that what this declares exists. Move it to a `.d.ts` file. If it is a namespace with only types, it is enough to remove `declare`.",
        ]
    );
}

#[test]
fn finds_mistakes() {
    check_all(RULES, "", &json!({}));
}

#[test]
fn finds_methods_that_accept_too_little() {
    check_all(METHODS, BEFORE_METHODS, &json!({}));
}

#[test]
fn finds_code_that_is_not_checked() {
    check_all(UNSAFE, BEFORE_UNSAFE, &json!({}));
}

const BEFORE_CHOICES: &str = "declare const n: number | undefined; declare const s: string | undefined; declare const b: boolean | undefined; declare const o: { a: string } | undefined; declare const yes: boolean; declare const count: number; declare const text: string; declare const log: (value: unknown) => void; ";

/// Rules about values that are easy to forget.
const CHOICES: &[(&str, &[Case])] = &[
    (
        "no-deprecated",
        &[
            ("\n/** @deprecated Use b */ const a = 1; log(a);", &["a"]),
            (
                "\n/** @deprecated */ const a = () => 1; a(); log({ a });",
                &["a", "a"],
            ),
            (
                "\n/** @deprecated */ function f(x: string): void; function f(x: number): void; function f(x: unknown) { log(x); } f(1); f('');",
                &["f"],
            ),
            (
                "interface A { \n/** @deprecated */ b: string; c: string } declare const a: A; log(a.b); log(a['b']); log(a.c); const { b: d } = a; log(d);",
                &["b", "'b'", "b"],
            ),
            ("import { old } from 'library'; old();", &["old"]),
            ("import { fresh } from 'library'; fresh();", &[]),
            ("log(escape('a')); log(encodeURI('a'));", &["escape"]),
        ],
    ),
    (
        "no-primitive-constructor",
        &[
            (
                "log(Boolean(n)); log(Number(s)); log(String(n));",
                &["Boolean(n)", "Number(s)", "String(n)"],
            ),
            (
                "log(new Boolean(false)); log(new Number(1)); log(new String(''));",
                &["new Boolean(false)", "new Number(1)", "new String('')"],
            ),
            (
                "log([n].filter(Boolean)); log(['1'].map(Number)); log([1].map((String)));",
                &["Boolean", "Number", "String"],
            ),
            // Methods, types and descriptions convert nothing.
            (
                "log(Number.parseFloat('1')); log(String.raw`a`); log({ type: Number, all: [String, Boolean] }); log(Number); let x: Number = 1; log(x);",
                &[],
            ),
            (
                "log(Number(1n)); declare const big: bigint; log(Number(big)); log(new Number(1n));",
                &["new Number(1n)"],
            ),
            ("const Number = (x: string) => x; log(Number(''));", &[]),
            ("log(BigInt(1)); log(new Date(0)); log(Symbol('a'));", &[]),
        ],
    ),
    (
        "prefer-nullish-coalescing",
        &[
            (
                "log(n || 10); log(s || 'a'); log(b || true);",
                &["||", "||", "||"],
            ),
            ("let m = n; m ||= 10; log(m);", &["||="]),
            ("log(n ?? 10); log(o || { a: '' }); log(count || 10);", &[]),
            // The result is the same.
            ("log(s || ''); log(n || 0); log(b || false);", &[]),
            ("log(b || yes); log(b || n);", &["||"]),
            (
                "if (n || s) log(1); log(n || s ? 1 : 2); log(!(n || s)); while (n || yes) log(1);",
                &[],
            ),
            ("log(yes && s || 'a');", &[]),
            (
                "declare const d: 'a' | 'b' | undefined; log(d || 'a'); declare const z: 0 | 1 | undefined; log(z || 1);",
                &["||"],
            ),
            ("declare const big: bigint | null; log(big || 1n);", &["||"]),
            ("declare const x: unknown; log(x || 1);", &[]),
            (
                "export const f = <T extends string | undefined>(x: T) => x || 'a';",
                &["||"],
            ),
        ],
    ),
    (
        "require-array-sort-compare",
        &[
            (
                "[1, 10, 2].sort(); [1].toSorted(); [n].sort();",
                &["sort", "toSorted", "sort"],
            ),
            (
                "['a'].sort(); [s].sort(); [].sort(); ['a' as const].toSorted();",
                &[],
            ),
            (
                "[1].sort((a, b) => a - b); new Float64Array(1).sort();",
                &[],
            ),
            (
                "declare const l: readonly number[] | undefined; l?.toSorted(); declare const t: [number, string]; t.sort();",
                &["toSorted", "sort"],
            ),
            (
                "declare const e: ('a' | 'b')[] | Date[]; e.sort();",
                &["sort"],
            ),
            (
                "export const f = <T,>(l: T[]) => l.sort(); export const g = <T extends string>(l: T[]) => l.sort();",
                &["sort"],
            ),
            (
                "declare const mine: { sort: () => number[] }; mine.sort();",
                &[],
            ),
        ],
    ),
    (
        "strict-boolean-expressions",
        &[
            (
                "if (count) log(1); if (text) log(1); if (n) log(1); if (b) log(1);",
                &["count", "text", "n", "b"],
            ),
            (
                "if (o) log(1); if (yes) log(1); if (count > 0) log(1);",
                &[],
            ),
            (
                "log(!count); log(count ? 1 : 2); while (text) log(1);",
                &["count", "count", "text"],
            ),
            (
                "log(count && 1); if (yes && (count || text)) log(1);",
                &["count", "count", "text"],
            ),
            ("log(yes && count); log(n ?? 1);", &[]),
            ("declare const u: unknown; if (u) log(1);", &["u"]),
            ("export const f = <T,>(x: T) => (x ? 1 : 2);", &["x"]),
            (
                "log([1].filter((x) => x)); log([1].filter((x) => x > 1)); log([o].filter((x) => x?.a));",
                &["x", "x?.a"],
            ),
            (
                "const get = (x: number) => x; log([1].some(get));",
                &["get"],
            ),
            (
                "declare const d: 'a' | 'b' | undefined; if (d) log(1); while (true) log(1);",
                &[],
            ),
        ],
    ),
    (
        "switch-exhaustiveness-check",
        &[
            (
                "declare const k: 'a' | 'b'; switch (k) { case 'a': log(1); }",
                &["k"],
            ),
            (
                "declare const k: 'a' | 'b'; switch (k) { case 'a': case 'b': log(1); } switch (k) { case 'a': break; default: log(1); }",
                &[],
            ),
            (
                "declare const k: 'a' | undefined | null; switch (k) { case 'a': case undefined: log(1); } switch (k) { case 'a': case null: case undefined: log(1); }",
                &["k"],
            ),
            (
                "enum E { A, B } declare const e: E; switch (e) { case E.A: log(1); } switch (e) { case E.A: case E.B: log(1); }",
                &["e"],
            ),
            ("switch (yes) { case true: log(1); }", &["yes"]),
            (
                "switch (true) { case yes: log(1); } switch (text) { case 'a': log(1); }",
                &[],
            ),
            (
                "type S = { kind: 'a' } | { kind: 'b' }; declare const v: S; switch (v.kind) { case 'a': log(1); }",
                &["v.kind"],
            ),
            (
                "declare const k: 'a' | 'b'; if (k === 'a') log(1); else switch (k) { case 'b': log(1); }",
                &[],
            ),
            ("switch (n) { case 1: log(1); }", &["n"]),
            (
                "export const f = <T extends 1 | 2>(x: T) => { switch (x) { case 1: log(1); } };",
                &["x"],
            ),
        ],
    ),
];

#[test]
fn finds_forgotten_values() {
    check_all(CHOICES, BEFORE_CHOICES, &json!({}));
}

#[test]
fn says_which_values_are_forgotten() {
    let code = format!(
        "{BEFORE_CHOICES}\n/** @deprecated Use `b`\n * instead.\n * @see c */ const a = 1; log(a);\n/** @deprecated Use d.\n *\n * Or not. */ function c() {{}} c(); declare const k: 1 | 2 | 3 | 4 | 5 | 6 | 7; switch (k) {{ case 1: log(1); }} log(n || 1); if (n) log(1);"
    );
    let found = problems_in(&[code], &json!({}));
    let names = [
        "no-deprecated",
        "prefer-nullish-coalescing",
        "strict-boolean-expressions",
        "switch-exhaustiveness-check",
    ];
    let messages: Vec<&str> = found[0]
        .iter()
        .filter(|problem| names.contains(&problem.name))
        .map(|problem| problem.message.as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "`a` is deprecated: Use `b` instead.",
            "`c` is deprecated: Use d.",
            "This `switch` does nothing for `2`, `3`, `4`, `5`, `6`, and 1 more. Add a `case` for each, or a `default`.",
            "`n` counts as false for a missing value and `0`. Compare it with what you mean.",
            "`||` also replaces `0`. Use `??` to replace only `null` and `undefined`.",
            "`n` counts as false for a missing value and `0`. Compare it with what you mean.",
        ]
    );
}

#[test]
fn tests_all_errors() {
    let tested: BTreeSet<&str> = RULES
        .iter()
        .chain(UNSAFE)
        .chain(GUARDS)
        .chain(METHODS)
        .chain(CLAIMS)
        .chain(PROPERTY_VALUES)
        .chain(CHOICES)
        .map(|(name, _)| *name)
        // The tests of these are in `crates/checker/tests` and `packages/pure-program/test`.
        .chain([
            UNSAFE_MUTATION,
            UNSAFE_NARROWING,
            UNSAFE_SPREAD,
            WRONG_DECLARATION,
            WRONG_EFFECTS,
        ])
        .collect();
    assert_eq!(tested.into_iter().collect::<Vec<_>>(), NAMES);
}

#[test]
fn knows_that_indexes_are_checked() {
    let rules: &[(&str, &[Case])] = &[(
        "no-unnecessary-condition",
        &[
            ("const a: string[] = []; a[0]?.length; a[0] ?? 'b';", &[]),
            (
                "const a: string[] = []; if (a[0]) console.log(a[0] ?? 'b');",
                &["a[0]"],
            ),
            ("const a: [string] = ['a']; a[0]?.length;", &["?."]),
        ],
    )];
    check_all(rules, "", &json!({ "noUncheckedIndexedAccess": true }));
}

#[test]
fn does_not_guess_without_strict_types() {
    let code = "declare const a: { b: 1 }; if (a) console.log(1); a?.b;".to_owned();
    let found = problems_in(&[code], &json!({ "strict": false }));
    assert!(
        found[0]
            .iter()
            .all(|problem| problem.name != "no-unnecessary-condition")
    );
}

#[test]
fn explains_what_is_wrong() {
    let code = r#"// @ts-ignore
export const a = {} as { b: string }, c: any = [1][0]!, d = JSON.parse("").e;
export const f = async (g: number | undefined) => { f(1); return `${g}`; };"#;
    let found = problems_in(&[code.to_owned()], &json!({}));
    let messages: Vec<String> = found[0]
        .iter()
        .map(|problem| format!("{}: {}", problem.name, problem.message))
        .collect();
    assert_eq!(
        messages,
        [
            "no-ts-comment: `@ts-ignore` hides type errors. Fix the error instead.",
            "no-assertion: Nothing checks that this has the type `{ b: string }`. Check it in code, or give the value the right type where it is made.",
            "no-any: `any` turns off type checking. Use `unknown` instead, or the real type.",
            "no-non-null: Nothing checks that this is not `null` or `undefined`. Check it in code instead of with `!`.",
            "no-unsafe-any: `JSON.parse(\"\")` has the type `any`, so nothing checks that reading a property of it works.",
            "no-floating-promises: Nothing waits for this promise, so an error in it gets lost. Use `await`, or `.catch(...)`, or `void` if that is meant.",
            "restrict-template-expressions: This has the type `number | undefined`, which is no text or number, so the result can be a text such as `undefined`.",
        ]
    );
}

#[test]
fn counts_as_javascript_does() {
    let code = "const face = '\u{1F600}'; face;";
    let found = problems_in(&[code.to_owned()], &json!({}));
    let start = code[..code.rfind("face").expect("it is there")]
        .encode_utf16()
        .count();
    assert_eq!(found[0][0].start as usize, start);
}
