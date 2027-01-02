# Rules

Each error ends with the name of its rule, such as `[no-assertion]`. In ESLint, the names have the prefix `pure-program/`. To disable a rule or suppress an error, see [Check a project](../guide/checking.md#configure-rules).

All rules are enabled by default, except `pure-modules` and `strict-boolean-expressions`.

## Effects

These rules restrict what a function or a module may do besides returning a value.

| Rule | Reports |
| --- | --- |
| [`require-pure`](../guide/tags.md) | Functions that do not match their tag |
| [`forbidden-effects`](../guide/globals.md) | Changes to global objects |
| [`allowed-effects`](../guide/effects.md#restrict-effects-by-name) | Effects that a function may not have |
| [`pure-modules`](../guide/pure-modules.md) | Side effects on import |

## Project

These rules concern type errors, compiler options, and comments that suppress errors.

| Rule | Reports |
| --- | --- |
| `types` | Type errors, with their TypeScript number, such as `TS2322`. This rule cannot be disabled |
| [`typescript-options`](./typescript-options.md) | Missing compiler options |
| [`ignores`](../guide/checking.md#suppress-an-error) | Suppression comments that are malformed or suppress nothing |

## Unchecked types

These rules report places where TypeScript trusts a type without checking it.

| Rule | Reports |
| --- | --- |
| [`no-any`](./unchecked-types.md#no-any) | The type `any` |
| [`no-unsafe-any`](./unchecked-types.md#no-unsafe-any) | Use of a value of the type `any` |
| [`no-assertion`](./unchecked-types.md#no-assertion) | Type assertions |
| [`no-non-null`](./unchecked-types.md#no-non-null) | Non-null assertions |
| [`no-ts-comment`](./unchecked-types.md#no-ts-comment) | Comments that suppress type errors |
| [`no-unsafe-type-parameter`](./unchecked-types.md#no-unsafe-type-parameter) | Type parameters that only the result uses |
| [`no-declare`](./declare.md) | `declare` outside `.d.ts` files |
| [`no-unsafe-type-guard`](./type-guards.md) | Type guards that do not prove their type |
| [`no-unsafe-type-argument`](./claimed-types.md) | Type arguments that nothing checks, as in `get<User>(url)` |
| [`no-wrong-declaration`](./wrong-declarations.md) | Use of something from a library that its `.d.ts` file declares incorrectly |
| [`no-wrong-effects`](../libraries/your-packages.md#verify-effects) | Use of something from a library whose own effect file omits an effect |

## Misleading types

These rules report types that permit more, or mean something else, than they appear to.

| Rule | Reports |
| --- | --- |
| [`no-empty-object-type`](./misleading-types.md#no-empty-object-type) | The type `{}` |
| [`no-generated-empty-object-type`](./misleading-types.md#no-generated-empty-object-type) | Types that evaluate to `{}` |
| [`no-invalid-void-type`](./misleading-types.md#no-invalid-void-type) | `void` outside return types |
| [`no-misused-new`](./misleading-types.md#no-misused-new) | `new` and `constructor` as method names |
| [`no-unsafe-class-instance-assignment`](./misleading-types.md#no-unsafe-class-instance-assignment) | Objects assigned to a class type |
| [`no-unsafe-declaration-merging`](./misleading-types.md#no-unsafe-declaration-merging) | Interfaces that merge with a class |
| [`no-unsafe-function-type`](./misleading-types.md#no-unsafe-function-type) | The type `Function` |
| [`no-wrapper-object-types`](./misleading-types.md#no-wrapper-object-types) | Types such as `String` |
| [`related-getter-setter-pairs`](./misleading-types.md#related-getter-setter-pairs) | Getters and setters with unrelated types |

## Promises and thrown errors

These rules report promises and errors that can go unhandled or lose information.

| Rule | Reports |
| --- | --- |
| [`await-thenable`](./promises.md#await-thenable) | `await` on a value that is not a promise |
| [`no-floating-promises`](./promises.md#no-floating-promises) | Promises whose rejection is not handled |
| [`no-misused-promises`](./promises.md#no-misused-promises) | Promises where nothing waits for them |
| [`return-await`](./promises.md#return-await) | Returned promises that bypass `try` |
| [`only-throw-error`](./promises.md#only-throw-error) | Thrown values that are not errors |
| [`prefer-promise-reject-errors`](./promises.md#prefer-promise-reject-errors) | Rejections with a value that is not an error |
| [`use-unknown-in-catch-callback-variable`](./promises.md#use-unknown-in-catch-callback-variable) | Untyped errors in `.catch()` |

## Overlooked values

These rules report code that handles some values of a type, and treats the others in a way that is easy to miss.

| Rule | Reports |
| --- | --- |
| [`switch-exhaustiveness-check`](./overlooked-values.md#switch-exhaustiveness-check) | `switch` statements that miss a member of a union |
| [`prefer-nullish-coalescing`](./overlooked-values.md#prefer-nullish-coalescing) | `\|\|` that also replaces `0`, `""`, or `false` |
| [`strict-boolean-expressions`](./overlooked-values.md#strict-boolean-expressions) | Conditions that are also false for `0` or `""`. Off by default |

## Ineffective code

These rules report code that has no effect, which usually indicates a mistake.

| Rule | Reports |
| --- | --- |
| [`no-confusing-void-expression`](./ineffective-code.md#no-confusing-void-expression) | Use of a result of the type `void` |
| [`no-unnecessary-condition`](./ineffective-code.md#no-unnecessary-condition) | Conditions that are always true or always false |
| [`no-unused-expressions`](./ineffective-code.md#no-unused-expressions) | Expressions whose value is not used |
| [`no-useless-default-assignment`](./ineffective-code.md#no-useless-default-assignment) | Default values that are never used |

## Operators and strings

These rules report conversions that JavaScript performs without an error, but with an unhelpful result.

| Rule | Reports |
| --- | --- |
| [`no-base-to-string`](./operators.md#no-base-to-string) | Objects converted to `[object Object]` |
| [`no-primitive-constructor`](./operators.md#no-primitive-constructor) | `Boolean`, `Number`, and `String` as functions or with `new` |
| [`no-unsafe-unary-minus`](./operators.md#no-unsafe-unary-minus) | Negation of a value that is not a number |
| [`restrict-plus-operands`](./operators.md#restrict-plus-operands) | `+` with operands of different types |
| [`restrict-template-expressions`](./operators.md#restrict-template-expressions) | Unreadable values in template literals |

## Arrays, objects, and methods

These rules report operations on objects that TypeScript accepts, but that can break the type of a value or lose data.

| Rule | Reports |
| --- | --- |
| [`no-array-delete`](./objects.md#no-array-delete) | `delete` on an array element |
| [`no-for-in-array`](./objects.md#no-for-in-array) | `for...in` over an array |
| [`no-implied-eval`](./objects.md#no-implied-eval) | Strings that are run as code |
| [`no-misused-spread`](./objects.md#no-misused-spread) | Spreads that lose data |
| [`no-var`](./objects.md#no-var) | `var` |
| [`no-deprecated`](./objects.md#no-deprecated) | Use of something marked `@deprecated` |
| [`require-array-sort-compare`](./objects.md#require-array-sort-compare) | `sort()` on values that are not strings |
| [`unbound-method`](./objects.md#unbound-method) | Methods used without their object |
| [`no-unsafe-mutation`](./wider-types.md) | Values passed as a wider type to code that mutates them |
| [`no-unsafe-spread`](./wider-types.md) | Hidden properties that a spread copies over others |
| [`no-unsafe-narrowing`](./undone-checks.md) | Checks invalidated by a call or an `await` |
| [`no-unsafe-method`](./methods.md) | Methods that accept less than their type states |
| [`no-unsafe-property-value`](./property-values.md) | Values that do not match a computed property |

## Enums

These rules report enums whose values are ambiguous, and values that do not belong to an enum.

| Rule | Reports |
| --- | --- |
| [`no-duplicate-enum-values`](./enums.md#no-duplicate-enum-values) | Two members with the same value |
| [`no-mixed-enums`](./enums.md#no-mixed-enums) | Enums with both numbers and strings |
| [`no-unsafe-enum-assignment`](./enums.md#no-unsafe-enum-assignment) | Other values assigned to an enum |
| [`no-unsafe-enum-comparison`](./enums.md#no-unsafe-enum-comparison) | Enums compared with other values |

## Disable correctness rules

Every rule outside "Effects" and "Project" is a correctness rule. Use `correctness` to disable all of them. `correctness: true` does not enable `strict-boolean-expressions`, which must be named. Within an entry, the name of a rule takes precedence:

```ts
{ files: "src/old", rules: { "no-any": false } },
{ files: "scripts", rules: { correctness: false, "no-floating-promises": true } },
```

## Differences from typescript-eslint

The correctness rules include those of typescript-eslint's `strict-type-checked` config that concern correctness. Rules with the same name report the same code, except where it is only a matter of style:

- `no-confusing-void-expression` accepts `return log(value)` in a function that returns nothing.
- `no-empty-object-type` accepts an empty interface that extends another.
- `prefer-nullish-coalescing` applies only where `||` and `??` give different results, and accepts a logical "or" of two booleans.
- `restrict-template-expressions` accepts numbers.
- `return-await` applies only where it changes which errors are handled.
- `strict-boolean-expressions` also reports numbers and strings that cannot be missing.
- `switch-exhaustiveness-check` accepts a `default` in place of the missing cases.

Purely stylistic rules are not included, such as `no-namespace`, `no-unnecessary-type-arguments`, and `require-await`.
