# Wrong declarations in libraries

TypeScript reads the types of a library from its declaration files (`.d.ts`), and does not compare them with the JavaScript that runs. `no-wrong-declaration` infers the types of the JavaScript, and reports code that uses something whose declaration contradicts them:

```ts
import { numbers } from "currency-codes";

// In currency-codes: numbers(): number[]
numbers().includes(978); // Error: `numbers()` returns strings, so this is always `false`
```

The error gives the location of the declaration and of the code in the library. Mistakes in parts of a library that your code does not use are not reported.

The check reads the files of the library and does not run them. Declarations from `@types` packages are compared too.

## What it reports

A report requires that the code of the library leaves no other possibility:

- **Missing exports and members.** The declarations name something that the code never defines.
- **Other kinds of values.** For example, a declared number is a string, or a function that should return an object returns nothing.
- **Promises.** A function returns a promise that is not declared, or the reverse.
- **Other constants.** The declared literal differs from the value, as in an outdated `VERSION`.
- **Functions and classes.** A class is declared as a function, or the reverse.

## Correct a declaration

The mistake is in the library, so the best solution is a correction there, or in [DefinitelyTyped](https://github.com/DefinitelyTyped/DefinitelyTyped) for `@types` packages. Until it is published, change the installed file with `pnpm patch` or a similar tool. The library is compared again when its files change.

To accept a single use, [suppress the error](../guide/checking.md#suppress-an-error). To disable the rule, for example in tests, see [Configure rules](../guide/checking.md#configure-rules).

## Limitations

The rule reports only what it can prove, so an absence of errors does not mean that the declarations are correct:

- Parameters are not compared.
- A value that depends on a parameter, on `JSON.parse`, or on another package has no known type, and is not compared. In a survey of 1,680 imports from npm, about half of the exports had a known type.
- The rule compares the production build for the [configured environment](../guide/environments.md). Other builds can differ: `act` from React exists only in the development build, so its use in tests is an error too.
- The ESLint plugin does not have this rule, because it does not read the code of libraries.
