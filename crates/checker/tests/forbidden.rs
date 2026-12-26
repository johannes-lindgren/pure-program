//! Changes of global variables, which `forbidden-effects` does not accept.

mod cases;

use cases::{Case, check, check_messages};

const BEFORE: &str = r"
declare const value: any;
declare const key: string;
declare global {
  interface Window { app?: { count: number } & Record<string, unknown>; list?: string[]; name2: string }
  var shop: string;
}
";

const CHANGES: &[Case] = &[
    ("a property of window", "\nwindow.fetch = value; // error"),
    (
        "other names of window",
        "\nglobalThis.fetch = value; // error\nself.fetch = value; // error\nwindow.window.fetch = value; // error\ndocument.defaultView!.fetch = value; // error",
    ),
    ("only the name", "\nshop = value; // error"),
    (
        "inside of a function",
        "\nexport const patch = () => {\n  window.fetch = value; // error\n};",
    ),
    (
        "a function in a function",
        "\nexport const patch = () => [1].map(() => {\n  window.fetch = value; // error\n  return 1;\n});",
    ),
    (
        "each place",
        "\nexport const patch = () => {\n  window.fetch = value; // error\n  window.fetch = value; // error\n};",
    ),
    (
        "a string as the name",
        "\nwindow[\"fetch\"] = value; // error",
    ),
    (
        "a name that is not known",
        "\nvalue(() => { (window as any)[key] = 1 }); // error",
    ),
    (
        "a new property",
        "\n(window as any).mine = value; // error\nwindow.app ??= value; // error\nwindow.app = window.app || value; // error",
    ),
    (
        "delete and counting",
        "\ndelete window.app; // error\n(window as any).count++; // error",
    ),
    (
        "destructuring",
        "\n[window.name2] = [\"a\"]; // error\n({ a: window.name2 } = { a: \"a\" }); // error",
    ),
    ("a loop", "\nfor (window.name2 of [\"a\"]) {} // error"),
    (
        "another name for window",
        "\nconst w = window;\nw.fetch = value; // error\nexport const patch = () => {\n  w.fetch = value; // error\n  const own = w;\n  own.fetch = value; // error\n};",
    ),
    (
        "a variable that can be window",
        "\nconst w: any = typeof window === \"undefined\" ? globalThis : window;\nw.fetch = value; // error\nconst other: any = typeof window === \"undefined\" ? {} : window;\nother.fetch = value; // error",
    ),
    (
        "a function that gives window",
        "\nconst find = (): Window => window;\nfind().name2 = \"a\"; // error",
    ),
    (
        "a parameter",
        "\nexport const patch = (w: Window) => {\n  w.name2 = \"a\"; // error\n};",
    ),
    (
        "a function in place",
        "\n(function (root: any) {\n  root.shop = value; // error\n})(window);",
    ),
    (
        "Object.assign",
        "\nObject.assign(window, { fetch: value }); // error\nObject.assign(window, value); // error\nObject.assign(globalThis, { a: 1 }); // error",
    ),
    (
        "Object.defineProperty",
        "\nObject.defineProperty(window, \"fetch\", { value }); // error\nObject.defineProperty(window, key, { value }); // error\nReflect.set(window, \"fetch\", value); // error\nReflect.deleteProperty(window, \"fetch\"); // error",
    ),
    (
        "a function that changes what it gets",
        "\nconst patch = (target: any) => { target.fetch = value };\npatch(window); // error",
    ),
    (
        "a function that passes it on",
        "\nconst set = (target: any) => { target.fetch = value };\nconst patch = (target: any) => { set(target) };\npatch(window); // error",
    ),
    (
        "a prototype",
        "\n(Array.prototype as any).first = value; // error\nString.prototype.trim = value; // error\nObject.defineProperty(Array.prototype, \"first\", { value }); // error\nObject.assign(Array.prototype, { first: value }); // error",
    ),
    (
        "another name for a prototype",
        "\nconst proto: any = Array.prototype;\nproto.first = value; // error",
    ),
    ("an event handler", "\nwindow.onerror = () => {}; // error"),
];

const FINE: &[Case] = &[
    (
        "the document",
        "\ndocument.title = \"Shop\";\nwindow.document.title = \"Shop\";\ndocument.body.className = \"a\";\ndocument.cookie = \"a=1\";\nconst { body } = document;\nbody.id = \"a\";\ndocument.body.append(\"a\");",
    ),
    (
        "navigation",
        "\nlocation.href = \"/a\";\nwindow.location.href = \"/a\";\nwindow.location = \"/a\" as any;\nlocation = \"/a\" as any;\nhistory.pushState(null, \"\", \"/a\");\nlocation.assign(\"/a\");\nwindow.location.hash = \"a\";",
    ),
    (
        "storage",
        "\nlocalStorage.theme = \"dark\";\nwindow.localStorage.setItem(\"a\", \"b\");\nsessionStorage[\"a\"] = \"b\";",
    ),
    (
        "something inside of a property",
        "\nwindow.list?.push(\"a\");\nif (window.app) window.app.count += 1;",
    ),
    (
        "own variables with the same names",
        "\nexport const run = () => {\n  const window = { fetch: 1 };\n  window.fetch = 2;\n  let fetch = 1;\n  fetch = 2;\n  const self: any = {};\n  self.name = \"a\";\n  return [window, fetch, self];\n};",
    ),
    (
        "own objects",
        "\nclass Box { fetch = 1; set() { this.fetch = 2 } }\nnew Box().set();\nconst shared: Record<string, number> = {};\nexport const add = () => { shared[key] = 1 };\nlet count = 0;\nexport const next = () => { count += 1 };",
    ),
    (
        "own classes",
        "\nclass Box { static size = 1 }\n(Box.prototype as any).a = 1;\nBox.size = 2;",
    ),
    (
        "reading",
        "\nexport const read = () => window.fetch;\nconst copy = { ...window };\ncopy.fetch = value;\nconst same = Object.assign({}, window);\nsame.fetch = value;\nObject.keys(window);\nwindow.addEventListener(\"load\", () => {});\nconst log = (...all: unknown[]) => { console.log(...all) };\nlog(window);",
    ),
    (
        "a value from window",
        "\nconst width = window.innerWidth;\nlet size = width;\nsize += 1;\nexport const twice = size;",
    ),
];

const MESSAGES: &[(Case, &str)] = &[
    (
        ("a name", "window.fetch = value;"),
        "This changes `window.fetch`, which all code shares. The config forbids `mutates(global(\"*\"))`.",
    ),
    (
        ("a prototype", "Array.prototype.at = value;"),
        "This changes `Array.prototype.at`, which all code shares. The config forbids `mutates(global(\"*.prototype.*\"))`.",
    ),
    (
        ("no name", "Object.assign(window, value);"),
        "This can change any property of `window`, which all code shares. The config forbids `mutates(global(\"*\"))`.",
    ),
];

#[test]
fn finds_changes_of_window() {
    check("changes", "forbidden-effects", BEFORE, CHANGES);
}

#[test]
fn accepts_other_changes() {
    check("fine-changes", "forbidden-effects", BEFORE, FINE);
}

#[test]
fn says_what_is_changed() {
    check_messages("change-messages", "forbidden-effects", BEFORE, MESSAGES);
}
