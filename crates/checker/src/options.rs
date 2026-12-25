//! The options of TypeScript that a project needs. Without them, TypeScript accepts code that can fail,
//! and types do not say enough to find mistakes.

use serde_json::{Map, Value};

/// The name of the error. It cannot be turned off.
pub const OPTIONS: &str = "typescript-options";

/// What `strict` turns on, unless it is turned off by itself.
const STRICT: [&str; 8] = [
    "noImplicitAny",
    "noImplicitThis",
    "strictBindCallApply",
    "strictBuiltinIteratorReturn",
    "strictFunctionTypes",
    "strictNullChecks",
    "strictPropertyInitialization",
    "useUnknownInCatchVariables",
];

/// Each with the value that it needs, and whether that is the default of TypeScript 7.
///
/// Not here are those about style (`noUnusedLocals`, `noUnusedParameters`,
/// `noPropertyAccessFromIndexSignature`), about how code is built
/// (`isolatedDeclarations`, `verbatimModuleSyntax`), and about code of others (`skipLibCheck`).
const NEEDED: [(&str, bool, bool); 11] = [
    ("strict", true, true),
    ("noUncheckedIndexedAccess", true, false),
    ("exactOptionalPropertyTypes", true, false),
    ("noImplicitReturns", true, false),
    ("noImplicitOverride", true, false),
    ("noFallthroughCasesInSwitch", true, false),
    // Without a value, only editors show these two.
    ("allowUnreachableCode", false, false),
    ("allowUnusedLabels", false, false),
    ("noUncheckedSideEffectImports", true, true),
    ("forceConsistentCasingInFileNames", true, true),
    ("noCheck", false, true),
];

/// One message about all options that are missing.
pub fn mistake_in(options: &Map<String, Value>) -> Option<String> {
    let value = |name: &str| options.get(name).and_then(Value::as_bool);
    let needed = NEEDED.iter().filter(|(name, needed, is_default)| {
        value(name).map_or(!is_default, |value| value != *needed)
    });
    let needed = needed.map(|(name, needed, _)| (name, needed));
    let strict = STRICT.iter().filter(|name| value(name) == Some(false));
    let missing: Vec<_> = needed
        .chain(strict.map(|name| (name, &true)))
        .map(|(name, needed)| format!("`\"{name}\": {needed}`"))
        .collect();
    (!missing.is_empty()).then(|| {
        format!(
            "Add this to `compilerOptions`, because TypeScript accepts code that can fail without it: {}.",
            missing.join(", ")
        )
    })
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::mistake_in;

    fn mistake(options: &Value) -> Option<String> {
        mistake_in(options.as_object().expect("it is an object"))
    }

    fn complete() -> Value {
        json!({
            "noUncheckedIndexedAccess": true, "exactOptionalPropertyTypes": true, "noImplicitReturns": true,
            "noImplicitOverride": true, "noFallthroughCasesInSwitch": true,
            "allowUnreachableCode": false, "allowUnusedLabels": false,
        })
    }

    #[test]
    fn names_all_missing_options_at_once() {
        assert_eq!(mistake(&complete()), None);
        let missing = mistake(&json!({ "strict": false })).expect("options are missing");
        assert!(missing.ends_with("without it: `\"strict\": true`, `\"noUncheckedIndexedAccess\": true`, `\"exactOptionalPropertyTypes\": true`, `\"noImplicitReturns\": true`, `\"noImplicitOverride\": true`, `\"noFallthroughCasesInSwitch\": true`, `\"allowUnreachableCode\": false`, `\"allowUnusedLabels\": false`."), "{missing}");
    }

    #[test]
    fn needs_all_parts_of_strict() {
        let mut options = complete();
        options["strictNullChecks"] = json!(false);
        options["noCheck"] = json!(true);
        let missing = mistake(&options).expect("options are missing");
        assert!(
            missing.ends_with("without it: `\"noCheck\": false`, `\"strictNullChecks\": true`."),
            "{missing}"
        );
    }
}
