# Other frameworks

`pure-program check` reads files such as `.svelte` with a content mapper, a package that translates them to TypeScript. Content mappers are a feature of TypeScript 7.1, and are usually provided by the framework. For Vue, see [Vue](./vue.md).

## Set-up

Install the content mapper, and add it to `tsconfig.json`:

```json
{ "contentMappers": [{ "package": "my-content-mapper" }] }
```

A content mapper is code that runs during the check, so it must be permitted. Use `pure-program check --runExternalCode`, or set `runExternalCode: true` in [`pure-program.config.ts`](../reference/config.md). For the correctness rules in ESLint, `settings: { "pure-program": { runExternalCode: true } }` also works.

## Settings

Describe the files in the config:

```ts
contentMappers: {
  "my-content-mapper": {
    extensions: [".card"],
    notOnImport: /^<template>[^]*?^<\/template>/gm,
    hidesErrors: /<!-- @card-ignore -->/g,
  },
},
```

| Setting | Meaning |
| --- | --- |
| `extensions` | File extensions that need this mapper. A file that nothing reads is an error |
| `notOnImport` | A regular expression for code that does not run on import, for [`pure-modules`](../guide/pure-modules.md). If it has a group, only the first group counts. By default, all code runs on import |
| `hidesErrors` | A regular expression for comments that suppress type errors. They are reported as `no-ts-comment` |

## Reactive values

Reading a reactive value has the effect `readsReactive`. List the types of such values, and any functions that only read them:

```ts
export default defineConfig({
  effects: { platform: browser },
  reactive: {
    types: { "@preact/signals-core": ["Signal", "ReadonlySignal"] },
  },
});
```

## Limitations

Content mappers have these limitations:

- A mapper that is missing, fails, or is not permitted is an error. So is a declaration such as `declare module "*.card"` that hides an unread file.
- The mapper is trusted to translate everything. Code that it generates is not checked.
- Suppression comments work in scripts, but not in HTML.
- The [WebAssembly version](../guide/webassembly.md) of the checker cannot start mappers, and reports an error.
- With `--tsc`, `no-unsafe-type-guard` and `no-unsafe-narrowing` do not check these files.
- In ESLint, the effect rules do not use the mapper. They need a parser for the file.
