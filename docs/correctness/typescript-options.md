# Compiler options

Some errors are detected only with the right options in `tsconfig.json`. The `typescript-options` rule reports a project that lacks any of these:

| Option | Reason |
| --- | --- |
| `"strict": true`, including all options that it enables | Without it, `null` and `any` are accepted almost everywhere |
| `"noUncheckedIndexedAccess": true` | `list[0]` can be `undefined` |
| `"exactOptionalPropertyTypes": true` | For `{ name?: string }`, `{ name: undefined }` differs from `{}`, for example when it is spread over another object |
| `"noImplicitReturns": true` | A function can return a value in one branch and omit it in another |
| `"noImplicitOverride": true` | A method can override a method of its parent class by accident, or stop doing so after a rename |
| `"noFallthroughCasesInSwitch": true` | Without a `break`, the next `case` runs too |
| `"allowUnreachableCode": false` | Code after a `return` never runs. If the option is not set, only editors show it |
| `"allowUnusedLabels": false` | `{ a: 1 }` can be a block with a label instead of an object |

Three defaults may not be changed: `noUncheckedSideEffectImports` and `forceConsistentCasingInFileNames` must stay enabled, and `noCheck` disabled.

The rule does not require options that concern style (`noUnusedLocals`, `noUnusedParameters`, `noPropertyAccessFromIndexSignature`), the build (`isolatedDeclarations`, `verbatimModuleSyntax`, `erasableSyntaxOnly`), or the types of libraries (`skipLibCheck`).

To disable the rule, set `"typescript-options": false`. If the entry has `files`, they refer to the `tsconfig.json`. In ESLint, the rule reports the error in every file.
