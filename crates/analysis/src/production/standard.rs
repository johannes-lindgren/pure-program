//! What every browser has had since 2020, so that a replacement for it is never used.

use std::sync::LazyLock;

use regex::Regex;

const OBJECTS: &str = "globalThis Reflect Math JSON Intl";
const FUNCTIONS: &str = "Object Function Array String Number Boolean Symbol BigInt Date RegExp Error Promise Proxy Map Set WeakMap WeakSet atob btoa URL URLSearchParams TextEncoder TextDecoder AbortController queueMicrotask setTimeout clearTimeout setInterval clearInterval ArrayBuffer DataView Int8Array Uint8Array Uint8ClampedArray Int16Array Uint16Array Int32Array Uint32Array Float32Array Float64Array";

fn has(names: &str, name: &str) -> bool {
    names.split(' ').any(|each| each == name)
}

/// What `typeof` gives for a global variable.
pub fn type_of(name: &str) -> Option<&'static str> {
    if has(OBJECTS, name) {
        Some("object")
    } else {
        has(FUNCTIONS, name).then_some("function")
    }
}

/// The functions of each. Node.js has them too, if it has the object at all.
const MEMBERS: [(&str, &str); 21] = [
    ("Array", "from isArray of"),
    (
        "Array.prototype",
        "concat copyWithin entries every fill filter find findIndex flat flatMap forEach includes indexOf join keys lastIndexOf map pop push reduce reduceRight reverse shift slice some sort splice unshift values",
    ),
    ("ArrayBuffer", "isView"),
    ("ArrayBuffer.prototype", "slice"),
    ("Date", "UTC now parse"),
    ("Date.prototype", "toISOString toJSON"),
    (
        "Element.prototype",
        "after append before closest matches prepend remove replaceWith",
    ),
    ("Function.prototype", "apply bind call"),
    ("JSON", "parse stringify"),
    (
        "Math",
        "acosh asinh atanh cbrt clz32 cosh expm1 fround hypot imul log10 log1p log2 sign sinh tanh trunc",
    ),
    ("NodeList.prototype", "forEach"),
    (
        "Number",
        "isFinite isInteger isNaN isSafeInteger parseFloat parseInt",
    ),
    (
        "Object",
        "assign create defineProperties defineProperty entries freeze fromEntries getOwnPropertyDescriptor getOwnPropertyDescriptors getOwnPropertyNames getOwnPropertySymbols getPrototypeOf is isExtensible isFrozen isSealed keys preventExtensions seal setPrototypeOf values",
    ),
    (
        "Object.prototype",
        "hasOwnProperty isPrototypeOf propertyIsEnumerable toString",
    ),
    ("Promise", "all race reject resolve"),
    ("Promise.prototype", "catch finally then"),
    (
        "Reflect",
        "apply construct defineProperty deleteProperty get getOwnPropertyDescriptor getPrototypeOf has isExtensible ownKeys preventExtensions set setPrototypeOf",
    ),
    ("RegExp.prototype", "exec test"),
    ("String", "fromCharCode fromCodePoint raw"),
    (
        "String.prototype",
        "codePointAt endsWith includes indexOf match normalize padEnd padStart repeat replace search slice split startsWith trim trimEnd trimStart",
    ),
    (
        "Symbol",
        "asyncIterator for hasInstance iterator toPrimitive toStringTag",
    ),
];

/// Whether an object, such as `Array` or `Array.prototype`, has this.
pub fn has_member(owner: &str, name: &str) -> bool {
    MEMBERS
        .iter()
        .any(|(each, names)| *each == owner && has(names, name))
}

/// Whether code can ask if one of these is there. Most files do not, so this saves looking at them.
pub static ASKS_FOR_STANDARD: LazyLock<Regex> = LazyLock::new(|| {
    let globals = format!("{OBJECTS} {FUNCTIONS}").replace(' ', "|");
    let mut owners: Vec<&str> = MEMBERS
        .iter()
        .filter_map(|(owner, _)| owner.split('.').next())
        .collect();
    owners.dedup();
    let owners = owners.join("|");
    Regex::new(&format!(
        r"(?-u:\b)typeof (?:{globals})(?-u:\b)|(?:{owners}|\[\])\.(?:prototype\.)?[A-Za-z0-9_]+\s*(?:\|\||&&|\?(?:[^.]|$)|[!=]=|[),;])"
    ))
    .expect("it is valid")
});
