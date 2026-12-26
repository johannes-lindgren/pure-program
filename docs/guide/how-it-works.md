# How it works

pure-program adds a type system for effects to TypeScript, without adding any syntax. A type describes the values that a function takes and returns. An effect describes what else the function does, such as sending a request or changing an object.

Effects are inferred, so you do not have to write them. You can therefore run the check on existing code without editing it, and remove it again without breaking anything.

## Inference

TypeScript infers the type of an expression from its parts. pure-program infers the effects of a function from the functions that it calls:

```ts
const now = () => Date.now(); // Effect: time
const isExpired = (session: Session) => session.expires < now(); // Effect: time, through `now`
const isAdmin = (session: Session) => session.role === "admin"; // No effects
```

The effects of the built-in functions, such as `Date.now`, come from a [catalogue](https://github.com/johannes-lindgren/pure-program/blob/main/packages/builtins/README.md). For a library, pure-program [analyses its JavaScript](../libraries/index.md) and infers the effects in the same way.

If a call cannot be followed, its effects are unknown. Unknown code is never treated as pure.

## Restrictions

An inferred effect is not an error by itself. An error needs a restriction, and there are two ways to add one:

- In the config, for many functions at once. The [`allowed-effects`](./effects.md#restrict-effects-by-name) rule can require, for example, that no React component sends a request during rendering. This does not change your source files.
- In a comment, for one function. The [`@pure` tag](./tags.md) requires that the function has no effects.

The check compares the inferred effects with the restriction, and shows the calls that lead to a forbidden effect.

## Types

The [correctness rules](../correctness/index.md) use the types that TypeScript has already inferred. They report code where a type can be wrong at run time, such as a type assertion. They need no comments or settings either.

## Removal

TypeScript, bundlers, and test runners ignore the tags, because they are comments. pure-program does not generate or transform any code that your program runs.

To remove it, uninstall the package and delete its config file. The remaining tags have no effect, and your program behaves as before.
