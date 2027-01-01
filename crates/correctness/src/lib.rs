//! Finds code that TypeScript accepts, but that is probably a mistake: a promise that
//! nothing waits for, a condition that is always true, or a value whose type nothing checks.
//!
//! The errors are those of typescript-eslint's strict rules that are about what the code
//! does, and not about its style. Where typescript-eslint has a rule for it, the error has
//! the name of that rule.

// Types are compared by their number, which never changes.
#![allow(clippy::mutable_key_type)]

mod check;
mod errors;
mod rules;
mod syntax;
mod types;

pub use errors::Errors;
use pure_typescript::{File, Program};
pub use rules::unsafe_code::hides_errors;

use crate::check::Check;
use crate::rules::claimed_types::KnownClaims;
use crate::rules::enums::KnownEnums;
use crate::rules::methods::KnownMethods;
use crate::types::{Answers, Types};

/// Something that is probably a mistake.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// One of [`NAMES`].
    pub name: &'static str,
    /// In UTF-16 code units, as TypeScript counts.
    pub start: u32,
    pub end: u32,
    pub message: String,
}

/// These need to know what functions do, so they are found by the command and not here.
pub const UNSAFE_MUTATION: &str = "no-unsafe-mutation";
pub const UNSAFE_NARROWING: &str = "no-unsafe-narrowing";
pub const UNSAFE_SPREAD: &str = "no-unsafe-spread";
/// This one needs the code of libraries.
pub const WRONG_DECLARATION: &str = "no-wrong-declaration";
/// This one too, if a library says what it does.
pub const WRONG_EFFECTS: &str = "no-wrong-effects";

/// A check that seems to be unnecessary can be needed if a function changed the value.
pub const UNNECESSARY_CONDITION: &str = "no-unnecessary-condition";

/// Reports much code that works, such as `if (name)`.
const STRICT_BOOLEAN_EXPRESSIONS: &str = "strict-boolean-expressions";

/// Those that are only on if the config names them.
pub const OFF_BY_DEFAULT: &[&str] = &[STRICT_BOOLEAN_EXPRESSIONS];

/// The names of all errors.
pub const NAMES: &[&str] = &[
    "await-thenable",
    "no-any",
    "no-array-delete",
    "no-assertion",
    "no-base-to-string",
    "no-confusing-void-expression",
    "no-declare",
    "no-deprecated",
    "no-duplicate-enum-values",
    "no-empty-object-type",
    "no-floating-promises",
    "no-for-in-array",
    "no-generated-empty-object-type",
    "no-implied-eval",
    "no-invalid-void-type",
    "no-misused-new",
    "no-misused-promises",
    "no-misused-spread",
    "no-mixed-enums",
    "no-non-null",
    "no-primitive-constructor",
    "no-ts-comment",
    UNNECESSARY_CONDITION,
    "no-unsafe-any",
    "no-unsafe-class-instance-assignment",
    "no-unsafe-declaration-merging",
    "no-unsafe-enum-assignment",
    "no-unsafe-enum-comparison",
    "no-unsafe-function-type",
    "no-unsafe-method",
    UNSAFE_MUTATION,
    UNSAFE_NARROWING,
    "no-unsafe-property-value",
    UNSAFE_SPREAD,
    "no-unsafe-type-argument",
    "no-unsafe-type-guard",
    "no-unsafe-type-parameter",
    "no-unsafe-unary-minus",
    "no-unused-expressions",
    "no-useless-default-assignment",
    "no-var",
    "no-wrapper-object-types",
    WRONG_DECLARATION,
    WRONG_EFFECTS,
    "only-throw-error",
    "prefer-nullish-coalescing",
    "prefer-promise-reject-errors",
    "related-getter-setter-pairs",
    "require-array-sort-compare",
    "restrict-plus-operands",
    "restrict-template-expressions",
    "return-await",
    STRICT_BOOLEAN_EXPRESSIONS,
    "switch-exhaustiveness-check",
    "unbound-method",
    "use-unknown-in-catch-callback-variable",
];

/// Checks the files of one program. It remembers answers about types, so use the same one for all files.
pub struct Correctness<'a> {
    program: &'a Program<'a>,
    answers: Answers<'a>,
    enums: KnownEnums<'a>,
    methods: KnownMethods<'a>,
    claims: KnownClaims<'a>,
    options: Options,
}

/// Settings of TypeScript that change what a type says.
#[derive(Clone, Copy)]
struct Options {
    /// Whether a type says that a value can be `null` or `undefined`.
    has_strict_null_checks: bool,
    /// Whether `list[index]` can be `undefined`.
    checks_indexes: bool,
}

impl<'a> Correctness<'a> {
    pub fn new(program: &'a Program<'a>) -> Self {
        let option = |name: &str| program.options().get(name)?.as_bool();
        Self {
            program,
            answers: Answers::default(),
            enums: KnownEnums::default(),
            methods: KnownMethods::default(),
            claims: KnownClaims::default(),
            options: Options {
                has_strict_null_checks: option("strictNullChecks")
                    .or_else(|| option("strict"))
                    .unwrap_or(true),
                checks_indexes: option("noUncheckedIndexedAccess").unwrap_or(false),
            },
        }
    }

    /// The problems of a file, in the order of the code. What only other errors need takes no time.
    pub fn check(&self, file: &'a File, errors: Errors) -> Vec<Problem> {
        let types = Types {
            program: self.program,
            answers: &self.answers,
        };
        let check = Check::new(
            types,
            file,
            &self.enums,
            &self.methods,
            &self.claims,
            self.options,
            errors,
        );
        check.run();
        let mut problems = check.problems.into_inner();
        problems.sort_by_key(|problem| (problem.start, problem.end, problem.name));
        problems
    }
}
