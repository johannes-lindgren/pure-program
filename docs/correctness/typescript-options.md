# Options of TypeScript

Some mistakes are only found with the right options in `tsconfig.json`. A project without them gets the error `typescript-options`, which lists all that are missing. To add them later, turn it off with `"typescript-options": false`. If that entry has `files`, those are about the `tsconfig.json`. In ESLint, it is a rule, which reports it in each file.

| Option | Why |
| --- | --- |
| `"strict": true`, with everything that it turns on | Without it, `null` and `any` are accepted almost everywhere |
| `"noUncheckedIndexedAccess": true` | `list[0]` can be `undefined` |
| `"exactOptionalPropertyTypes": true` | For `{ name?: string }`, `{ name: undefined }` is something else than `{}`, such as when it is spread over another object |
| `"noImplicitReturns": true` | A function that returns a value in one branch can forget it in another |
| `"noImplicitOverride": true` | A method can replace one of its parent class by accident, or stop doing so when that gets another name |
| `"noFallthroughCasesInSwitch": true` | A forgotten `break` runs the next `case` too |
| `"allowUnreachableCode": false` | Code after a `return` never runs. If this is not set, only editors show it |
| `"allowUnusedLabels": false` | `{ a: 1 }` can be a block with a label instead of an object |

Three others are on by default, and may not be turned off: `noUncheckedSideEffectImports`, `forceConsistentCasingInFileNames`, and type checking itself, with `noCheck`.

Not required are options that are only about style (`noUnusedLocals`, `noUnusedParameters` and `noPropertyAccessFromIndexSignature`), about how code is built (`isolatedDeclarations`, `verbatimModuleSyntax` and `erasableSyntaxOnly`), and `skipLibCheck`, which is about the types of libraries.
