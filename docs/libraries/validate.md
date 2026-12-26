# Validate declarations

TypeScript reads the types of a library from its declaration files (`.d.ts`), and does not compare them with the JavaScript that runs. If a declaration is wrong, correct code can fail at run time. `pure-program validate` infers the types of the JavaScript, and reports declarations that contradict them.

## Run the command

Name the libraries to compare:

```sh
npx pure-program validate currency-codes
```

Without names, the command compares every library that the code imports. Each report gives the location of the declaration and of the code:

```
currency-codes 2.2.0: 1 mistake, and the code says what 8 of 8 exports are
  `numbers()[number]` is declared as `number`, but the code gives a string
    declared: currency-codes/index.d.ts:18:3
    code: currency-codes/index.js:30:15
```

The command reads the files and does not run the library. Declarations from `@types` packages are compared too, if they are installed.

## What it reports

A report requires that the code leaves no other possibility:

- **Missing exports.** The declarations name an export that the module does not have.
- **Missing members.** No code sets a declared method or property.
- **Other kinds of values.** For example, a declared number is a string, or a declared object is always `undefined`. This applies to exports, their members, and the results of functions.
- **Promises.** A function returns a promise that is not declared, or the reverse.
- **Other constants.** The declared literal differs from the value, as in an outdated `VERSION`.
- **Functions and classes.** A class is declared as a function, or the reverse.

## Limitations

An absence of reports does not prove that the declarations are correct:

- Parameters are not compared.
- A value that depends on a parameter, on `JSON.parse`, or on another package has no known type, and is not compared. The first line for each library states how many exports have a known type.
- Members that the code sets under computed names are not reported as missing.
- The comparison uses the files that a bundler loads for the configured platform. Another build of the same library can have other exports.

`pure-program check` does not run this comparison.
