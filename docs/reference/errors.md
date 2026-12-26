# All errors

Each error of `pure-program check` ends with its name, such as `[no-assertion]`. With that name, you can [turn it off or accept one place](../guide/checking.md#turn-rules-on-and-off). In ESLint, the same names have `pure-program/` in front.

## Of the command itself

| Name | What it is about | More |
| --- | --- | --- |
| `types` | Errors of TypeScript, with their number, such as `TS2322`. It cannot be turned off | |
| `require-pure` | Require that functions are what their tags say | [Tags](../guide/tags.md) |
| `allowed-effects` | Disallow effects in functions that may not have them | [Effects](../guide/effects.md#allow-some-effects) |
| `pure-modules` | Disallow side effects when a module is imported. Off unless you turn it on | [Pure modules](../guide/pure-modules.md) |
| `typescript-options` | Require the options of TypeScript without which it accepts code that can fail | [Options of TypeScript](../correctness/typescript-options.md) |
| `ignores` | Disallow comments that turn off errors in the wrong way, such as for an error that is not there | [Accept one place](../guide/checking.md#accept-one-place) |

## Turning off type checking

| Name | What it is about | More |
| --- | --- | --- |
| `no-any` | Disallow the type `any` |  |
| `no-unsafe-any` | Disallow using a value of the type `any` |  |
| `no-assertion` | Disallow type assertions, such as `value as User` |  |
| `no-non-null` | Disallow `value!` |  |
| `no-ts-comment` | Disallow comments that turn off TypeScript, such as `@ts-ignore` |  |
| `no-declare` | Disallow `declare` outside of `.d.ts` files | [Explanation](../correctness/declare.md) |
| `no-unsafe-type-guard` | Require that the code of a type guard, such as `value is User`, proves that type | [Explanation](../correctness/type-guards.md) |
| `no-unsafe-type-parameter` | Disallow type parameters that only the result uses, as in `<T>() => T` |  |
| `no-unsafe-type-argument` | Disallow claiming a type for what a library function returns, as in `get<User>(url)`, where nothing checks it | [Explanation](../correctness/claimed-types.md) |

## Types that say something else than they seem to

| Name | What it is about | More |
| --- | --- | --- |
| `no-empty-object-type` | Disallow the type `{}`, which allows almost any value | [typescript-eslint](https://typescript-eslint.io/rules/no-empty-object-type) |
| `no-generated-empty-object-type` | Disallow types that turn out to be `{}` | [typescript-eslint](https://typescript-eslint.io/rules/no-generated-empty-object-type) |
| `no-invalid-void-type` | Disallow `void` where it is not what a function returns | [typescript-eslint](https://typescript-eslint.io/rules/no-invalid-void-type) |
| `no-misused-new` | Disallow `new` and `constructor` as names of methods that create nothing | [typescript-eslint](https://typescript-eslint.io/rules/no-misused-new) |
| `no-unsafe-class-instance-assignment` | Disallow assigning an object to a class that it is not an instance of | [typescript-eslint](https://typescript-eslint.io/rules/no-unsafe-class-instance-assignment) |
| `no-unsafe-declaration-merging` | Disallow an interface with the name of a class | [typescript-eslint](https://typescript-eslint.io/rules/no-unsafe-declaration-merging) |
| `no-unsafe-function-type` | Disallow the type `Function` | [typescript-eslint](https://typescript-eslint.io/rules/no-unsafe-function-type) |
| `no-wrapper-object-types` | Disallow types such as `String` instead of `string` | [typescript-eslint](https://typescript-eslint.io/rules/no-wrapper-object-types) |
| `related-getter-setter-pairs` | Require that a setter accepts what its getter returns | [typescript-eslint](https://typescript-eslint.io/rules/related-getter-setter-pairs) |

## Values that change or do not fit

| Name | What it is about | More |
| --- | --- | --- |
| `no-unsafe-mutation` | Disallow passing a value as a wider type to code that changes it, such as `Dog[]` as `Animal[]` | [Explanation](../correctness/wider-types.md) |
| `no-unsafe-spread` | Disallow hiding properties that a spread copies over others | [Explanation](../correctness/wider-types.md) |
| `no-unsafe-narrowing` | Disallow relying on a check of a value after a function changed it, or after an `await` during which other code could | [Explanation](../correctness/undone-checks.md) |
| `no-unsafe-method` | Require that a method accepts everything that its type says, such as each `Animal` and not only a `Dog` | [Explanation](../correctness/methods.md) |
| `no-unsafe-property-value` | Require that a value fits the property that it goes to, also in `{ ...form, [key]: value }` and `Object.assign` | [Explanation](../correctness/property-values.md) |

## Promises

| Name | What it is about | More |
| --- | --- | --- |
| `await-thenable` | Disallow awaiting a value that is not a promise | [typescript-eslint](https://typescript-eslint.io/rules/await-thenable) |
| `no-floating-promises` | Require that the errors of each promise are handled | [typescript-eslint](https://typescript-eslint.io/rules/no-floating-promises) |
| `no-misused-promises` | Disallow promises where nothing waits for them, such as in a condition | [typescript-eslint](https://typescript-eslint.io/rules/no-misused-promises) |
| `return-await` | Require `await` where it changes which errors are handled | [typescript-eslint](https://typescript-eslint.io/rules/return-await) |

## Throwing errors

| Name | What it is about | More |
| --- | --- | --- |
| `only-throw-error` | Disallow throwing a value that is not an error | [typescript-eslint](https://typescript-eslint.io/rules/only-throw-error) |
| `prefer-promise-reject-errors` | Disallow rejecting a promise with a value that is not an error | [typescript-eslint](https://typescript-eslint.io/rules/prefer-promise-reject-errors) |
| `use-unknown-in-catch-callback-variable` | Require the type `unknown` for the error in `.catch((error) => ...)` | [typescript-eslint](https://typescript-eslint.io/rules/use-unknown-in-catch-callback-variable) |

## Code that does nothing

| Name | What it is about | More |
| --- | --- | --- |
| `no-confusing-void-expression` | Disallow using the result of a function that returns nothing | [typescript-eslint](https://typescript-eslint.io/rules/no-confusing-void-expression) |
| `no-unnecessary-condition` | Disallow conditions that are always true or always false | [typescript-eslint](https://typescript-eslint.io/rules/no-unnecessary-condition) |
| `no-unused-expressions` | Disallow expressions that do nothing | [typescript-eslint](https://typescript-eslint.io/rules/no-unused-expressions) |
| `no-useless-default-assignment` | Disallow default values that are never used | [typescript-eslint](https://typescript-eslint.io/rules/no-useless-default-assignment) |

## Operators and texts

| Name | What it is about | More |
| --- | --- | --- |
| `no-base-to-string` | Disallow turning an object into a text like `[object Object]` | [typescript-eslint](https://typescript-eslint.io/rules/no-base-to-string) |
| `no-unsafe-unary-minus` | Disallow `-value` for what is not a number | [typescript-eslint](https://typescript-eslint.io/rules/no-unsafe-unary-minus) |
| `restrict-plus-operands` | Require that both sides of `+` are numbers, or both texts | [typescript-eslint](https://typescript-eslint.io/rules/restrict-plus-operands) |
| `restrict-template-expressions` | Disallow values in template texts that do not make a readable text | [typescript-eslint](https://typescript-eslint.io/rules/restrict-template-expressions) |

## Lists, objects and methods

| Name | What it is about | More |
| --- | --- | --- |
| `no-array-delete` | Disallow `delete` on an item of an array, which leaves a hole | [typescript-eslint](https://typescript-eslint.io/rules/no-array-delete) |
| `no-for-in-array` | Disallow `for (... in array)`, which gives the keys as texts | [typescript-eslint](https://typescript-eslint.io/rules/no-for-in-array) |
| `no-implied-eval` | Disallow running a text as code, such as with `setTimeout("...")` | [typescript-eslint](https://typescript-eslint.io/rules/no-implied-eval) |
| `no-misused-spread` | Disallow spreading values that lose something by it, such as a `Map` in an object | [typescript-eslint](https://typescript-eslint.io/rules/no-misused-spread) |
| `no-var` | Disallow `var` |  |
| `unbound-method` | Disallow using a method without its object | [typescript-eslint](https://typescript-eslint.io/rules/unbound-method) |

## Enums

| Name | What it is about | More |
| --- | --- | --- |
| `no-duplicate-enum-values` | Disallow two members of an enum with the same value | [typescript-eslint](https://typescript-eslint.io/rules/no-duplicate-enum-values) |
| `no-mixed-enums` | Disallow enums with both numbers and texts | [typescript-eslint](https://typescript-eslint.io/rules/no-mixed-enums) |
| `no-unsafe-enum-assignment` | Disallow assigning other values to an enum | [typescript-eslint](https://typescript-eslint.io/rules/no-unsafe-enum-assignment) |
| `no-unsafe-enum-comparison` | Disallow comparing an enum with other values | [typescript-eslint](https://typescript-eslint.io/rules/no-unsafe-enum-comparison) |

Where the last column has typescript-eslint, the rule has the same name there, and its examples count here too, except for [what is only style](../correctness/index.md#what-is-left-out).
